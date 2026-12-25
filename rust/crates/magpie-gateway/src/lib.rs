//! Local gateway layer for MagpieRS (Phase 1).
//!
//! Phase 0 only pins the wire protocols that the gateway translates between;
//! the axum server, SSE zero-buffer forwarding, account pool, quota, failover,
//! circuit breaker, pricing and caller keys land in Phase 1.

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
