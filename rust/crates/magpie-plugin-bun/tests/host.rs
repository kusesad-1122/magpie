use std::path::Path;
use std::time::Duration;

use magpie_plugin_bun::{FetchItem, HostConfig, HostLaunch, PackageManager, PluginHostManager};
use magpie_plugin_protocol::BaseEvent;
use serde_json::json;

fn manager(dir: &Path, configure: impl FnOnce(&mut HostConfig)) -> PluginHostManager {
    let mut config = HostConfig::new(dir);
    configure(&mut config);
    PluginHostManager::with_launch(
        config,
        HostLaunch::custom(env!("CARGO_BIN_EXE_mock_plugin_host"), Vec::new()),
    )
}

fn process_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[tokio::test]
async fn call_echo_concurrent_and_metrics() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |_| {});
    let pid = manager.ensure_started().await.expect("start");
    assert!(pid > 0);
    assert!(manager.metrics().running);

    let echo = manager
        .call("echo", json!({"hello": "world"}))
        .await
        .expect("echo");
    assert_eq!(echo["hello"], "world");

    let results = futures::future::join_all(
        (0..8).map(|index| manager.call("echo", json!({"index": index}))),
    )
    .await;
    for (index, result) in results.into_iter().enumerate() {
        assert_eq!(result.expect("concurrent echo")["index"], index);
    }

    let error = manager.call("fail", json!({})).await.expect_err("fail");
    assert!(error.to_string().contains("boom"));

    let metrics = manager.metrics();
    assert!(metrics.running);
    assert_eq!(metrics.in_flight, 0);
    manager.shutdown().await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!process_alive(pid));
}

#[tokio::test]
async fn fetch_streams_with_credit_backpressure_and_abort() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |config| {
        config.initial_window = 256;
    });

    let mut stream = manager
        .fetch(json!({"chunks": 40, "size": 100}))
        .await
        .expect("fetch");
    let head = stream.next().await.expect("head").expect("head ok");
    assert!(matches!(head, FetchItem::Head { status: 200, .. }));
    for _ in 0..2 {
        let item = stream.next().await.expect("chunk").expect("chunk ok");
        assert!(matches!(item, FetchItem::Chunk { bytes: 100, .. }));
    }
    tokio::time::sleep(Duration::from_millis(80)).await;
    let stats = manager.call("stats", json!({})).await.expect("stats");
    let sent = stats["sent_chunks"].as_u64().expect("sent_chunks");
    assert!(sent < 40, "slow consumer must pause the host, sent={sent}");
    assert!(sent <= 10, "host must stay bounded by credit, sent={sent}");

    let mut chunks = 2;
    let mut ended = false;
    while let Some(item) = stream.next().await {
        match item.expect("item") {
            FetchItem::Chunk { .. } => chunks += 1,
            FetchItem::End => {
                ended = true;
                break;
            }
            FetchItem::Head { .. } => {}
        }
    }
    assert!(ended, "stream must finish after draining");
    assert_eq!(chunks, 40);

    let mut aborted_stream = manager
        .fetch(json!({"chunks": 500, "size": 100}))
        .await
        .expect("fetch2");
    let _ = aborted_stream.next().await;
    aborted_stream.abort().expect("abort frame");
    tokio::time::sleep(Duration::from_millis(60)).await;
    let stats = manager.call("stats", json!({})).await.expect("stats2");
    assert!(stats["aborted"].as_u64().expect("aborted") >= 1);
    manager.shutdown().await;
}

#[tokio::test]
async fn oversized_host_line_fails_call() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |config| {
        config.line_max = 512;
    });
    let big = "x".repeat(4000);
    let result = manager.call("echo", json!({"data": big})).await;
    assert!(result.is_err(), "oversized frame must be rejected");
    manager.shutdown().await;
}

#[tokio::test]
async fn idle_reclaim_never_kills_daemon_timers_or_inflight() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |config| {
        config.idle_timeout = Duration::from_millis(40);
    });
    let pid = manager.ensure_started().await.expect("start");
    tokio::time::sleep(Duration::from_millis(70)).await;
    assert!(
        manager.reclaim_if_idle().await,
        "idle request-only host reclaimed"
    );
    assert!(!manager.metrics().running);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(!process_alive(pid));

    let pid2 = manager.ensure_started().await.expect("lazy restart");
    assert_ne!(pid2, 0);

    manager.set_daemon(true);
    tokio::time::sleep(Duration::from_millis(70)).await;
    assert!(
        !manager.reclaim_if_idle().await,
        "daemon host must not be reclaimed"
    );
    assert!(manager.metrics().running);

    manager.set_daemon(false);
    manager.set_active_timers_or_watchers(true);
    tokio::time::sleep(Duration::from_millis(70)).await;
    assert!(
        !manager.reclaim_if_idle().await,
        "host with active timers/watchers must not be reclaimed"
    );
    manager.set_active_timers_or_watchers(false);

    let call = manager.call("sleep", json!({"ms": 150}));
    let reclaim = async {
        tokio::time::sleep(Duration::from_millis(40)).await;
        manager.reclaim_if_idle().await
    };
    let (result, reclaimed) = tokio::join!(call, reclaim);
    assert!(result.is_ok(), "in-flight call must complete");
    assert!(!reclaimed, "in-flight host must not be reclaimed");
    manager.shutdown().await;
}

#[tokio::test]
async fn gc_heavy_recycle_and_zero_orphans() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |config| {
        config.rss_threshold_bytes = 1;
        config.idle_timeout = Duration::from_millis(20);
    });
    let pid = manager.ensure_started().await.expect("start");
    assert!(manager.trigger_gc().await.expect("gc"));
    tokio::time::sleep(Duration::from_millis(30)).await;
    let stats = manager.call("stats", json!({})).await.expect("stats");
    assert_eq!(stats["gc"].as_u64(), Some(1));
    assert_eq!(manager.metrics().gc_requests, 1);

    assert!(manager.recycle_if_heavy().await.expect("recycle"));
    let pid2 = manager.metrics().pid.expect("pid after recycle");
    assert_ne!(pid, pid2);
    assert_eq!(manager.metrics().restarts, 1);
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(!process_alive(pid), "old host must be gone after recycle");

    manager.set_daemon(true);
    assert!(!manager.recycle_if_heavy().await.expect("daemon protected"));

    manager.shutdown().await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(!process_alive(pid2), "shutdown must leave zero orphans");
}

#[tokio::test]
async fn events_are_broadcast_to_subscribers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |_| {});
    let mut receiver = manager.subscribe_events();
    let _ = manager.ensure_started().await.expect("start");
    manager
        .call(
            "emit",
            json!({"event": "log", "level": "warn", "message": "hello"}),
        )
        .await
        .expect("emit");
    let event = tokio::time::timeout(Duration::from_secs(2), receiver.recv())
        .await
        .expect("event timeout")
        .expect("event");
    assert!(matches!(
        event,
        BaseEvent::Log { ref level, ref message } if level == "warn" && message == "hello"
    ));
    manager.shutdown().await;
}

#[tokio::test]
async fn package_manager_is_confined_to_plugins_dir() {
    let dir = tempfile::tempdir().expect("tempdir");
    let log = dir.path().join("bun-cwd.log");
    let script = dir.path().join("fake-bun.sh");
    let body = format!(
        "#!/bin/sh\npwd > {}\ncase \"$1\" in\n  add) name=\"$3\"; mkdir -p \"node_modules/$name\"; printf '{{\"name\":\"%s\",\"version\":\"1.2.3\",\"main\":\"index.mjs\"}}' \"$name\" > \"node_modules/$name/package.json\" ;;\n  remove) rm -rf \"node_modules/$3\" ;;\n  update) ;;\nesac\nexit 0\n",
        log.display()
    );
    std::fs::write(&script, body).expect("write script");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    let packages = PackageManager::new(dir.path(), script);
    packages.add("demo-plugin").await.expect("add");
    let cwd = std::fs::read_to_string(&log).expect("cwd log");
    let expected = std::fs::canonicalize(dir.path().join("plugins")).expect("canonical plugins");
    let actual = std::fs::canonicalize(cwd.trim()).expect("canonical cwd");
    assert_eq!(
        actual, expected,
        "bun add must run inside <config_dir>/plugins"
    );
    let installed = packages.list().expect("list");
    assert_eq!(installed.len(), 1);
    assert_eq!(installed[0].name, "demo-plugin");
    assert_eq!(installed[0].version, "1.2.3");
    packages.remove("demo-plugin").await.expect("remove");
    assert!(packages.list().expect("list after").is_empty());
    assert!(packages.add("../evil").await.is_err());
}

#[tokio::test]
async fn gateway_request_rpc_round_trips() {
    let dir = tempfile::tempdir().expect("tempdir");
    let manager = manager(dir.path(), |_| {});
    let reply = manager
        .gateway_request(json!({"operation": "begin", "body": {"model": "m"}}))
        .await
        .expect("gateway begin");
    assert_eq!(reply["unchanged"], true);
    assert_eq!(reply["quiet"], true);
    let finish = manager
        .gateway_request(json!({"operation": "finish", "id": reply["id"], "token": reply["token"], "success": true}))
        .await
        .expect("gateway finish");
    assert!(finish.is_null());
    manager.shutdown().await;
}
