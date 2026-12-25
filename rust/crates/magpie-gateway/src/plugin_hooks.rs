//! Plugin-backed gateway hook and provider router implementations.
//!
//! Phase 2 replaces the Phase 1 Noop implementations with real plugin calls:
//! - PluginGatewayHook talks to the Bun host over gatewayRequest RPC.
//! - PluginGatewayRouter lets plugins rewrite provider requests.
//! - JsMiddlewareHook runs single-file moejs middleware in rquickjs and
//!   transparently falls back to the Bun host (persisting the verdict).

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use futures::future::BoxFuture;
use magpie_plugin_bun::PluginHostManager;
use magpie_plugin_js::{FallbackCache, JsEngine, JsError, JsMiddleware, select_engine};
use serde_json::{Value, json};

use magpie_core::GatewayError;

use crate::hooks::{
    GatewayHook, HookContext, HookDecision, HookEvent, PluginRouter, ProviderRequest,
};

fn hook_context_json(ctx: &HookContext) -> Value {
    json!({
        "request_id": ctx.request_id,
        "model": ctx.model,
        "protocol": format!("{:?}", ctx.protocol),
        "caller_key_id": ctx.caller_key_id,
        "headers": ctx.headers,
    })
}

fn hook_event_json(event: &HookEvent) -> Value {
    match event {
        HookEvent::RequestStarted { request_id } => {
            json!({"type": "requestStarted", "requestId": request_id})
        }
        HookEvent::ResponseFinished {
            request_id,
            status,
            total_tokens,
        } => json!({
            "type": "responseFinished",
            "requestId": request_id,
            "status": status,
            "totalTokens": total_tokens,
        }),
        HookEvent::Failover {
            request_id,
            from,
            to,
            status,
        } => json!({
            "type": "failover",
            "requestId": request_id,
            "from": from,
            "to": to,
            "status": status,
        }),
        HookEvent::CircuitOpened { account_id } => {
            json!({"type": "circuitOpened", "accountId": account_id})
        }
    }
}

/// Interpret the reply of a gatewayRequest begin RPC.
pub fn interpret_begin_reply(reply: &Value, body: &mut Value) -> HookDecision {
    if let Some(reject) = reply.get("reject") {
        let status = reject
            .get("status")
            .and_then(Value::as_u64)
            .and_then(|value| u16::try_from(value).ok())
            .unwrap_or(403);
        let message = reject
            .get("message")
            .or_else(|| reject.get("body"))
            .and_then(Value::as_str)
            .unwrap_or("request rejected by plugin")
            .to_string();
        return HookDecision::Reject { status, message };
    }
    let unchanged = reply
        .get("unchanged")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if unchanged {
        return HookDecision::Continue;
    }
    if let Some(new_body) = reply.get("body").filter(|value| !value.is_null()) {
        *body = new_body.clone();
        return HookDecision::ReplaceBody(new_body.clone());
    }
    HookDecision::Continue
}

#[derive(Debug, Clone)]
struct RunHandle {
    id: Value,
    token: Value,
}

/// GatewayHook backed by the Bun plugin host gatewayRequest RPC.
pub struct PluginGatewayHook {
    manager: Arc<PluginHostManager>,
    runs: Mutex<HashMap<String, RunHandle>>,
}

impl PluginGatewayHook {
    /// Build a hook over a shared plugin host manager.
    pub fn new(manager: Arc<PluginHostManager>) -> Self {
        Self {
            manager,
            runs: Mutex::new(HashMap::new()),
        }
    }

    /// Underlying host manager.
    pub fn manager(&self) -> &Arc<PluginHostManager> {
        &self.manager
    }
}

impl GatewayHook for PluginGatewayHook {
    fn on_request<'a>(
        &'a self,
        ctx: &'a mut HookContext,
    ) -> BoxFuture<'a, Result<HookDecision, GatewayError>> {
        Box::pin(async move {
            let params = json!({
                "operation": "begin",
                "context": hook_context_json(ctx),
                "body": ctx.body,
                "options": {}
            });
            let reply = match self.manager.gateway_request(params).await {
                Ok(reply) => reply,
                // Fail open when the plugin host is unavailable.
                Err(_) => return Ok(HookDecision::Continue),
            };
            if let (Some(id), Some(token)) = (reply.get("id").cloned(), reply.get("token").cloned())
            {
                self.runs
                    .lock()
                    .unwrap_or_else(|error| error.into_inner())
                    .insert(ctx.request_id.clone(), RunHandle { id, token });
            }
            Ok(interpret_begin_reply(&reply, &mut ctx.body))
        })
    }

    fn on_response<'a>(
        &'a self,
        ctx: &'a HookContext,
        status: u16,
    ) -> BoxFuture<'a, Result<(), GatewayError>> {
        Box::pin(async move {
            let run = self
                .runs
                .lock()
                .unwrap_or_else(|error| error.into_inner())
                .remove(&ctx.request_id);
            if let Some(run) = run {
                let params = json!({
                    "operation": "finish",
                    "id": run.id,
                    "token": run.token,
                    "success": status < 400,
                    "reply": { "status": status }
                });
                let _ = self.manager.gateway_request(params).await;
            }
            Ok(())
        })
    }

    fn on_event<'a>(&'a self, event: &'a HookEvent) -> BoxFuture<'a, Result<(), GatewayError>> {
        Box::pin(async move {
            let params = json!({
                "operation": "event",
                "event": hook_event_json(event)
            });
            let _ = self.manager.gateway_request(params).await;
            Ok(())
        })
    }
}

/// PluginRouter delegating provider request rewrites through gatewayRequest.
pub struct PluginGatewayRouter {
    manager: Arc<PluginHostManager>,
}

impl PluginGatewayRouter {
    /// Build a router over a shared plugin host manager.
    pub fn new(manager: Arc<PluginHostManager>) -> Self {
        Self { manager }
    }
}

impl PluginRouter for PluginGatewayRouter {
    fn route_provider_request<'a>(
        &'a self,
        request: &'a ProviderRequest,
    ) -> BoxFuture<'a, Result<Option<ProviderRequest>, GatewayError>> {
        Box::pin(async move {
            let params = json!({
                "operation": "begin",
                "context": {
                    "kind": "providerRequest",
                    "provider_id": request.provider_id,
                    "protocol": format!("{:?}", request.protocol),
                    "url": request.url,
                    "headers": request.headers
                },
                "body": request.body,
                "options": {}
            });
            let Ok(reply) = self.manager.gateway_request(params).await else {
                return Ok(None);
            };
            if reply
                .get("unchanged")
                .and_then(Value::as_bool)
                .unwrap_or(true)
            {
                return Ok(None);
            }
            let Some(body) = reply.get("body").cloned().filter(|value| !value.is_null()) else {
                return Ok(None);
            };
            let mut rewritten = request.clone();
            rewritten.body = body;
            Ok(Some(rewritten))
        })
    }
}

enum JsRequest {
    Request {
        context: Value,
        body: Value,
        reply: tokio::sync::oneshot::Sender<Result<Option<Value>, JsWorkerError>>,
    },
    Response {
        context: Value,
        reply: Value,
        reply_tx: tokio::sync::oneshot::Sender<Result<Option<Value>, JsWorkerError>>,
    },
    Event {
        event: Value,
        context: Value,
        reply_tx: tokio::sync::oneshot::Sender<Result<Option<Value>, JsWorkerError>>,
    },
}

#[derive(Debug, Clone)]
enum JsWorkerError {
    Unsupported(String),
    Other(String),
}

impl JsWorkerError {
    fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported(_))
    }
}

impl std::fmt::Display for JsWorkerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(message) | Self::Other(message) => formatter.write_str(message),
        }
    }
}

fn classify_js_error(error: JsError) -> JsWorkerError {
    if error.is_unsupported() {
        JsWorkerError::Unsupported(error.to_string())
    } else {
        JsWorkerError::Other(error.to_string())
    }
}

fn spawn_js_worker(source: String) -> std::sync::mpsc::Sender<JsRequest> {
    let (sender, receiver) = std::sync::mpsc::channel::<JsRequest>();
    std::thread::Builder::new()
        .name("magpie-js-middleware".to_string())
        .spawn(move || {
            let mut loaded: Result<JsMiddleware, JsWorkerError> =
                JsMiddleware::load(&source).map_err(classify_js_error);
            while let Ok(request) = receiver.recv() {
                match request {
                    JsRequest::Request {
                        context,
                        body,
                        reply,
                    } => {
                        let result = match &mut loaded {
                            Ok(middleware) => middleware
                                .call_on_request(&context, &body)
                                .map_err(classify_js_error),
                            Err(error) => Err(error.clone()),
                        };
                        let _ = reply.send(result);
                    }
                    JsRequest::Response {
                        context,
                        reply: input,
                        reply_tx,
                    } => {
                        let result = match &mut loaded {
                            Ok(middleware) => middleware
                                .call_on_response(&context, &input)
                                .map_err(classify_js_error),
                            Err(error) => Err(error.clone()),
                        };
                        let _ = reply_tx.send(result);
                    }
                    JsRequest::Event {
                        event,
                        context,
                        reply_tx,
                    } => {
                        let result = match &mut loaded {
                            Ok(middleware) => middleware
                                .call_on_event(&event, &context)
                                .map_err(classify_js_error),
                            Err(error) => Err(error.clone()),
                        };
                        let _ = reply_tx.send(result);
                    }
                }
            }
        })
        .expect("spawn js middleware worker");
    sender
}

/// Single-file moejs hook: rquickjs first, persistent Bun fallback on Intl/async.
///
/// rquickjs values are not Send, so the QuickJS runtime lives on a dedicated
/// worker thread and each hook call is an async oneshot round-trip.
pub struct JsMiddlewareHook {
    plugin_id: String,
    source: String,
    cache: FallbackCache,
    worker: Mutex<Option<std::sync::mpsc::Sender<JsRequest>>>,
    bun_fallback: Arc<PluginGatewayHook>,
}

impl JsMiddlewareHook {
    /// Build a JS middleware hook for one plugin source file.
    pub fn new(
        plugin_id: impl Into<String>,
        source: impl Into<String>,
        config_dir: &Path,
        manager: Arc<PluginHostManager>,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            source: source.into(),
            cache: FallbackCache::new(config_dir),
            worker: Mutex::new(None),
            bun_fallback: Arc::new(PluginGatewayHook::new(manager)),
        }
    }

    /// Current engine verdict (QuickJs or persisted BunFallback).
    pub fn engine(&self) -> JsEngine {
        select_engine(&self.cache, &self.plugin_id)
    }

    fn worker_sender(&self) -> std::sync::mpsc::Sender<JsRequest> {
        let mut guard = self
            .worker
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if let Some(sender) = guard.as_ref() {
            return sender.clone();
        }
        let sender = spawn_js_worker(self.source.clone());
        *guard = Some(sender.clone());
        sender
    }

    fn stop_worker(&self) {
        self.worker
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }

    async fn call_worker(
        &self,
        build: impl FnOnce(
            tokio::sync::oneshot::Sender<Result<Option<Value>, JsWorkerError>>,
        ) -> JsRequest,
    ) -> Result<Option<Value>, JsWorkerError> {
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let worker = self.worker_sender();
        if worker.send(build(sender)).is_err() {
            return Err(JsWorkerError::Other("js worker stopped".to_string()));
        }
        receiver
            .await
            .map_err(|_| JsWorkerError::Other("js worker dropped reply".to_string()))?
    }

    fn mark_fallback(&self, reason: &str) {
        let _ = self.cache.mark_fallback(&self.plugin_id, reason);
    }
}

fn interpret_js_request(value: Value, body: &mut Value) -> HookDecision {
    if let Some(reject) = value.get("reject") {
        let status = reject
            .get("status")
            .and_then(Value::as_u64)
            .and_then(|status| u16::try_from(status).ok())
            .unwrap_or(403);
        let message = reject
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("request rejected by js plugin")
            .to_string();
        return HookDecision::Reject { status, message };
    }
    if let Some(new_body) = value.get("body").filter(|inner| !inner.is_null()) {
        *body = new_body.clone();
        return HookDecision::ReplaceBody(new_body.clone());
    }
    if value.is_null() {
        HookDecision::Continue
    } else {
        *body = value.clone();
        HookDecision::ReplaceBody(value)
    }
}

impl GatewayHook for JsMiddlewareHook {
    fn on_request<'a>(
        &'a self,
        ctx: &'a mut HookContext,
    ) -> BoxFuture<'a, Result<HookDecision, GatewayError>> {
        Box::pin(async move {
            if self.engine() == JsEngine::BunFallback {
                return self.bun_fallback.on_request(ctx).await;
            }
            let context = hook_context_json(ctx);
            let body = ctx.body.clone();
            let outcome = self
                .call_worker(|reply| JsRequest::Request {
                    context,
                    body,
                    reply,
                })
                .await;
            match outcome {
                Ok(Some(value)) => Ok(interpret_js_request(value, &mut ctx.body)),
                Ok(None) => Ok(HookDecision::Continue),
                Err(error) if error.is_unsupported() => {
                    self.mark_fallback(&error.to_string());
                    self.stop_worker();
                    self.bun_fallback.on_request(ctx).await
                }
                Err(_) => Ok(HookDecision::Continue),
            }
        })
    }

    fn on_response<'a>(
        &'a self,
        ctx: &'a HookContext,
        status: u16,
    ) -> BoxFuture<'a, Result<(), GatewayError>> {
        Box::pin(async move {
            if self.engine() == JsEngine::BunFallback {
                return self.bun_fallback.on_response(ctx, status).await;
            }
            let context = hook_context_json(ctx);
            let outcome = self
                .call_worker(|reply_tx| JsRequest::Response {
                    context,
                    reply: json!({ "status": status }),
                    reply_tx,
                })
                .await;
            match outcome {
                Ok(_) => Ok(()),
                Err(error) if error.is_unsupported() => {
                    self.mark_fallback(&error.to_string());
                    self.stop_worker();
                    self.bun_fallback.on_response(ctx, status).await
                }
                Err(_) => Ok(()),
            }
        })
    }

    fn on_event<'a>(&'a self, event: &'a HookEvent) -> BoxFuture<'a, Result<(), GatewayError>> {
        Box::pin(async move {
            if self.engine() == JsEngine::BunFallback {
                return self.bun_fallback.on_event(event).await;
            }
            let event_json = hook_event_json(event);
            let outcome = self
                .call_worker(|reply_tx| JsRequest::Event {
                    event: event_json,
                    context: json!({}),
                    reply_tx,
                })
                .await;
            match outcome {
                Ok(_) => Ok(()),
                Err(error) if error.is_unsupported() => {
                    self.mark_fallback(&error.to_string());
                    self.stop_worker();
                    self.bun_fallback.on_event(event).await
                }
                Err(_) => Ok(()),
            }
        })
    }
}

/// Install both plugin hooks and router on gateway state when a config dir is present.
pub fn plugin_state_installer(
    manager: Arc<PluginHostManager>,
) -> (Arc<dyn GatewayHook>, Arc<dyn PluginRouter>) {
    (
        Arc::new(PluginGatewayHook::new(manager.clone())),
        Arc::new(PluginGatewayRouter::new(manager)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WireProtocol;
    use futures::executor::block_on;
    use magpie_plugin_bun::{HostConfig, HostLaunch};

    fn unavailable_manager(dir: &Path) -> Arc<PluginHostManager> {
        Arc::new(PluginHostManager::with_launch(
            HostConfig::new(dir),
            HostLaunch::custom("/nonexistent/magpie-mock-host", Vec::new()),
        ))
    }

    #[test]
    fn interpret_begin_reply_handles_unchanged_reject_and_replace() {
        let mut body = json!({"model": "m"});
        assert!(matches!(
            interpret_begin_reply(&json!({"unchanged": true}), &mut body),
            HookDecision::Continue
        ));
        let decision = interpret_begin_reply(
            &json!({"reject": {"status": 451, "message": "blocked"}}),
            &mut body,
        );
        match decision {
            HookDecision::Reject { status, message } => {
                assert_eq!(status, 451);
                assert_eq!(message, "blocked");
            }
            other => panic!("unexpected {other:?}"),
        }
        let decision = interpret_begin_reply(
            &json!({"unchanged": false, "body": {"model": "m2"}}),
            &mut body,
        );
        assert!(matches!(decision, HookDecision::ReplaceBody(_)));
        assert_eq!(body["model"], "m2");
    }

    #[test]
    fn bun_hook_fails_open_when_host_is_unavailable() {
        let dir = tempfile::tempdir().expect("tempdir");
        let hook = PluginGatewayHook::new(unavailable_manager(dir.path()));
        let mut ctx = HookContext {
            request_id: "req-1".to_string(),
            model: "m".to_string(),
            protocol: WireProtocol::OpenAiChat,
            caller_key_id: None,
            body: json!({"model": "m"}),
            headers: Vec::new(),
        };
        let decision = block_on(hook.on_request(&mut ctx)).expect("hook");
        assert!(matches!(decision, HookDecision::Continue));
        block_on(hook.on_response(&ctx, 200)).expect("response");
        block_on(hook.on_event(&HookEvent::CircuitOpened {
            account_id: "a".to_string(),
        }))
        .expect("event");
    }

    #[test]
    fn js_hook_rewrites_body_and_falls_back_on_intl() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manager = unavailable_manager(dir.path());
        let hook = JsMiddlewareHook::new(
            "demo-js",
            "function onRequest(ctx, body) { return { body: { rewritten: true, model: body.model } }; }",
            dir.path(),
            manager.clone(),
        );
        assert_eq!(hook.engine(), JsEngine::QuickJs);
        let mut ctx = HookContext {
            request_id: "req-1".to_string(),
            model: "gpt-test".to_string(),
            protocol: WireProtocol::OpenAiChat,
            caller_key_id: None,
            body: json!({"model": "gpt-test"}),
            headers: Vec::new(),
        };
        let decision = block_on(hook.on_request(&mut ctx)).expect("hook");
        assert!(matches!(decision, HookDecision::ReplaceBody(_)));
        assert_eq!(ctx.body["rewritten"], true);

        let fallback_hook = JsMiddlewareHook::new(
            "intl-js",
            "function onRequest(ctx, body) { return { t: new Intl.DateTimeFormat('en').format(new Date()) }; }",
            dir.path(),
            manager,
        );
        let mut ctx2 = HookContext {
            request_id: "req-2".to_string(),
            model: "gpt-test".to_string(),
            protocol: WireProtocol::OpenAiChat,
            caller_key_id: None,
            body: json!({"model": "gpt-test"}),
            headers: Vec::new(),
        };
        let decision = block_on(fallback_hook.on_request(&mut ctx2)).expect("fallback hook");
        assert!(matches!(decision, HookDecision::Continue));
        assert_eq!(fallback_hook.engine(), JsEngine::BunFallback);
        // Persisted verdict survives a fresh hook instance.
        let reloaded = JsMiddlewareHook::new(
            "intl-js",
            "function onRequest() { return null; }",
            dir.path(),
            unavailable_manager(dir.path()),
        );
        assert_eq!(reloaded.engine(), JsEngine::BunFallback);
    }
}
