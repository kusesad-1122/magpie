//! Gateway integration tests against local mock upstream servers.
//!
//! No external network or real API keys are used: every upstream is an axum
//! server bound to 127.0.0.1 with an ephemeral port.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use futures::StreamExt;
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;

use magpie_core::{CallerKey, Provider, ProvidersConfig, Settings};
use magpie_gateway::{BreakerConfig, GatewayState, build_router};

fn provider(id: &str, base_field: &str, base: &str, models: &[&str]) -> Provider {
    let mut object = json!({
        "id": id,
        "name": id,
        "key": format!("{id}-secret-key"),
        "models": models,
    });
    object[base_field] = json!(base);
    serde_json::from_value(object).expect("provider fixture")
}

fn providers(list: Vec<Provider>) -> ProvidersConfig {
    serde_json::from_value(json!({ "providers": list })).expect("providers fixture")
}

fn settings(value: Value) -> Settings {
    serde_json::from_value(value).expect("settings fixture")
}

fn gateway_state(
    list: Vec<Provider>,
    settings_value: Value,
    keys: Vec<CallerKey>,
    breaker: BreakerConfig,
) -> Arc<GatewayState> {
    Arc::new(GatewayState::from_parts(
        settings(settings_value),
        providers(list),
        keys,
        breaker,
    ))
}

async fn spawn(router: Router) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (format!("http://{addr}"), handle)
}

async fn spawn_gateway(state: Arc<GatewayState>) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let app = build_router(state);
    let handle = tokio::spawn(async move {
        let _ = axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await;
    });
    (format!("http://{addr}"), handle)
}

fn sse_response(
    stream: impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static,
) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header("content-type", "text/event-stream")
        .body(Body::from_stream(stream))
        .expect("sse response")
}

fn channel_stream(
    rx: tokio::sync::mpsc::Receiver<Result<Bytes, std::io::Error>>,
) -> impl futures::Stream<Item = Result<Bytes, std::io::Error>> + Send + 'static {
    futures::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    })
}

fn openai_completion(content: &str, prompt: u64, completion: u64) -> Value {
    json!({
        "id": "chatcmpl-mock",
        "object": "chat.completion",
        "created": 1,
        "model": "mock",
        "choices": [{
            "index": 0,
            "message": { "role": "assistant", "content": content },
            "finish_reason": "stop"
        }],
        "usage": {
            "prompt_tokens": prompt,
            "completion_tokens": completion,
            "total_tokens": prompt + completion
        }
    })
}

#[tokio::test]
async fn chat_non_stream_passthrough_records_usage_and_auth() {
    let hits = Arc::new(AtomicUsize::new(0));
    let last_auth = Arc::new(Mutex::new(String::new()));
    let hits_c = hits.clone();
    let auth_c = last_auth.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, Json(_body): Json<Value>| {
            let hits = hits_c.clone();
            let last_auth = auth_c.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                *last_auth.lock().unwrap() = headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or("")
                    .to_string();
                Json(openai_completion("pong", 5, 3))
            }
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "prov",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({"model": "gpt-test", "messages": [{"role": "user", "content": "ping"}]}))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["choices"][0]["message"]["content"], "pong");
    assert_eq!(body["usage"]["total_tokens"], 8);
    assert_eq!(hits.load(Ordering::SeqCst), 1);
    assert_eq!(*last_auth.lock().unwrap(), "Bearer prov-secret-key");

    let snapshot = state.ledger.snapshot("local");
    assert_eq!(snapshot.used_tokens, 8);
    assert_eq!(snapshot.requests, 1);
    assert_eq!(snapshot.in_flight, 0);
    assert_eq!(snapshot.reserved_tokens, 0);
}

#[tokio::test]
async fn chat_stream_passthrough_is_incremental_and_injects_usage_option() {
    let gate = Arc::new(Notify::new());
    let gate_c = gate.clone();
    let seen_body = Arc::new(Mutex::new(Value::Null));
    let seen_body_c = seen_body.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let gate = gate_c.clone();
            let seen_body = seen_body_c.clone();
            async move {
                *seen_body.lock().unwrap() = body;
                let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);
                tokio::spawn(async move {
                    let _ = tx
                        .send(Ok(Bytes::from(
                            "data: {\"id\":\"c1\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"},\"finish_reason\":null}]}\n\n",
                        )))
                        .await;
                    gate.notified().await;
                    let _ = tx
                        .send(Ok(Bytes::from(
                            "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2,\"total_tokens\":7}}\n\n",
                        )))
                        .await;
                    let _ = tx.send(Ok(Bytes::from("data: [DONE]\n\n"))).await;
                });
                sse_response(channel_stream(rx))
            }
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "prov",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({
            "model": "gpt-test",
            "stream": true,
            "messages": [{"role": "user", "content": "ping"}]
        }))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    assert!(
        response
            .headers()
            .get("content-type")
            .and_then(|value| value.to_str().ok())
            .unwrap_or("")
            .contains("text/event-stream")
    );

    let mut stream = response.bytes_stream();
    let first = stream.next().await.expect("first chunk").expect("bytes");
    let first_text = String::from_utf8_lossy(&first);
    assert!(
        first_text.contains("Hel"),
        "first chunk must arrive before upstream finishes: {first_text}"
    );

    gate.notify_one();
    let mut rest = Vec::new();
    while let Some(chunk) = stream.next().await {
        rest.extend_from_slice(&chunk.expect("chunk"));
    }
    let rest_text = String::from_utf8_lossy(&rest);
    assert!(rest_text.contains("lo"));
    assert!(rest_text.contains("[DONE]"));

    let body = seen_body.lock().unwrap().clone();
    assert_eq!(body["stream_options"]["include_usage"], json!(true));

    tokio::time::sleep(Duration::from_millis(30)).await;
    let snapshot = state.ledger.snapshot("local");
    assert_eq!(snapshot.used_tokens, 7);
    assert_eq!(snapshot.in_flight, 0);
}

#[tokio::test]
async fn openai_chat_to_anthropic_non_stream_and_stream() {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen_c = seen.clone();
    let upstream = Router::new().route(
        "/v1/messages",
        post(move |Json(body): Json<Value>| {
            let seen = seen_c.clone();
            async move {
                seen.lock().unwrap().push(body.clone());
                if body.get("stream").and_then(Value::as_bool) == Some(true) {
                    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);
                    tokio::spawn(async move {
                        let events = [
                            "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-test\",\"usage\":{\"input_tokens\":11}}}\n\n",
                            "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
                            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hello\"}}\n\n",
                            "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\" claude\"}}\n\n",
                            "event: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n",
                            "event: message_stop\ndata: {\"type\":\"message_stop\"}\n\n",
                        ];
                        for event in events {
                            let _ = tx.send(Ok(Bytes::from(event))).await;
                        }
                    });
                    return sse_response(channel_stream(rx));
                }
                Json(json!({
                    "id": "msg_1",
                    "type": "message",
                    "role": "assistant",
                    "model": "claude-test",
                    "content": [{"type": "text", "text": "hi from claude"}],
                    "stop_reason": "end_turn",
                    "usage": {"input_tokens": 11, "output_tokens": 4}
                }))
                .into_response()
            }
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "claude",
            "anthropic",
            &upstream_url,
            &["claude-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({
            "model": "claude-test",
            "max_tokens": 128,
            "messages": [
                {"role": "system", "content": "be brief"},
                {"role": "user", "content": "hi"}
            ]
        }))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["choices"][0]["message"]["content"], "hi from claude");
    assert_eq!(body["usage"]["prompt_tokens"], 11);
    assert_eq!(body["usage"]["completion_tokens"], 4);
    assert_eq!(body["usage"]["total_tokens"], 15);

    let first_seen = seen.lock().unwrap()[0].clone();
    assert_eq!(first_seen["system"], "be brief");
    assert_eq!(first_seen["max_tokens"], 128);
    assert_eq!(first_seen["messages"][0]["role"], "user");

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({
            "model": "claude-test",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("stream send");
    assert_eq!(response.status(), 200);
    let text = response.text().await.expect("stream text");
    assert!(text.contains("\"content\":\"Hello\""), "{text}");
    assert!(text.contains("\"content\":\" claude\""), "{text}");
    assert!(text.contains("[DONE]"), "{text}");
    let json_chunks: Vec<Value> = text
        .lines()
        .filter_map(|line| line.strip_prefix("data: "))
        .filter(|data| *data != "[DONE]")
        .filter_map(|data| serde_json::from_str(data).ok())
        .collect();
    assert!(
        json_chunks
            .iter()
            .any(|chunk| { chunk["choices"][0]["finish_reason"].as_str() == Some("stop") })
    );

    tokio::time::sleep(Duration::from_millis(30)).await;
    // Non-stream (15) + stream (11 in + 4 out = 15) both settle in the ledger.
    assert_eq!(state.ledger.snapshot("local").used_tokens, 30);
}

#[tokio::test]
async fn chat_to_gemini_and_gemini_native_passthrough() {
    let gemini_bodies = Arc::new(Mutex::new(Vec::<Value>::new()));
    let bodies_c = gemini_bodies.clone();
    let upstream = Router::new().route(
        "/v1beta/models/{model_action}",
        post(
            move |Path(model_action): Path<String>, Json(body): Json<Value>| {
                let bodies = bodies_c.clone();
                async move {
                    let converted = body.get("model").is_some();
                    bodies.lock().unwrap().push(body);
                    if model_action.ends_with(":streamGenerateContent") {
                        let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);
                        tokio::spawn(async move {
                            let _ = tx
                                .send(Ok(Bytes::from(
                                    "data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"gem\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":3,\"candidatesTokenCount\":1,\"totalTokenCount\":4}}\n\n",
                                )))
                                .await;
                        });
                        return sse_response(channel_stream(rx));
                    }
                    let (text, prompt, completion) = if converted {
                        ("gem", 3, 1)
                    } else {
                        ("native-gem", 2, 2)
                    };
                    Json(json!({
                        "candidates": [{
                            "content": {"role": "model", "parts": [{"text": text}]},
                            "finishReason": "STOP",
                            "index": 0
                        }],
                        "usageMetadata": {
                            "promptTokenCount": prompt,
                            "candidatesTokenCount": completion,
                            "totalTokenCount": prompt + completion
                        }
                    }))
                    .into_response()
                }
            },
        ),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "gem",
            "gemini",
            &format!("{upstream_url}/v1beta"),
            &["gemini-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({
            "model": "gemini-test",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["choices"][0]["message"]["content"], "gem");
    assert_eq!(body["usage"]["total_tokens"], 4);
    let seen = gemini_bodies.lock().unwrap()[0].clone();
    assert_eq!(seen["contents"][0]["parts"][0]["text"], "hi");

    let response = client
        .post(format!(
            "{gateway_url}/v1beta/models/gemini-test:generateContent"
        ))
        .json(&json!({
            "contents": [{"role": "user", "parts": [{"text": "hi"}]}]
        }))
        .send()
        .await
        .expect("native gemini");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(
        body["candidates"][0]["content"]["parts"][0]["text"],
        "native-gem"
    );
}

#[tokio::test]
async fn messages_endpoint_with_openai_upstream_and_stream_conversion() {
    let seen = Arc::new(Mutex::new(Vec::<Value>::new()));
    let seen_c = seen.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let seen = seen_c.clone();
            async move {
                seen.lock().unwrap().push(body.clone());
                if body.get("stream").and_then(Value::as_bool) == Some(true) {
                    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);
                    tokio::spawn(async move {
                        let _ = tx
                            .send(Ok(Bytes::from(
                                "data: {\"id\":\"c1\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"},\"finish_reason\":null}]}\n\n",
                            )))
                            .await;
                        let _ = tx
                            .send(Ok(Bytes::from(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":4,\"completion_tokens\":2,\"total_tokens\":6}}\n\n",
                            )))
                            .await;
                        let _ = tx.send(Ok(Bytes::from("data: [DONE]\n\n"))).await;
                    });
                    return sse_response(channel_stream(rx));
                }
                Json(openai_completion("from chat", 6, 2)).into_response()
            }
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();

    let response = client
        .post(format!("{gateway_url}/v1/messages"))
        .json(&json!({
            "model": "gpt-test",
            "max_tokens": 64,
            "system": "sys",
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["type"], "message");
    assert_eq!(body["content"][0]["text"], "from chat");
    assert_eq!(body["stop_reason"], "end_turn");
    assert_eq!(body["usage"]["input_tokens"], 6);
    assert_eq!(body["usage"]["output_tokens"], 2);
    let seen_body = seen.lock().unwrap()[0].clone();
    assert_eq!(seen_body["messages"][0]["role"], "system");
    assert_eq!(seen_body["messages"][0]["content"], "sys");

    let response = client
        .post(format!("{gateway_url}/v1/messages"))
        .json(&json!({
            "model": "gpt-test",
            "max_tokens": 64,
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("stream");
    assert_eq!(response.status(), 200);
    let text = response.text().await.expect("text");
    assert!(text.contains("event: message_start"), "{text}");
    assert!(text.contains("event: content_block_delta"), "{text}");
    assert!(text.contains("event: message_stop"), "{text}");
}

#[tokio::test]
async fn responses_endpoint_with_chat_upstream_non_stream_and_stream() {
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| async move {
            if body.get("stream").and_then(Value::as_bool) == Some(true) {
                let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(8);
                tokio::spawn(async move {
                    let _ = tx
                        .send(Ok(Bytes::from(
                            "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Hello\"}}]}\n\n",
                        )))
                        .await;
                    let _ = tx
                        .send(Ok(Bytes::from(
                            "data: {\"choices\":[{\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":2,\"total_tokens\":9}}\n\n",
                        )))
                        .await;
                    let _ = tx.send(Ok(Bytes::from("data: [DONE]\n\n"))).await;
                });
                return sse_response(channel_stream(rx));
            }
            Json(openai_completion("hello responses", 7, 2)).into_response()
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state).await;
    let client = reqwest::Client::new();

    let response = client
        .post(format!("{gateway_url}/v1/responses"))
        .json(&json!({
            "model": "gpt-test",
            "instructions": "be terse",
            "input": "hi",
            "max_output_tokens": 32
        }))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["object"], "response");
    assert_eq!(body["output_text"], "hello responses");
    assert_eq!(body["usage"]["total_tokens"], 9);

    let response = client
        .post(format!("{gateway_url}/v1/responses"))
        .json(&json!({"model": "gpt-test", "input": "hi", "stream": true}))
        .send()
        .await
        .expect("stream");
    assert_eq!(response.status(), 200);
    let text = response.text().await.expect("text");
    assert!(text.contains("event: response.created"), "{text}");
    assert!(text.contains("event: response.output_text.delta"), "{text}");
    assert!(text.contains("event: response.completed"), "{text}");
}

#[tokio::test]
async fn embeddings_passthrough_and_models_listing() {
    let upstream = Router::new()
        .route(
            "/v1/embeddings",
            post(|Json(body): Json<Value>| async move {
                Json(json!({
                    "object": "list",
                    "data": [{"object": "embedding", "index": 0, "embedding": [0.1, 0.2]}],
                    "model": body["model"],
                    "usage": {"prompt_tokens": 2, "total_tokens": 2}
                }))
            }),
        )
        .route(
            "/v1/chat/completions",
            post(|| async { Json(openai_completion("ok", 1, 1)) }),
        );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["embed-test", "gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state).await;
    let client = reqwest::Client::new();

    let response = client
        .post(format!("{gateway_url}/v1/embeddings"))
        .json(&json!({"model": "embed-test", "input": "hello"}))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["data"][0]["embedding"][0], 0.1);
    assert_eq!(body["usage"]["prompt_tokens"], 2);

    let response = client
        .get(format!("{gateway_url}/v1/models"))
        .send()
        .await
        .expect("models");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    let ids: Vec<&str> = body["data"]
        .as_array()
        .expect("data")
        .iter()
        .filter_map(|entry| entry["id"].as_str())
        .collect();
    assert!(ids.contains(&"oai/embed-test"));
    assert!(ids.contains(&"oai/gpt-test"));

    let health: Value = client
        .get(format!("{gateway_url}/health"))
        .send()
        .await
        .expect("health")
        .json()
        .await
        .expect("json");
    assert_eq!(health["ok"], true);
}

#[tokio::test]
async fn failover_on_429_and_circuit_breaker_opens_then_recovers() {
    let bad_hits = Arc::new(AtomicUsize::new(0));
    let good_hits = Arc::new(AtomicUsize::new(0));
    let bad_ok = Arc::new(AtomicBool::new(false));
    let bad_c = bad_hits.clone();
    let good_c = good_hits.clone();
    let bad_ok_c = bad_ok.clone();
    let upstream = Router::new()
        .route(
            "/bad/v1/chat/completions",
            post(move || {
                let hits = bad_c.clone();
                let ok = bad_ok_c.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    if ok.load(Ordering::SeqCst) {
                        Json(openai_completion("recovered", 1, 1)).into_response()
                    } else {
                        (
                            StatusCode::TOO_MANY_REQUESTS,
                            Json(json!({"error": {"message": "rate limited"}})),
                        )
                            .into_response()
                    }
                }
            }),
        )
        .route(
            "/good/v1/chat/completions",
            post(move || {
                let hits = good_c.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    Json(openai_completion("good", 2, 2))
                }
            }),
        );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![
            {
                let mut bad = provider(
                    "bad",
                    "chat",
                    &format!("{upstream_url}/bad/v1"),
                    &["gpt-test"],
                );
                bad.key_weight = Some(2);
                bad
            },
            provider(
                "good",
                "chat",
                &format!("{upstream_url}/good/v1"),
                &["gpt-test"],
            ),
        ],
        json!({"retryCount": 0, "retryCodes": "429,500"}),
        vec![],
        BreakerConfig {
            failure_threshold: 2,
            base_backoff: Duration::from_millis(120),
            max_backoff: Duration::from_millis(500),
        },
    );
    let (gateway_url, _g) = spawn_gateway(state).await;
    let client = reqwest::Client::new();
    let send = || {
        client
            .post(format!("{gateway_url}/v1/chat/completions"))
            .json(&json!({"model": "gpt-test", "messages": [{"role": "user", "content": "hi"}]}))
            .send()
    };

    // Request 1: bad fails 429, good succeeds.
    let response = send().await.expect("req1");
    assert_eq!(response.status(), 200);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["choices"][0]["message"]["content"], "good");
    assert_eq!(bad_hits.load(Ordering::SeqCst), 1);
    assert_eq!(good_hits.load(Ordering::SeqCst), 1);

    // Request 2: bad fails again -> breaker threshold (2) opens.
    let response = send().await.expect("req2");
    assert_eq!(response.status(), 200);
    assert_eq!(bad_hits.load(Ordering::SeqCst), 2);
    assert_eq!(good_hits.load(Ordering::SeqCst), 2);

    // Request 3: breaker open -> bad is skipped without a hit.
    let response = send().await.expect("req3");
    assert_eq!(response.status(), 200);
    assert_eq!(bad_hits.load(Ordering::SeqCst), 2);
    assert_eq!(good_hits.load(Ordering::SeqCst), 3);

    // After the backoff, the half-open probe reaches bad again and succeeds.
    bad_ok.store(true, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(180)).await;
    let response = send().await.expect("req4");
    assert_eq!(response.status(), 200);
    assert_eq!(bad_hits.load(Ordering::SeqCst), 3);
    let body: Value = response.json().await.expect("json");
    assert_eq!(body["choices"][0]["message"]["content"], "recovered");
}

#[tokio::test]
async fn in_place_retry_count_and_retry_codes() {
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_c = hits.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let hits = hits_c.clone();
            async move {
                let count = hits.fetch_add(1, Ordering::SeqCst) + 1;
                if count < 3 {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        Json(json!({"error": {"message": "boom"}})),
                    )
                        .into_response()
                } else {
                    Json(openai_completion("third time", 1, 1)).into_response()
                }
            }
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({"retryCount": 2, "retryCodes": "500"}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state).await;
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({"model": "gpt-test", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    assert_eq!(hits.load(Ordering::SeqCst), 3);

    // retryCount 0 surfaces the upstream 500 without retrying.
    let hits0 = Arc::new(AtomicUsize::new(0));
    let hits0_c = hits0.clone();
    let upstream0 = Router::new().route(
        "/v1/chat/completions",
        post(move || {
            let hits = hits0_c.clone();
            async move {
                hits.fetch_add(1, Ordering::SeqCst);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({"error": {"message": "boom"}})),
                )
                    .into_response()
            }
        }),
    );
    let (upstream0_url, _u0) = spawn(upstream0).await;
    let state0 = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream0_url}/v1"),
            &["gpt-test"],
        )],
        json!({"retryCount": 0, "retryCodes": "500"}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway0_url, _g0) = spawn_gateway(state0).await;
    let response = client
        .post(format!("{gateway0_url}/v1/chat/completions"))
        .json(&json!({"model": "gpt-test", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 500);
    assert_eq!(hits0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn caller_key_auth_local_key_and_lan_policy() {
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(|| async { Json(openai_completion("ok", 1, 1)) }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let keys = vec![
        CallerKey {
            id: "k1".to_string(),
            lan: true,
            name: "LAN key".to_string(),
            secret: "caller-secret-1".to_string(),
            extra: Default::default(),
        },
        CallerKey {
            id: "k2".to_string(),
            lan: false,
            name: "Disabled".to_string(),
            secret: "caller-secret-2".to_string(),
            extra: [("off".to_string(), json!(true))].into_iter().collect(),
        },
    ];
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({"localKey": true, "lanKey": "local-secret-value", "lan": false}),
        keys,
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();
    let body = json!({"model": "gpt-test", "messages": [{"role": "user", "content": "hi"}]});

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&body)
        .send()
        .await
        .expect("no key");
    assert_eq!(response.status(), 401);

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .header("authorization", "Bearer local-secret-value")
        .json(&body)
        .send()
        .await
        .expect("local key");
    assert_eq!(response.status(), 200);

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .header("x-api-key", "caller-secret-1")
        .json(&body)
        .send()
        .await
        .expect("caller key");
    assert_eq!(response.status(), 200);

    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .header("authorization", "Bearer caller-secret-2")
        .json(&body)
        .send()
        .await
        .expect("disabled key");
    assert_eq!(response.status(), 401);

    // LAN policy: remote callers are refused while lan is off.
    assert!(
        state
            .authorize_presented(Some("caller-secret-1"), false)
            .is_err()
    );

    let lan_state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({"lan": true}),
        vec![
            CallerKey {
                id: "k1".to_string(),
                lan: true,
                name: "LAN key".to_string(),
                secret: "caller-secret-1".to_string(),
                extra: Default::default(),
            },
            CallerKey {
                id: "k2".to_string(),
                lan: false,
                name: "Local only".to_string(),
                secret: "caller-secret-2".to_string(),
                extra: Default::default(),
            },
        ],
        BreakerConfig::default(),
    );
    let ctx = lan_state
        .authorize_presented(Some("caller-secret-1"), false)
        .expect("lan key");
    assert_eq!(ctx.key_id.as_deref(), Some("k1"));
    assert!(
        lan_state
            .authorize_presented(Some("caller-secret-2"), false)
            .is_err()
    );
}

#[tokio::test]
async fn client_disconnect_releases_quota_guard() {
    let started = Arc::new(Notify::new());
    let started_c = started.clone();
    let release = Arc::new(Notify::new());
    let release_c = release.clone();
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<Value>| {
            let started = started_c.clone();
            let release = release_c.clone();
            async move {
                if body.get("stream").and_then(Value::as_bool) == Some(true) {
                    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(4);
                    tokio::spawn(async move {
                        let _ = tx
                            .send(Ok(Bytes::from(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"first\"}}]}\n\n",
                            )))
                            .await;
                        started.notify_one();
                        release.notified().await;
                        let _ = tx
                            .send(Ok(Bytes::from(
                                "data: {\"choices\":[{\"delta\":{\"content\":\"late\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":1,\"total_tokens\":2}}\n\n",
                            )))
                            .await;
                    });
                    return sse_response(channel_stream(rx));
                }
                started.notify_one();
                release.notified().await;
                Json(openai_completion("late", 1, 1)).into_response()
            }
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();

    // Non-stream: cancel the client future while the upstream is blocked.
    let request = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({"model": "gpt-test", "messages": [{"role": "user", "content": "hi"}]}))
        .send();
    let timeout = tokio::time::timeout(Duration::from_millis(60), request).await;
    assert!(
        timeout.is_err(),
        "request should still be waiting on upstream"
    );
    started.notified().await;
    tokio::time::sleep(Duration::from_millis(80)).await;
    let snapshot = state.ledger.snapshot("local");
    assert_eq!(
        snapshot.in_flight, 0,
        "aborted request must release its slot"
    );
    assert_eq!(
        snapshot.reserved_tokens, 0,
        "aborted request must release its reservation"
    );

    // Stream: read the first chunk, then drop the body stream.
    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({
            "model": "gpt-test",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("stream send");
    let mut stream = response.bytes_stream();
    let first = stream.next().await.expect("first").expect("bytes");
    assert!(String::from_utf8_lossy(&first).contains("first"));
    drop(stream);
    release.notify_waiters();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let snapshot = state.ledger.snapshot("local");
    assert_eq!(
        snapshot.in_flight, 0,
        "dropped stream must release its slot"
    );
    assert_eq!(
        snapshot.reserved_tokens, 0,
        "dropped stream must release its reservation"
    );
}

#[tokio::test]
async fn large_sse_stream_is_forwarded_chunk_by_chunk() {
    const CHUNKS: usize = 2000;
    let upstream = Router::new().route(
        "/v1/chat/completions",
        post(move || async move {
            let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(64);
            tokio::spawn(async move {
                for index in 0..CHUNKS {
                    let event = "data: {\"choices\":[{\"delta\":{\"content\":\"x\"},\"finish_reason\":null}]}\n\n";
                    if tx.send(Ok(Bytes::from_static(event.as_bytes()))).await.is_err() {
                        return;
                    }
                    if index == CHUNKS - 1 {
                        let _ = tx
                            .send(Ok(Bytes::from(
                                "data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1000,\"completion_tokens\":2000,\"total_tokens\":3000}}\n\n",
                            )))
                            .await;
                        let _ = tx.send(Ok(Bytes::from("data: [DONE]\n\n"))).await;
                    }
                }
            });
            sse_response(channel_stream(rx))
        }),
    );
    let (upstream_url, _u) = spawn(upstream).await;
    let state = gateway_state(
        vec![provider(
            "oai",
            "chat",
            &format!("{upstream_url}/v1"),
            &["gpt-test"],
        )],
        json!({}),
        vec![],
        BreakerConfig::default(),
    );
    let (gateway_url, _g) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&json!({
            "model": "gpt-test",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let mut stream = response.bytes_stream();
    let mut total = 0usize;
    let mut received_events = 0usize;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.expect("chunk");
        total += chunk.len();
        received_events += String::from_utf8_lossy(&chunk).matches("data: ").count();
    }
    assert!(
        total > 100_000,
        "stream should carry all chunks, got {total} bytes"
    );
    assert!(
        received_events >= CHUNKS,
        "received {received_events} events"
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    let snapshot = state.ledger.snapshot("local");
    assert_eq!(snapshot.used_tokens, 3000);
    assert_eq!(snapshot.in_flight, 0);
}

// Keep `get` and `State` imported for future route assertions.
#[allow(dead_code)]
fn _router_type_check() -> Router<Arc<AtomicUsize>> {
    Router::new()
        .route("/x", get(|| async { "ok" }))
        .with_state(Arc::new(AtomicUsize::new(0)))
}

#[allow(dead_code)]
async fn _state_extractor(State(value): State<Arc<AtomicUsize>>) -> String {
    value.load(Ordering::SeqCst).to_string()
}

#[tokio::test]
async fn gateway_masks_secrets_before_upstream_restores_response_and_persists_usage() {
    use magpie_gateway::server::masking_config_from_settings;
    let captured: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let captured_for_handler = captured.clone();
    let upstream_router = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(body): Json<serde_json::Value>| {
            let captured = captured_for_handler.clone();
            async move {
                if let Ok(mut guard) = captured.lock() {
                    guard.push(body.to_string());
                }
                let content = body
                    .get("messages")
                    .and_then(|m| m.as_array())
                    .and_then(|items| items.last())
                    .and_then(|item| item.get("content"))
                    .and_then(|c| c.as_str())
                    .unwrap_or("");
                Json(serde_json::json!({
                    "id": "chatcmpl-mask",
                    "object": "chat.completion",
                    "created": 1_700_000_000,
                    "model": "gpt-4o",
                    "choices": [{
                        "index": 0,
                        "message": { "role": "assistant", "content": content },
                        "finish_reason": "stop"
                    }],
                    "usage": {
                        "prompt_tokens": 30,
                        "completion_tokens": 20,
                        "total_tokens": 50
                    }
                }))
            }
        }),
    );
    let (upstream_url, upstream_task) = spawn(upstream_router).await;

    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("providers.json"),
        serde_json::json!({
            "providers": [{
                "id": "mask-prov",
                "name": "MaskProvider",
                "chat": format!("{upstream_url}/v1"),
                "key": "provider-secret-key",
                "models": ["gpt-4o"]
            }]
        })
        .to_string(),
    )
    .expect("write providers");
    std::fs::write(
        dir.path().join("settings.json"),
        serde_json::json!({
            "port": 13425,
            "redact": true,
            "redactPersonal": true,
            "redactWords": ["Nightjar"],
            "callerKeyAuth": false
        })
        .to_string(),
    )
    .expect("write settings");
    std::fs::write(dir.path().join("caller-keys.json"), "[]\n").expect("write keys");

    let state = Arc::new(GatewayState::from_config_dir(dir.path()).expect("gateway state"));
    let disk_settings =
        magpie_core::load_settings(&dir.path().join("settings.json")).expect("load settings");
    let engine_cfg = masking_config_from_settings(&disk_settings);
    assert!(engine_cfg.secrets);
    assert!(state.masker().config().secrets);
    assert!(state.masker().config().personal);

    let (gateway_url, gateway_task) = spawn_gateway(state.clone()).await;
    let secret = concat!("sk-", "abcdefghijklmnopqrstuvwxyz012345");
    let secret_marker = secret; // synthetic test token
    let body = serde_json::json!({
        "model": "gpt-4o",
        "messages": [{
            "role": "user",
            "content": format!("key is {secret} and email is alice@example.com and project is Nightjar")
        }]
    });
    let client = reqwest::Client::new();
    let response = client
        .post(format!("{gateway_url}/v1/chat/completions"))
        .json(&body)
        .send()
        .await
        .expect("send");
    assert_eq!(response.status(), 200);
    let reply: serde_json::Value = response.json().await.expect("json");
    let reply_text = reply
        .get("choices")
        .and_then(|c| c.as_array())
        .and_then(|items| items.first())
        .and_then(|item| item.get("message"))
        .and_then(|msg| msg.get("content"))
        .and_then(|c| c.as_str())
        .unwrap_or("")
        .to_string();

    // Upstream must never see the raw secret, email or user word.
    let seen = captured.lock().expect("captured").join("\n");
    assert!(!seen.is_empty(), "upstream must have received a request");
    assert!(
        !seen.contains(secret_marker),
        "upstream saw raw API key: {seen}"
    );
    assert!(
        !seen.contains("alice@example.com"),
        "upstream saw raw email: {seen}"
    );
    assert!(!seen.contains("Nightjar"), "upstream saw raw word: {seen}");
    assert!(seen.contains("{{API_KEY_") && seen.contains("{{EMAIL_") && seen.contains("{{WORD_"));

    // Client receives the restored original values.
    assert!(
        reply_text.contains(secret),
        "response was not restored: {reply_text}"
    );
    assert!(
        reply_text.contains("alice@example.com"),
        "email not restored: {reply_text}"
    );
    assert!(
        reply_text.contains("Nightjar"),
        "word not restored: {reply_text}"
    );

    // Masking stats and routing traces are populated.
    assert!(state.mask_stats().total >= 3);
    assert!(
        state
            .recent_traces()
            .iter()
            .any(|trace| trace.status == Some(200))
    );
    let _ = state.trace_buffer_len();

    // Durable SQLite usage_records got a settled row.
    let db = magpie_storage::Database::open(&dir.path().join("usage.db")).expect("open usage db");
    assert_eq!(db.usage_count().expect("count"), 1);
    let total_tokens: i64 = db
        .conn()
        .query_row(
            "SELECT total_tokens FROM usage_records LIMIT 1",
            [],
            |row| row.get(0),
        )
        .expect("tokens");
    assert_eq!(total_tokens, 50);

    gateway_task.abort();
    upstream_task.abort();
}

#[tokio::test]
async fn routing_trace_buffer_is_bounded_over_many_requests() {
    let upstream_router = Router::new().route(
        "/v1/chat/completions",
        post(|| async {
            Json(serde_json::json!({
                "id": "chatcmpl-x",
                "object": "chat.completion",
                "created": 1,
                "model": "m",
                "choices": [{ "index": 0, "message": { "role": "assistant", "content": "ok" }, "finish_reason": "stop" }],
                "usage": { "prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2 }
            }))
        }),
    );
    let (upstream_url, upstream_task) = spawn(upstream_router).await;
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        dir.path().join("providers.json"),
        serde_json::json!({
            "providers": [{ "id": "p", "chat": format!("{upstream_url}/v1"), "models": ["m"] }]
        })
        .to_string(),
    )
    .expect("write providers");
    std::fs::write(dir.path().join("settings.json"), "{\"port\":13425}\n").expect("settings");
    std::fs::write(dir.path().join("caller-keys.json"), "[]\n").expect("keys");
    let state = Arc::new(GatewayState::from_config_dir(dir.path()).expect("state"));
    let (gateway_url, gateway_task) = spawn_gateway(state.clone()).await;
    let client = reqwest::Client::new();
    for _ in 0..40 {
        let response = client
            .post(format!("{gateway_url}/v1/chat/completions"))
            .json(
                &serde_json::json!({"model": "m", "messages": [{"role": "user", "content": "hi"}]}),
            )
            .send()
            .await
            .expect("send");
        assert_eq!(response.status(), 200);
    }
    // Requests in the latest window only append to the bounded ring buffer.
    let traces = state.recent_traces();
    assert!(traces.len() <= 200);
    assert!(traces.iter().any(|t| t.total_tokens == 2));
    let db = magpie_storage::Database::open(&dir.path().join("usage.db")).expect("db");
    assert_eq!(db.usage_count().expect("count"), 40);
    gateway_task.abort();
    upstream_task.abort();
}
