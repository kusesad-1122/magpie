//! Local smoke runner for the real Bun plugin host with installed plugins.
//!
//! Usage: cargo run -p magpie-plugin-bun --example plugin_smoke -- <config_dir> [wait_secs]

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

use magpie_plugin_bun::{
    HostConfig, PluginEntry, PluginHostManager, list_installed, load_plugin_providers,
};
use magpie_plugin_protocol::BaseEvent;
use serde_json::json;

fn event_name(event: &BaseEvent) -> &'static str {
    match event {
        BaseEvent::Auth { .. } => "auth",
        BaseEvent::Chunk { .. } => "chunk",
        BaseEvent::Head { .. } => "head",
        BaseEvent::Heavy { .. } => "heavy",
        BaseEvent::Load { .. } => "load",
        BaseEvent::Log { .. } => "log",
        BaseEvent::Recovered { .. } => "recovered",
        BaseEvent::Renewing { .. } => "renewing",
        BaseEvent::SignIn { .. } => "signIn",
        BaseEvent::Tag { .. } => "tag",
        BaseEvent::Toast { .. } => "toast",
        BaseEvent::Usage { .. } => "usage",
        BaseEvent::CliProgress { .. } => "cliProgress",
        BaseEvent::Loading { .. } => "loading",
        BaseEvent::Unknown { .. } => "unknown",
    }
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let config_dir = PathBuf::from(
        args.next()
            .unwrap_or_else(|| "/tmp/phase2-plugins-test/config".to_string()),
    );
    let wait_secs: u64 = args
        .next()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8);

    let packages = list_installed(&config_dir).unwrap_or_default();
    let providers = load_plugin_providers(&config_dir).unwrap_or_default();
    let mut config = HostConfig::new(&config_dir);
    for package in &packages {
        // playwright-core is a support dependency, not a Magpie plugin.
        if !package.is_plugin() {
            continue;
        }
        let mut entry = PluginEntry::new(package.name.clone(), package.path.clone());
        entry.gateway = package.gateway_path();
        config.plugins.push(entry);
    }
    let plugin_count = config.plugins.len();
    let manager = PluginHostManager::new(config);
    let mut events = manager.subscribe_events();

    let started = manager.ensure_started().await;
    let pid = started.as_ref().ok().copied();
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    let mut log_samples: Vec<String> = Vec::new();
    let mut loading_specs: Vec<String> = Vec::new();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(wait_secs);
    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            break;
        }
        match tokio::time::timeout(deadline - now, events.recv()).await {
            Ok(Ok(event)) => {
                *counts.entry(event_name(&event).to_string()).or_default() += 1;
                match &event {
                    BaseEvent::Log { level, message } if log_samples.len() < 12 => {
                        log_samples.push(format!("{level}: {message}"));
                    }
                    BaseEvent::Loading { spec } => {
                        loading_specs.push(spec.clone().unwrap_or_else(|| "(begin)".to_string()));
                    }
                    _ => {}
                }
            }
            _ => break,
        }
    }

    let provider_reply = manager.call("providers", json!({})).await;
    let gateway_states = manager.call("gatewayStates", json!({})).await;
    let provider_count = provider_reply.as_ref().ok().and_then(|value| {
        value
            .as_array()
            .map(Vec::len)
            .or_else(|| value.as_object().map(serde_json::Map::len))
    });
    let gateway_hooks = gateway_states
        .as_ref()
        .ok()
        .and_then(|value| value.as_object().map(serde_json::Map::len));
    let metrics = manager.metrics();
    let gc = manager.trigger_gc().await.unwrap_or(false);
    tokio::time::sleep(Duration::from_millis(100)).await;

    let summary = json!({
        "config_dir": config_dir.display().to_string(),
        "installed_packages": packages.len(),
        "installed_plugins": plugin_count,
        "plugin_providers_file": providers.len(),
        "started": started.is_ok(),
        "start_error": started.err().map(|error| error.to_string()),
        "pid": pid,
        "events": counts,
        "log_samples": log_samples,
        "loading_specs": loading_specs,
        "providers_rpc_ok": provider_reply.is_ok(),
        "providers_rpc_error": provider_reply.err().map(|error| error.to_string()),
        "providers_count": provider_count,
        "gateway_states_ok": gateway_states.is_ok(),
        "gateway_states_error": gateway_states.err().map(|error| error.to_string()),
        "gateway_hooks": gateway_hooks,
        "gc_requested": gc,
        "metrics": metrics,
    });
    println!("{}", serde_json::to_string(&summary).expect("json"));

    manager.shutdown().await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    let alive = pid
        .map(|pid| {
            std::process::Command::new("kill")
                .arg("-0")
                .arg(pid.to_string())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .map(|status| status.success())
                .unwrap_or(false)
        })
        .unwrap_or(false);
    println!(
        "{}",
        serde_json::to_string(&json!({
            "shutdown": true,
            "pid": pid,
            "process_alive_after_shutdown": alive,
            "metrics_after": manager.metrics(),
        }))
        .expect("json")
    );
}
