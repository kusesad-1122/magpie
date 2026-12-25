//! JSON-Lines RPC protocol shared by the MagpieRS plugin hosts.
//!
//! Mirrors the wire contract implemented by `internal/plugin/host.js`:
//! `{id, method, params}` requests, `{id, result}` / `{id, error}` replies,
//! streaming `head`/`chunk` events and `abort`/`credit` control messages.
//! Phase 2 adds the codec, framing limits and backpressure window on top of
//! these types.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Control method that cancels an in-flight fetch by request id.
pub const METHOD_ABORT: &str = "abort";
/// Control method that returns `n` charged bytes to a fetch's window.
pub const METHOD_CREDIT: &str = "credit";
/// Streaming event announcing a fetch response status and headers.
pub const EVENT_HEAD: &str = "head";
/// Streaming event carrying a base64 body chunk.
pub const EVENT_CHUNK: &str = "chunk";

/// Request sent from the host to a plugin runtime over stdin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcRequest {
    /// Monotonic request identifier.
    pub id: u64,
    /// Method name such as `fetch` or `gatewayRequest`.
    pub method: String,
    /// Method parameters; defaults to JSON `null` when omitted.
    #[serde(default)]
    pub params: Value,
}

/// Error object returned for a failed request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    /// Numeric error code.
    pub code: i64,
    /// Human-readable error message.
    pub message: String,
}

/// Reply sent by a plugin runtime for one request id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcOutcome {
    /// Successful reply carrying the method result.
    Result {
        /// Request identifier being answered.
        id: u64,
        /// Method result payload.
        result: Value,
    },
    /// Failed reply carrying an error object.
    Error {
        /// Request identifier being answered.
        id: u64,
        /// Error details.
        error: RpcError,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_round_trips_with_default_params() {
        let request: RpcRequest =
            serde_json::from_str(r#"{"id":7,"method":"fetch"}"#).expect("parse");
        assert_eq!(request.id, 7);
        assert_eq!(request.method, "fetch");
        assert_eq!(request.params, Value::Null);

        let encoded = serde_json::to_string(&RpcRequest {
            id: 8,
            method: METHOD_CREDIT.to_string(),
            params: json!({"id": 7, "n": 65536}),
        })
        .expect("encode");
        assert_eq!(
            encoded,
            r#"{"id":8,"method":"credit","params":{"id":7,"n":65536}}"#
        );
    }

    #[test]
    fn outcomes_round_trip() {
        let ok: RpcOutcome = serde_json::from_str(r#"{"id":1,"result":null}"#).expect("parse ok");
        assert_eq!(
            ok,
            RpcOutcome::Result {
                id: 1,
                result: Value::Null
            }
        );
        let error: RpcOutcome =
            serde_json::from_str(r#"{"id":2,"error":{"code":-1,"message":"boom"}}"#)
                .expect("parse error");
        assert_eq!(
            error,
            RpcOutcome::Error {
                id: 2,
                error: RpcError {
                    code: -1,
                    message: "boom".to_string()
                }
            }
        );
    }
}
