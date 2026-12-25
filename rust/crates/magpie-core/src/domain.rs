//! Gateway domain enums and error types shared by the CLI and gateway.
//!
//! Routing strategy names, quota windows and pricing shapes follow the
//! upstream `internal/routes`, `internal/budget` and `internal/catalog`
//! vocabularies; errors use `thiserror` so callers can match variants.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Account selection strategy inside one priority layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RouteStrategy {
    /// Try accounts strictly in priority order.
    Priority,
    /// Weighted round-robin inside a priority layer.
    Weighted,
    /// Plain round-robin inside a priority layer.
    RoundRobin,
    /// Move to the next layer/account on retryable failures.
    Failover,
}

/// Quota accounting window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuotaWindow {
    /// Rolling five-hour window.
    FiveHour,
    /// Calendar day in the configured time zone.
    Daily,
    /// Rolling seven-day window.
    Weekly,
    /// Calendar month.
    Monthly,
    /// Billing-cycle calendar window.
    Calendar,
    /// Never resets.
    Lifetime,
}

/// Per-model price in USD per million tokens.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelPricing {
    /// Input tokens price per million.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_per_million: Option<f64>,
    /// Output tokens price per million.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_per_million: Option<f64>,
    /// Cached input read price per million.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_read_per_million: Option<f64>,
    /// Cached input write price per million.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_write_per_million: Option<f64>,
    /// Unknown pricing fields kept for lossless round-trip.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl ModelPricing {
    /// Estimated cost in USD for the given token counts.
    pub fn cost_usd(&self, input_tokens: u64, output_tokens: u64) -> f64 {
        let input = self.input_per_million.unwrap_or(0.0);
        let output = self.output_per_million.unwrap_or(0.0);
        (input_tokens as f64 * input + output_tokens as f64 * output) / 1_000_000.0
    }
}

/// Gateway error enum covering request validation, auth, quota, transport and
/// upstream failures.
#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    /// Malformed request or unsupported parameter.
    #[error("bad request: {0}")]
    BadRequest(String),
    /// Missing or invalid credentials.
    #[error("unauthorized: {0}")]
    Unauthorized(String),
    /// Request not allowed from this caller/network.
    #[error("forbidden: {0}")]
    Forbidden(String),
    /// No configured account can serve the requested model.
    #[error("no available account for model {0}")]
    NoAccount(String),
    /// Upstream returned a non-success status.
    #[error("upstream error ({status}): {message}")]
    Upstream {
        /// HTTP status returned by the upstream.
        status: u16,
        /// Short error message (never contains credentials).
        message: String,
    },
    /// Network or timeout failure while talking to an upstream.
    #[error("upstream transport error: {0}")]
    Transport(String),
    /// Caller key quota or concurrency limit exceeded.
    #[error("quota exceeded: {0}")]
    QuotaExceeded(String),
    /// Circuit breaker is open for every candidate account.
    #[error("circuit open: {0}")]
    CircuitOpen(String),
    /// Protocol or conversion not supported for this provider.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// Upstream response could not be parsed.
    #[error("invalid response: {0}")]
    InvalidResponse(String),
    /// Configuration loading or validation failed.
    #[error("configuration error: {0}")]
    Config(String),
}

impl GatewayError {
    /// HTTP status code to return to the client.
    pub fn status_code(&self) -> u16 {
        match self {
            GatewayError::BadRequest(_) => 400,
            GatewayError::Unauthorized(_) => 401,
            GatewayError::Forbidden(_) => 403,
            GatewayError::NoAccount(_) => 404,
            GatewayError::Upstream { status, .. } => *status,
            GatewayError::Transport(_) => 502,
            GatewayError::QuotaExceeded(_) => 429,
            GatewayError::CircuitOpen(_) => 503,
            GatewayError::Unsupported(_) => 400,
            GatewayError::InvalidResponse(_) => 502,
            GatewayError::Config(_) => 500,
        }
    }

    /// Error type string used in OpenAI-style error bodies.
    pub fn error_type(&self) -> &'static str {
        match self {
            GatewayError::BadRequest(_) | GatewayError::Unsupported(_) => "invalid_request_error",
            GatewayError::Unauthorized(_) => "authentication_error",
            GatewayError::Forbidden(_) => "permission_error",
            GatewayError::NoAccount(_) => "not_found_error",
            GatewayError::Upstream { .. } | GatewayError::Transport(_) => "upstream_error",
            GatewayError::QuotaExceeded(_) => "rate_limit_error",
            GatewayError::CircuitOpen(_) => "overloaded_error",
            GatewayError::InvalidResponse(_) => "api_error",
            GatewayError::Config(_) => "server_error",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pricing_cost_is_linear_per_million() {
        let pricing = ModelPricing {
            input_per_million: Some(3.0),
            output_per_million: Some(15.0),
            ..ModelPricing::default()
        };
        let cost = pricing.cost_usd(1_000_000, 1_000_000);
        assert!((cost - 18.0).abs() < 1e-9);
        assert!((pricing.cost_usd(500_000, 0) - 1.5).abs() < 1e-9);
    }

    #[test]
    fn error_status_codes_match_http_semantics() {
        assert_eq!(GatewayError::Unauthorized("x".into()).status_code(), 401);
        assert_eq!(GatewayError::QuotaExceeded("x".into()).status_code(), 429);
        assert_eq!(
            GatewayError::Upstream {
                status: 502,
                message: "bad gateway".into()
            }
            .status_code(),
            502
        );
        assert_eq!(GatewayError::CircuitOpen("x".into()).status_code(), 503);
    }
}
