//! Extension traits for Phase 2 plugins (`onRequest` / `onEvent` /
//! `onResponse` and custom provider request forwarding).
//!
//! Phase 1 ships transparent [`NoopHook`] and [`NoopPluginRouter`]
//! implementations; `magpie-plugin-bun` and `magpie-plugin-js` plug in here
//! without touching the gateway data plane.

use futures::future::{BoxFuture, ready};
use serde_json::Value;

use magpie_core::GatewayError;

use crate::WireProtocol;

/// Context passed to `onRequest` / `onResponse` hooks.
#[derive(Debug, Clone)]
pub struct HookContext {
    /// Unique request id for correlation.
    pub request_id: String,
    /// Requested model id.
    pub model: String,
    /// Client-facing wire protocol.
    pub protocol: WireProtocol,
    /// Caller key id, when the request was authenticated with a named key.
    pub caller_key_id: Option<String>,
    /// Request body (mutable in `onRequest`).
    pub body: Value,
    /// Request headers as name/value pairs.
    pub headers: Vec<(String, String)>,
}

/// Decision returned by `onRequest`.
#[derive(Debug, Clone)]
pub enum HookDecision {
    /// Continue unchanged.
    Continue,
    /// Continue with a replaced body.
    ReplaceBody(Value),
    /// Reject the request with an HTTP status.
    Reject {
        /// HTTP status to return.
        status: u16,
        /// Client-facing error message.
        message: String,
    },
}

/// Lifecycle events delivered to `onEvent`.
#[derive(Debug, Clone)]
pub enum HookEvent {
    /// A request started.
    RequestStarted {
        /// Request id.
        request_id: String,
    },
    /// A request finished with a final status and token usage.
    ResponseFinished {
        /// Request id.
        request_id: String,
        /// HTTP status returned.
        status: u16,
        /// Total tokens settled.
        total_tokens: u64,
    },
    /// The gateway failed over from one account to another.
    Failover {
        /// Request id.
        request_id: String,
        /// Account that failed.
        from: String,
        /// Next account selected, if any.
        to: Option<String>,
        /// Upstream status that triggered failover.
        status: Option<u16>,
    },
    /// A circuit breaker opened.
    CircuitOpened {
        /// Account id whose breaker opened.
        account_id: String,
    },
}

/// Hook trait mirroring the plugin middleware points.
pub trait GatewayHook: Send + Sync {
    /// Called before the request is sent upstream; may modify or reject it.
    fn on_request<'a>(
        &'a self,
        ctx: &'a mut HookContext,
    ) -> BoxFuture<'a, Result<HookDecision, GatewayError>>;

    /// Called after the response status is known.
    fn on_response<'a>(
        &'a self,
        ctx: &'a HookContext,
        status: u16,
    ) -> BoxFuture<'a, Result<(), GatewayError>>;

    /// Called for lifecycle events.
    fn on_event<'a>(&'a self, event: &'a HookEvent) -> BoxFuture<'a, Result<(), GatewayError>>;
}

/// Transparent default hook.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopHook;

impl GatewayHook for NoopHook {
    fn on_request<'a>(
        &'a self,
        _ctx: &'a mut HookContext,
    ) -> BoxFuture<'a, Result<HookDecision, GatewayError>> {
        Box::pin(ready(Ok(HookDecision::Continue)))
    }

    fn on_response<'a>(
        &'a self,
        _ctx: &'a HookContext,
        _status: u16,
    ) -> BoxFuture<'a, Result<(), GatewayError>> {
        Box::pin(ready(Ok(())))
    }

    fn on_event<'a>(&'a self, _event: &'a HookEvent) -> BoxFuture<'a, Result<(), GatewayError>> {
        Box::pin(ready(Ok(())))
    }
}

/// Upstream request after protocol conversion, before transport.
#[derive(Debug, Clone)]
pub struct ProviderRequest {
    /// Provider id.
    pub provider_id: String,
    /// Protocol the upstream expects.
    pub protocol: WireProtocol,
    /// Fully-qualified upstream URL.
    pub url: String,
    /// Request headers (name/value pairs).
    pub headers: Vec<(String, String)>,
    /// JSON request body.
    pub body: Value,
}

/// Hook allowing plugins to take over provider request forwarding.
pub trait PluginRouter: Send + Sync {
    /// Return `Some(request)` to forward a (possibly rewritten) request, or
    /// `None` to let the default transport send it.
    fn route_provider_request<'a>(
        &'a self,
        request: &'a ProviderRequest,
    ) -> BoxFuture<'a, Result<Option<ProviderRequest>, GatewayError>>;
}

/// Transparent default router.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopPluginRouter;

impl PluginRouter for NoopPluginRouter {
    fn route_provider_request<'a>(
        &'a self,
        _request: &'a ProviderRequest,
    ) -> BoxFuture<'a, Result<Option<ProviderRequest>, GatewayError>> {
        Box::pin(ready(Ok(None)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::executor::block_on;

    #[test]
    fn noop_hook_and_router_are_transparent() {
        let hook = NoopHook;
        let mut ctx = HookContext {
            request_id: "req-1".to_string(),
            model: "m".to_string(),
            protocol: WireProtocol::OpenAiChat,
            caller_key_id: None,
            body: serde_json::json!({"model": "m"}),
            headers: Vec::new(),
        };
        let decision = block_on(hook.on_request(&mut ctx)).expect("hook");
        assert!(matches!(decision, HookDecision::Continue));
        block_on(hook.on_response(&ctx, 200)).expect("response hook");
        block_on(hook.on_event(&HookEvent::RequestStarted {
            request_id: "req-1".to_string(),
        }))
        .expect("event hook");

        let router = NoopPluginRouter;
        let request = ProviderRequest {
            provider_id: "p".to_string(),
            protocol: WireProtocol::OpenAiChat,
            url: "http://127.0.0.1/v1/chat/completions".to_string(),
            headers: Vec::new(),
            body: serde_json::json!({}),
        };
        assert!(
            block_on(router.route_provider_request(&request))
                .expect("router")
                .is_none()
        );
    }
}
