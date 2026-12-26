//! End-to-end sync tests against local mock HTTP servers on 127.0.0.1:0.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::body::Bytes;
use axum::http::{Method, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use magpie_sync::{
    ConflictPolicy, DEFAULT_SYNC_FILES, GitHubStore, RemoteStore, S3Store, WebDavStore,
    base64_decode, base64_encode, diff, pull_all, push_all, sync_two_way,
};

#[derive(Clone, Default)]
struct MockState {
    blobs: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl MockState {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.blobs.lock().ok().and_then(|map| map.get(key).cloned())
    }
    fn put(&self, key: &str, data: Vec<u8>) {
        if let Ok(mut map) = self.blobs.lock() {
            map.insert(key.to_string(), data);
        }
    }
    fn keys(&self, prefix: &str) -> Vec<String> {
        let mut keys = self
            .blobs
            .lock()
            .map(|map| {
                map.keys()
                    .filter(|key| key.starts_with(prefix))
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        keys.sort();
        keys
    }
}

async fn mock_webdav(
    axum::extract::State(state): axum::extract::State<MockState>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let path = uri.path().to_string();
    match method.as_str() {
        "MKCOL" => StatusCode::CREATED.into_response(),
        "PUT" => {
            state.put(&path, body.to_vec());
            StatusCode::CREATED.into_response()
        }
        "GET" => match state.get(&path) {
            Some(data) => (StatusCode::OK, data).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        "PROPFIND" => {
            let dir = path.trim_end_matches('/').to_string();
            let mut xml = String::from(
                r#"<?xml version="1.0" encoding="utf-8"?><D:multistatus xmlns:D="DAV:">"#,
            );
            xml.push_str(&format!("<D:response><D:href>{dir}/</D:href></D:response>"));
            for key in state.keys(&format!("{dir}/")) {
                xml.push_str(&format!("<D:response><D:href>{key}</D:href></D:response>"));
            }
            xml.push_str("</D:multistatus>");
            (
                StatusCode::MULTI_STATUS,
                [("content-type", "application/xml")],
                xml,
            )
                .into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn mock_s3(
    axum::extract::State(state): axum::extract::State<MockState>,
    method: Method,
    uri: Uri,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Response {
    // S3 path-style requests must carry a SigV4 Authorization header.
    let auth = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if !auth.starts_with("AWS4-HMAC-SHA256 Credential=") || !headers.contains_key("x-amz-date") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let path = uri.path().to_string();
    if method == Method::GET && uri.query().unwrap_or("").contains("list-type=2") {
        let prefix = uri
            .query()
            .unwrap_or("")
            .split('&')
            .find_map(|pair| pair.strip_prefix("prefix="))
            .unwrap_or("")
            .replace("%2F", "/");
        let full = format!("/magpie-bucket/{prefix}");
        let mut xml = String::from("<ListBucketResult>");
        for key in state.keys(&full) {
            xml.push_str(&format!(
                "<Contents><Key>{}</Key></Contents>",
                key.trim_start_matches("/magpie-bucket/")
            ));
        }
        xml.push_str("</ListBucketResult>");
        return (StatusCode::OK, xml).into_response();
    }
    match method.as_str() {
        "PUT" => {
            state.put(&path, body.to_vec());
            StatusCode::OK.into_response()
        }
        "GET" => match state.get(&path) {
            Some(data) => (StatusCode::OK, data).into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        },
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn mock_github(
    axum::extract::State(state): axum::extract::State<MockState>,
    method: Method,
    uri: Uri,
    headers: axum::http::HeaderMap,
    body: Bytes,
) -> Response {
    let auth = headers
        .get("authorization")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    if auth != "Bearer test-token" {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    // Paths look like /repos/owner/repo/contents/<file>.
    let Some(after) = uri.path().split_once("/contents/").map(|(_, rest)| rest) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let key = format!("/gh/{after}");
    let accept = headers
        .get("accept")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("");
    match method.as_str() {
        "GET" => {
            if let Some(data) = state.get(&key) {
                if accept.contains("raw") {
                    return (StatusCode::OK, data).into_response();
                }
                let sha = magpie_sync::hash(&data);
                return axum::Json(
                    serde_json::json!({ "name": after, "sha": sha, "type": "file" }),
                )
                .into_response();
            }
            if accept.contains("raw") {
                return StatusCode::NOT_FOUND.into_response();
            }
            // Directory listing if any file lives under this prefix.
            let prefix = format!("{key}/");
            let names: Vec<_> = state
                .keys(&prefix)
                .into_iter()
                .filter_map(|entry| entry.strip_prefix(&prefix).map(str::to_string))
                .map(|name| serde_json::json!({ "name": name, "type": "file" }))
                .collect();
            axum::Json(serde_json::json!(names)).into_response()
        }
        "PUT" => {
            let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let Some(content) = value.get("content").and_then(|c| c.as_str()) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            let Ok(decoded) = base64_decode(content) else {
                return StatusCode::BAD_REQUEST.into_response();
            };
            if state.get(&key).is_some() && value.get("sha").is_none() {
                return StatusCode::UNPROCESSABLE_ENTITY.into_response();
            }
            state.put(&key, decoded);
            (
                StatusCode::CREATED,
                axum::Json(serde_json::json!({"content": {"sha": "123"}})),
            )
                .into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

async fn serve<F, Fut>(state: MockState, handler: F) -> String
where
    F: Fn(MockState, Method, Uri, axum::http::HeaderMap, Bytes) -> Fut
        + Clone
        + Send
        + Sync
        + 'static,
    Fut: std::future::Future<Output = Response> + Send + 'static,
{
    let app = Router::new()
        .fallback(any(
            move |axum::extract::State(state): axum::extract::State<MockState>,
                  method: Method,
                  uri: Uri,
                  headers: axum::http::HeaderMap,
                  body: Bytes| {
                let handler = handler.clone();
                async move { handler(state, method, uri, headers, body).await }
            },
        ))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    format!("http://{addr}")
}

fn files() -> Vec<String> {
    DEFAULT_SYNC_FILES.iter().map(|s| s.to_string()).collect()
}

#[tokio::test]
async fn webdav_push_pull_and_conflict_policies() {
    let state = MockState::default();
    let base = serve(state.clone(), |s, m, u, _h, b| async move {
        // reuse handler with headers ignored
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("authorization", "x".parse().unwrap());
        mock_webdav(axum::extract::State(s), m, u, b).await
    })
    .await;
    let client = reqwest::Client::new();
    let store = WebDavStore::new(client, format!("{base}/dav"), "magpie", "user", "pass");
    let local = tempfile::tempdir().expect("tempdir");
    std::fs::write(local.path().join("settings.json"), b"{\"theme\":\"light\"}").unwrap();
    std::fs::write(local.path().join("providers.json"), b"{\"providers\":[]}").unwrap();

    // Dry run writes nothing.
    let dry = push_all(&store, local.path(), &files(), true)
        .await
        .expect("dry");
    assert!(dry.dry_run);
    assert_eq!(dry.pushed.len(), 2);
    assert!(store.get("settings.json").await.expect("get").is_none());

    let pushed = push_all(&store, local.path(), &files(), false)
        .await
        .expect("push");
    assert_eq!(pushed.pushed.len(), 2);
    assert_eq!(
        store.get("settings.json").await.expect("get"),
        Some(b"{\"theme\":\"light\"}".to_vec())
    );
    // A second push is unchanged.
    let again = push_all(&store, local.path(), &files(), false)
        .await
        .expect("push2");
    assert!(again.unchanged.contains(&"settings.json".to_string()));

    // Remote-only change is pulled by two-way sync.
    store
        .put("providers.json", b"{\"providers\":[{\"id\":\"remote\"}]}")
        .await
        .expect("put");
    let report = sync_two_way(
        &store,
        local.path(),
        &files(),
        ConflictPolicy::LocalFirst,
        false,
    )
    .await
    .expect("sync");
    assert!(report.pulled.contains(&"providers.json".to_string()));
    assert_eq!(
        std::fs::read(local.path().join("providers.json")).unwrap(),
        b"{\"providers\":[{\"id\":\"remote\"}]}"
    );

    // Both sides change the same file -> LocalFirst keeps local.
    std::fs::write(
        local.path().join("settings.json"),
        b"{\"theme\":\"dark-local\"}",
    )
    .unwrap();
    store
        .put("settings.json", b"{\"theme\":\"dark-remote\"}")
        .await
        .unwrap();
    let report = sync_two_way(
        &store,
        local.path(),
        &files(),
        ConflictPolicy::LocalFirst,
        false,
    )
    .await
    .expect("sync conflict");
    assert_eq!(report.conflicts.len(), 1);
    assert_eq!(report.conflicts[0].resolution, "local-first");
    assert_eq!(
        store.get("settings.json").await.unwrap(),
        Some(b"{\"theme\":\"dark-local\"}".to_vec())
    );

    // RemoteFirst pulls the remote version (both sides changed again).
    std::fs::write(local.path().join("settings.json"), b"local-again").unwrap();
    store.put("settings.json", b"remote-wins").await.unwrap();
    let report = sync_two_way(
        &store,
        local.path(),
        &files(),
        ConflictPolicy::RemoteFirst,
        false,
    )
    .await
    .expect("remote first");
    assert_eq!(report.conflicts[0].resolution, "remote-first");
    assert_eq!(
        std::fs::read(local.path().join("settings.json")).unwrap(),
        b"remote-wins"
    );

    // KeepBoth writes a conflict copy of the remote version and pushes local.
    std::fs::write(local.path().join("settings.json"), b"local-keeper").unwrap();
    store.put("settings.json", b"remote-copy").await.unwrap();
    let report = sync_two_way(
        &store,
        local.path(),
        &files(),
        ConflictPolicy::KeepBoth,
        false,
    )
    .await
    .expect("keep both");
    assert_eq!(report.conflict_copies.len(), 1);
    let copy = local.path().join(&report.conflict_copies[0]);
    assert_eq!(std::fs::read(copy).unwrap(), b"remote-copy");
    assert_eq!(
        store.get("settings.json").await.unwrap(),
        Some(b"local-keeper".to_vec())
    );

    // diff reports absent/remote-only accurately.
    let diffs = diff(&store, local.path(), &files()).await.expect("diff");
    let settings = diffs.iter().find(|d| d.file == "settings.json").unwrap();
    assert_eq!(settings.status, "same");
    let plugins = diffs.iter().find(|d| d.file == "plugins.json").unwrap();
    assert_eq!(plugins.status, "absent");
}

#[tokio::test]
async fn s3_backend_signs_requests_and_round_trips() {
    let state = MockState::default();
    let base = serve(state.clone(), |s, m, u, h, b| async move {
        mock_s3(axum::extract::State(s), m, u, h, b).await
    })
    .await;
    let store = S3Store::new(
        reqwest::Client::new(),
        &base,
        "magpie-bucket",
        "config",
        "us-east-1",
        "AKIDEXAMPLE",
        "secret-example-key",
        None,
    );
    let local = tempfile::tempdir().unwrap();
    std::fs::write(local.path().join("settings.json"), b"{\"s3\":1}").unwrap();
    let report = push_all(&store, local.path(), &files(), false)
        .await
        .expect("s3 push");
    assert!(report.pushed.contains(&"settings.json".to_string()));
    assert_eq!(
        store.get("settings.json").await.expect("get"),
        Some(b"{\"s3\":1}".to_vec())
    );
    let listed = store.list("").await.expect("list");
    assert!(listed.contains(&"settings.json".to_string()));
    assert!(listed.contains(&"manifest.json".to_string()));

    let local2 = tempfile::tempdir().unwrap();
    pull_all(&store, local2.path(), &files(), false)
        .await
        .expect("pull");
    assert_eq!(
        std::fs::read(local2.path().join("settings.json")).unwrap(),
        b"{\"s3\":1}"
    );
}

#[tokio::test]
async fn github_backend_round_trips_through_contents_api() {
    let state = MockState::default();
    let base = serve(state.clone(), |s, m, u, h, b| async move {
        mock_github(axum::extract::State(s), m, u, h, b).await
    })
    .await;
    let store = GitHubStore::new(
        reqwest::Client::new(),
        &base,
        "owner",
        "repo",
        "main",
        "magpie",
        "test-token",
    );
    let local = tempfile::tempdir().unwrap();
    std::fs::write(local.path().join("providers.json"), b"{\"github\":true}").unwrap();
    let report = push_all(&store, local.path(), &files(), false)
        .await
        .expect("gh push");
    assert!(report.pushed.contains(&"providers.json".to_string()));
    // Update requires the existing sha; mock rejects updates without it.
    std::fs::write(local.path().join("providers.json"), b"{\"github\":2}").unwrap();
    push_all(&store, local.path(), &files(), false)
        .await
        .expect("gh update");
    assert_eq!(
        store.get("providers.json").await.expect("get"),
        Some(b"{\"github\":2}".to_vec())
    );
    let listed = store.list("").await.expect("list");
    assert!(listed.contains(&"providers.json".to_string()));
    assert_eq!(base64_decode(&base64_encode(b"abc")).unwrap(), b"abc");
}
