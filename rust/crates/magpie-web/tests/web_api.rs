//! Integration tests for the embedded Web UI API using `tower::ServiceExt`.

use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode, header};
use magpie_storage::{Database, UsageRecord};
use magpie_web::{WebState, build_router};
use serde_json::{Value, json};
use tower::ServiceExt;

const KEY: &str = "test-local-key-0123456789abcdef";

async fn send(
    state: &WebState,
    method: Method,
    uri: &str,
    extra: &[(&str, &str)],
    body: Option<Value>,
) -> (StatusCode, HeaderMap, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let mut has_host = false;
    let mut has_key = false;
    for (name, value) in extra {
        if name.eq_ignore_ascii_case("host") {
            has_host = true;
        }
        if name.eq_ignore_ascii_case("x-magpie-key") {
            has_key = true;
        }
        builder = builder.header(*name, *value);
    }
    if !has_host {
        builder = builder.header("host", "127.0.0.1:13426");
    }
    if !has_key {
        builder = builder.header("x-magpie-key", KEY);
    }
    let request = if let Some(value) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(value.to_string()))
            .expect("request")
    } else {
        builder.body(Body::empty()).expect("request")
    };
    let response = build_router(state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("body");
    let parsed = serde_json::from_slice(&bytes)
        .unwrap_or_else(|_| json!({ "text": String::from_utf8_lossy(&bytes) }));
    (status, headers, parsed)
}

async fn send_text(
    state: &WebState,
    uri: &str,
    extra: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut builder = Request::builder()
        .method(Method::GET)
        .uri(uri)
        .header("host", "127.0.0.1:13426");
    for (name, value) in extra {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(Body::empty()).expect("request");
    let response = build_router(state.clone())
        .oneshot(request)
        .await
        .expect("response");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), 16 * 1024 * 1024)
        .await
        .expect("body");
    (status, headers, String::from_utf8_lossy(&bytes).to_string())
}

fn new_state() -> (tempfile::TempDir, WebState) {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = WebState::with_key(dir.path(), KEY);
    (dir, state)
}

#[tokio::test]
async fn static_pages_and_generated_guard() {
    let (dir, state) = new_state();

    // Embedded index and sign-in page without an API key.
    let (status, headers, html) = send_text(&state, "/", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("<title>magpie</title>"));
    assert!(headers.get(header::CONTENT_SECURITY_POLICY).is_some());

    let (status, headers, html) = send_text(&state, "/signin", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(html.contains("MagpieRS"));
    assert!(
        headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|csp| csp.contains("frame-ancestors 'none'"))
    );
    assert_eq!(
        headers
            .get(header::REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("no-referrer")
    );

    let (status, _, css) = send_text(&state, "/assets/app.css", &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!css.is_empty());
    let (status, _, _) = send_text(&state, "/assets/../secret", &[]).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // API requires a key.
    let (status, _, _) = send(
        &state,
        Method::GET,
        "/api/settings",
        &[("x-magpie-key", "wrong")],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    // Host allow-list.
    let (status, _, _) = send(
        &state,
        Method::GET,
        "/api/settings",
        &[("host", "evil.example:13426")],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // Cross-origin POST rejected even with a valid key.
    let (status, _, _) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[("origin", "https://evil.example"), ("x-magpie-key", KEY)],
        Some(json!({"theme": "dark"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _, _) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[("sec-fetch-site", "cross-site"), ("x-magpie-key", KEY)],
        Some(json!({"theme": "dark"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Same-origin POST allowed.
    let (status, _, _) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[
            ("origin", "http://127.0.0.1:13426"),
            ("host", "127.0.0.1:13426"),
            ("x-magpie-key", KEY),
        ],
        Some(json!({"theme": "dark"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // An enabled caller key is accepted as a Bearer token.
    std::fs::write(
        dir.path().join("caller-keys.json"),
        json!([{"id": "cli", "name": "CLI", "secret": "caller-secret-1234567890", "lan": false}])
            .to_string(),
    )
    .expect("write");
    let (status, _, _) = send(
        &state,
        Method::GET,
        "/api/settings",
        &[("authorization", "Bearer caller-secret-1234567890")],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (status, _, ping) = send(&state, Method::GET, "/api/browserext/ping", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(ping["protocol"], "magpie-rs-browserext/1");
}

#[tokio::test]
async fn settings_are_lossless_and_validate_fields() {
    let (dir, state) = new_state();
    let fixture = include_str!("../../magpie-core/tests/fixtures/settings_full_346.json");
    let original: Value = serde_json::from_str(fixture).expect("fixture json");
    let original_keys = original.as_object().expect("object").len();
    assert!(original_keys >= 300, "fixture keys {original_keys}");
    std::fs::write(dir.path().join("settings.json"), original.to_string()).expect("write");

    let (status, _, got) = send(&state, Method::GET, "/api/settings", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(got.as_object().expect("object").len(), original_keys);

    // Patch a known field and an unknown field: both merge, old fields stay.
    let (status, _, merged) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[],
        Some(json!({"theme": "dark", "futureField": {"x": 1}, "port": 13425})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(merged["theme"], "dark");
    assert_eq!(merged["futureField"]["x"], 1);
    assert_eq!(merged["port"], 13425);
    assert_eq!(merged.as_object().expect("object").len(), original_keys + 1);
    assert_eq!(merged["lang"], original["lang"]);

    // Invalid values return field-level errors and do not touch the file.
    let (status, _, error) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[],
        Some(json!({"port": 3425})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(
        error["errors"]["port"]
            .as_str()
            .is_some_and(|m| m.contains("3425"))
    );
    let (status, _, error) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[],
        Some(json!({"port": 80, "host": "bad host!", "theme": "neon"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error["errors"]["port"].is_string());
    assert!(error["errors"]["host"].is_string());
    assert!(error["errors"]["theme"].is_string());
    let (status, _, _) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[],
        Some(json!({"textSize": 999, "accent": "nothex"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, _, _) = send(
        &state,
        Method::POST,
        "/api/settings",
        &[],
        Some(json!({"redactWords": "not-array"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // File on disk kept the valid patch and still parses through magpie-core.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("settings.json")).expect("read"),
    )
    .expect("saved json");
    assert_eq!(saved["theme"], "dark");
    let parsed: magpie_core::Settings = serde_json::from_value(saved).expect("core settings");
    assert_eq!(parsed.port, Some(13425));
}

#[tokio::test]
async fn providers_groups_and_plugins_api() {
    let (dir, state) = new_state();
    let fixture = include_str!("../../magpie-core/tests/fixtures/providers_sanitized.json");
    let original: Value = serde_json::from_str(fixture).expect("fixture");
    std::fs::write(dir.path().join("providers.json"), original.to_string()).expect("write");
    std::fs::write(
        dir.path().join("plugins.json"),
        json!({"plugins": [{"name": "demo"}]}).to_string(),
    )
    .expect("write");

    let (status, _, listing) = send(&state, Method::GET, "/api/providers", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    let providers = listing["providers"].as_array().expect("array");
    assert!(!providers.is_empty());
    for provider in providers {
        let masked = provider["key_masked"].as_str().unwrap_or("");
        assert!(!masked.is_empty() || !provider["has_key"].as_bool().unwrap_or(false));
        assert!(!masked.starts_with("sk-") || masked.contains("…") || masked.contains('*'));
    }

    // Create a new provider with a synthetic key.
    let (status, _, created) = send(
        &state,
        Method::POST,
        "/api/providers",
        &[],
        Some(json!({
            "id": "web-new",
            "name": "Web Added",
            "base_url": "http://127.0.0.1:18424/v1",
            "models": "model-a, model-b",
            "key": "sk-web-test-001"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "create: {created}");
    assert_eq!(created["created"], true);

    // Editing with an empty key keeps the stored secret.
    let (status, _, _) = send(
        &state,
        Method::POST,
        "/api/providers",
        &[],
        Some(json!({"id": "web-new", "name": "Web Renamed", "models": ["model-c"], "key": ""})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("providers.json")).expect("read"),
    )
    .expect("json");
    let entry = saved["providers"]
        .as_array()
        .and_then(|items| items.iter().find(|p| p["id"] == "web-new"))
        .expect("saved provider");
    assert_eq!(entry["name"], "Web Renamed");
    assert_eq!(entry["key"], "sk-web-test-001");
    assert_eq!(entry["models"], json!(["model-c"]));

    // Invalid inputs.
    let (status, _, error) = send(
        &state,
        Method::POST,
        "/api/providers",
        &[],
        Some(json!({"id": "bad id", "base_url": "file:///etc/passwd"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(error["errors"]["provider.id"].is_string());
    assert!(error["errors"]["base_url"].is_string());

    let (status, _, groups) = send(&state, Method::GET, "/api/groups", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(groups["groups"].is_array());
    let (status, _, plugins) = send(&state, Method::GET, "/api/plugins", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(plugins["plugins"][0]["name"], "demo");
}

#[tokio::test]
async fn usage_aggregation_csv_and_artifacts_security() {
    let (dir, state) = new_state();
    let db_path = dir.path().join("usage.db");
    {
        let db = Database::open(&db_path).expect("db");
        let now = magpie_storage::now_ms();
        for (offset, model, tokens, cost) in
            [(0i64, "gpt-a", 100i64, 0.25f64), (1000, "gpt-b", 400, 0.75)]
        {
            db.insert_usage(&UsageRecord {
                ts_ms: now - offset,
                provider_id: Some("prov".to_string()),
                model: Some(model.to_string()),
                protocol: Some("openai-chat".to_string()),
                caller_key_id: Some("key-1".to_string()),
                prompt_tokens: tokens / 2,
                completion_tokens: tokens / 2,
                total_tokens: tokens,
                cost_usd: cost,
                status: Some(200),
                stream: false,
                latency_ms: Some(50),
                ..UsageRecord::default()
            })
            .expect("usage");
        }
        db.put_artifact_doc("/notes/a.md", "<script>alert(1)</script> hello", now)
            .expect("artifact");
    }

    let (status, _, usage) = send(&state, Method::GET, "/api/usage?range=all", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(usage["overview"]["requests"], 2);
    assert_eq!(usage["overview"]["total_tokens"], 500);
    assert_eq!(usage["models"].as_array().map_or(0, Vec::len), 2);
    assert!(!usage["series"].as_array().expect("series").is_empty());
    assert_eq!(usage["recent"].as_array().map_or(0, Vec::len), 2);
    assert_eq!(usage["artifacts"]["docs"], 1);

    let (status, headers, csv) = send_text(
        &state,
        "/api/usage?range=all&format=csv",
        &[("x-magpie-key", KEY)],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/csv"))
    );
    assert!(headers.get(header::CONTENT_DISPOSITION).is_some());
    assert!(csv.starts_with("ts_ms,provider_id,model"));
    assert!(csv.contains("gpt-a"));

    let (status, _, _) = send(&state, Method::GET, "/api/usage?range=year", &[], None).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Artifact listing and hardened preview.
    let (status, _, listing) = send(&state, Method::GET, "/api/artifacts", &[], None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(listing["total_docs"], 1);
    let (status, headers, preview) = send(
        &state,
        Method::GET,
        "/api/artifacts/content?path=%2Fnotes%2Fa.md",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        preview["body"]
            .as_str()
            .is_some_and(|b| b.contains("<script>"))
    );
    let csp = headers
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(csp.contains("sandbox"));
    assert!(csp.contains("default-src 'none'"));
    assert_eq!(
        headers
            .get(header::REFERRER_POLICY)
            .and_then(|v| v.to_str().ok()),
        Some("no-referrer")
    );
    assert_eq!(
        headers
            .get(header::X_CONTENT_TYPE_OPTIONS)
            .and_then(|v| v.to_str().ok()),
        Some("nosniff")
    );

    // Traversal rejected.
    let (status, _, _) = send(
        &state,
        Method::GET,
        "/api/artifacts/content?path=%2F..%2Fetc%2Fpasswd",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, _, _) = send(
        &state,
        Method::GET,
        "/api/artifacts/export?path=%2Fnotes%2Fa.md",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, headers, _) = send_text(
        &state,
        "/api/artifacts/export?path=%2Fnotes%2Fa.md",
        &[("x-magpie-key", KEY)],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        headers
            .get(header::CONTENT_DISPOSITION)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("attachment; filename=\"notes_a.md\""))
    );

    // Share capability link serves plain text with sandbox CSP.
    let (status, _, share) = send(
        &state,
        Method::POST,
        "/api/artifacts/share",
        &[],
        Some(json!({"path": "/notes/a.md"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let url = share["url"].as_str().expect("share url");
    let (status, headers, body) = send_text(&state, url, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/plain; charset=utf-8")
    );
    assert!(
        headers
            .get(header::CONTENT_SECURITY_POLICY)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|csp| csp.contains("sandbox"))
    );
    assert!(body.contains("<script>"));
    let (status, _, _) = send_text(&state, "/share/deadbeefdeadbeefdeadbeef", &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Link check never fetches and redacts query secrets.
    let (status, _, link) = send(
        &state,
        Method::GET,
        "/api/artifacts/link-check?url=https%3A%2F%2Fuser%3Apass%40evil.example%2Fa%3Ftoken%3Dsecret",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(link["allowed_scheme"], true);
    assert_eq!(link["has_credentials"], true);
    assert_eq!(link["fetched"], false);
    assert!(!link["url"].as_str().unwrap_or("").contains("secret"));
    assert!(!link["url"].as_str().unwrap_or("").contains("pass"));
    let (status, _, link) = send(
        &state,
        Method::GET,
        "/api/artifacts/link-check?url=file%3A%2F%2F%2Fetc%2Fpasswd",
        &[],
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(link["allowed_scheme"], false);
}
