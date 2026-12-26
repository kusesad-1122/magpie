//! Local gateway layer for MagpieRS (Phase 1).
//!
//! Phase 1 implements the gateway data plane: multi-protocol endpoints
//! (OpenAI Chat/Responses/Embeddings, Anthropic Messages, Gemini
//! generateContent), zero-buffer SSE forwarding with streaming usage
//! extraction, protocol translation, priority/weighted account pools,
//! retry/failover, an exponential-backoff circuit breaker, caller-key and LAN
//! authentication with a moka hot cache, RAII quota settlement guards and
//! transparent plugin hook/router traits.

pub mod auth;
pub mod hooks;
pub mod ledger;
pub mod lifecycle;
pub mod plugin_hooks;
pub mod pool;
pub mod server;
pub mod sse;
pub mod stream_convert;
pub mod translate;
pub mod upstream;
pub mod usage;

use serde::{Deserialize, Serialize};

/// Upstream wire protocols accepted and emitted by the gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WireProtocol {
    /// OpenAI Chat Completions (`/v1/chat/completions`).
    OpenAiChat,
    /// OpenAI Responses API (`/v1/responses`).
    OpenAiResponses,
    /// Anthropic Messages API (`/v1/messages`).
    AnthropicMessages,
    /// Google Gemini `generateContent` / `streamGenerateContent`.
    GeminiGenerateContent,
}

impl WireProtocol {
    /// Every protocol the gateway must convert between.
    pub const ALL: [WireProtocol; 4] = [
        WireProtocol::OpenAiChat,
        WireProtocol::OpenAiResponses,
        WireProtocol::AnthropicMessages,
        WireProtocol::GeminiGenerateContent,
    ];
}

pub use auth::{AuthContext, AuthPolicy, Authorizer, extract_secret};
pub use hooks::{
    GatewayHook, HookContext, HookDecision, HookEvent, NoopHook, NoopPluginRouter, PluginRouter,
    ProviderRequest,
};
pub use ledger::{Ledger, LedgerSnapshot, QuotaGuard};
pub use lifecycle::GatewayRuntime;
pub use plugin_hooks::{
    JsMiddlewareHook, PluginGatewayHook, PluginGatewayRouter, interpret_begin_reply,
};
pub use pool::{Account, AccountPool, BreakerConfig, CircuitBreaker, accounts_from_providers};
pub use server::{
    ClientEndpoint, GatewayState, RoutingTrace, RoutingTraceBuffer, build_router, convert_request,
    parse_retry_codes, serve_with_shutdown,
};
pub use sse::{SseEvent, SseParser, encode_data, encode_event};
pub use upstream::{UpstreamClient, auth_headers, build_provider_request, upstream_url};
pub use usage::{TokenUsage, inject_stream_options};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocols_round_trip_through_serde() {
        for protocol in WireProtocol::ALL {
            let json = serde_json::to_string(&protocol).expect("serialize");
            let parsed: WireProtocol = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(parsed, protocol);
        }
    }
}
