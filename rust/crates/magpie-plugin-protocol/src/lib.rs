//! JSON-Lines RPC protocol shared by the MagpieRS plugin hosts.
//!
//! Mirrors the wire contract implemented by internal/plugin/host.js:
//! {id, method, params} requests, {id, result} / {id, error} replies,
//! streaming head/chunk events and abort/credit control messages.

pub mod codec;
pub mod events;

pub use codec::{PluginMessage, decode_frame, encode_frame};
pub use events::{BaseEvent, parse_base_event};

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Result alias defaulting to ProtocolError.
pub type Result<T, E = ProtocolError> = std::result::Result<T, E>;

/// Control method that cancels an in-flight fetch by request id.
pub const METHOD_ABORT: &str = "abort";
/// Control method that returns n charged bytes to a fetch's window.
pub const METHOD_CREDIT: &str = "credit";
/// Streaming event announcing a fetch response status and headers.
pub const EVENT_HEAD: &str = "head";
/// Streaming event carrying a base64 body chunk.
pub const EVENT_CHUNK: &str = "chunk";
/// Default maximum JSON-Lines frame length (matches host.js wireLineMax).
pub const MAX_WIRE_LINE_DEFAULT: usize = 32 * 1024 * 1024;
/// Default streaming credit window in bytes (matches host.js 512 KiB gate).
pub const STREAM_WINDOW_DEFAULT: u32 = 512 * 1024;

/// Protocol framing and validation failures.
#[derive(Debug, thiserror::Error)]
pub enum ProtocolError {
    /// Frame contained only whitespace or line terminators.
    #[error("empty protocol frame")]
    EmptyFrame,
    /// Frame exceeded the configured maximum byte length.
    #[error("frame of {len} bytes exceeds limit of {max} bytes")]
    FrameTooLarge {
        /// Observed frame byte length.
        len: usize,
        /// Configured maximum byte length.
        max: usize,
    },
    /// Frame was not valid JSON or had the wrong shape.
    #[error("invalid JSON frame: {0}")]
    Json(#[from] serde_json::Error),
    /// Event frame was malformed.
    #[error("invalid event frame: {0}")]
    InvalidEvent(String),
    /// Writing a frame to the host failed.
    #[error("protocol I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Request sent from the host to a plugin runtime over stdin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RpcRequest {
    /// Monotonic request identifier.
    pub id: u64,
    /// Method name such as fetch or gatewayRequest.
    pub method: String,
    /// Method parameters; defaults to JSON null when omitted.
    #[serde(default)]
    pub params: Value,
}

/// Error object returned for a failed request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    /// Numeric error code.
    #[serde(default)]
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

/// Decode one JSON-Lines frame and reject it when it exceeds max_bytes.
pub fn decode_frame_limited(line: &[u8], max_bytes: usize) -> Result<PluginMessage> {
    if line.len() > max_bytes {
        return Err(ProtocolError::FrameTooLarge {
            len: line.len(),
            max: max_bytes,
        });
    }
    decode_frame(line)
}

/// Credit window accounting for a streaming fetch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreditWindow {
    available: u32,
}

/// Errors returned when consuming streaming credit.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CreditError {
    /// Requested more bytes than the peer has granted.
    #[error("credit window exceeded: requested {requested} bytes, {available} available")]
    Exceeded {
        /// Bytes requested for this chunk.
        requested: u32,
        /// Bytes currently available.
        available: u32,
    },
}

impl CreditWindow {
    /// Start a window with the given initial credit.
    pub fn new(initial: u32) -> Self {
        Self { available: initial }
    }

    /// Return n bytes of credit to the peer after the reader consumed them.
    pub fn grant(&mut self, n: u32) {
        self.available = self.available.saturating_add(n);
    }

    /// Consume n bytes of credit or fail without modifying the window.
    pub fn try_consume(&mut self, n: u32) -> std::result::Result<(), CreditError> {
        if n > self.available {
            return Err(CreditError::Exceeded {
                requested: n,
                available: self.available,
            });
        }
        self.available -= n;
        Ok(())
    }

    /// Bytes currently available to send.
    pub fn available(&self) -> u32 {
        self.available
    }
}

/// Multi-account slot key: provider or provider#slot.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SlotKey {
    /// Provider id.
    pub provider: String,
    /// Optional account slot suffix after #.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
}

impl SlotKey {
    /// Build a slot key from provider and optional slot.
    pub fn new(provider: impl Into<String>, slot: Option<String>) -> Self {
        Self {
            provider: provider.into(),
            slot,
        }
    }

    /// Parse provider or provider#slot (empty suffix is treated as no slot).
    pub fn parse(raw: &str) -> Self {
        match raw.split_once('#') {
            Some((provider, slot)) if !slot.is_empty() => {
                Self::new(provider, Some(slot.to_string()))
            }
            Some((provider, _)) => Self::new(provider, None),
            None => Self::new(raw, None),
        }
    }

    /// Format back to wire form.
    pub fn to_wire(&self) -> String {
        match &self.slot {
            Some(slot) if !slot.is_empty() => format!("{}#{}", self.provider, slot),
            _ => self.provider.clone(),
        }
    }
}

/// Renewal lock metadata compatible with host.js lockRenew files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RenewalLock {
    /// Account slot key holding the lock.
    pub account: String,
    /// Owning process id.
    pub pid: u32,
    /// Host identity, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Lock start time in unix milliseconds, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
}

/// Streaming fetch frame decoded from a host event message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RpcEvent {
    /// Response head with status and headers.
    Head {
        /// Fetch request id.
        id: u64,
        /// Upstream status code.
        status: u16,
        /// Response headers.
        headers: BTreeMap<String, String>,
    },
    /// Base64 body chunk.
    Chunk {
        /// Fetch request id.
        id: u64,
        /// Base64-encoded payload.
        data: String,
    },
}

impl RpcEvent {
    /// Decode a streaming event from a PluginMessage; None for other frames.
    pub fn from_message(message: &PluginMessage) -> Result<Option<Self>> {
        let Some(event) = message.event_name() else {
            return Ok(None);
        };
        match event {
            EVENT_HEAD => {
                let id = message
                    .id
                    .or_else(|| message.field("id").and_then(Value::as_u64))
                    .ok_or_else(|| {
                        ProtocolError::InvalidEvent("head event missing id".to_string())
                    })?;
                let status = message
                    .field("status")
                    .and_then(Value::as_u64)
                    .and_then(|value| u16::try_from(value).ok())
                    .unwrap_or(200);
                let mut headers = BTreeMap::new();
                if let Some(map) = message.field("headers").and_then(Value::as_object) {
                    for (key, value) in map {
                        if let Some(text) = value.as_str() {
                            headers.insert(key.clone(), text.to_string());
                        }
                    }
                }
                Ok(Some(Self::Head {
                    id,
                    status,
                    headers,
                }))
            }
            EVENT_CHUNK => {
                let id = message
                    .id
                    .or_else(|| message.field("id").and_then(Value::as_u64))
                    .ok_or_else(|| {
                        ProtocolError::InvalidEvent("chunk event missing id".to_string())
                    })?;
                let data = message
                    .field("data")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                Ok(Some(Self::Chunk { id, data }))
            }
            _ => Ok(None),
        }
    }
}

/// Writable side of the JSON-Lines plugin host channel.
pub struct PluginRpcChannel {
    writer: Mutex<Box<dyn Write + Send>>,
    next_id: AtomicU64,
}

impl PluginRpcChannel {
    /// Wrap a writer (normally the host child's stdin).
    pub fn new(writer: impl Write + Send + 'static) -> Self {
        Self {
            writer: Mutex::new(Box::new(writer)),
            next_id: AtomicU64::new(1),
        }
    }

    /// Write one frame.
    pub fn send(&self, message: &PluginMessage) -> Result<()> {
        let bytes = encode_frame(message)?;
        let mut writer = self
            .writer
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        writer.write_all(&bytes)?;
        writer.flush()?;
        Ok(())
    }

    /// Allocate the next request id and write a request frame.
    pub fn send_request(&self, method: &str, params: Value) -> Result<u64> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        self.send(&PluginMessage::request(id, method, params))?;
        Ok(id)
    }

    /// Write an abort control frame for request_id to cancel an in-flight plugin fetch.
    pub fn abort_request(&self, request_id: &str) -> Result<()> {
        let target = match request_id.parse::<u64>() {
            Ok(id) => Value::from(id),
            Err(_) => Value::from(request_id),
        };
        self.send(&PluginMessage {
            method: Some(METHOD_ABORT.to_string()),
            params: Some(serde_json::json!({ "id": target })),
            ..PluginMessage::default()
        })
    }

    /// Return n bytes of streaming credit for request_id.
    pub fn credit(&self, request_id: &str, n: u32) -> Result<()> {
        let target = match request_id.parse::<u64>() {
            Ok(id) => Value::from(id),
            Err(_) => Value::from(request_id),
        };
        self.send(&PluginMessage {
            method: Some(METHOD_CREDIT.to_string()),
            params: Some(serde_json::json!({ "id": target, "n": n })),
            ..PluginMessage::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Arc;

    #[derive(Clone, Default)]
    struct SharedBuffer(Arc<Mutex<Vec<u8>>>);

    impl Write for SharedBuffer {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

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

    #[test]
    fn frame_limit_rejects_oversized_lines() {
        let frame = encode_frame(&PluginMessage::result(1, json!("hello"))).expect("encode");
        assert!(decode_frame_limited(&frame, frame.len()).is_ok());
        let error = decode_frame_limited(&frame, frame.len() - 1).expect_err("too large");
        assert!(matches!(error, ProtocolError::FrameTooLarge { .. }));
        // A line with no terminator that never ends is bounded too.
        let huge = vec![b'a'; 4096];
        assert!(matches!(
            decode_frame_limited(&huge, 1024),
            Err(ProtocolError::FrameTooLarge {
                len: 4096,
                max: 1024
            })
        ));
    }

    #[test]
    fn credit_window_grants_and_consumes_exact_bytes() {
        let mut window = CreditWindow::new(100);
        assert_eq!(window.available(), 100);
        window.try_consume(40).expect("consume");
        assert_eq!(window.available(), 60);
        assert_eq!(
            window.try_consume(61),
            Err(CreditError::Exceeded {
                requested: 61,
                available: 60
            })
        );
        assert_eq!(window.available(), 60);
        window.grant(20);
        assert_eq!(window.available(), 80);
        window.try_consume(80).expect("consume rest");
        assert_eq!(window.available(), 0);
    }

    #[test]
    fn abort_and_credit_control_frames_are_written() {
        let buffer = SharedBuffer::default();
        let channel = PluginRpcChannel::new(buffer.clone());
        channel.abort_request("42").expect("abort");
        channel.credit("42", 1024).expect("credit");
        let written = String::from_utf8(buffer.0.lock().unwrap().clone()).expect("utf8");
        let lines: Vec<Value> = written
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(lines[0], json!({"method": "abort", "params": {"id": 42}}));
        assert_eq!(
            lines[1],
            json!({"method": "credit", "params": {"id": 42, "n": 1024}})
        );
    }

    #[test]
    fn slot_keys_and_stream_events_parse() {
        let plain = SlotKey::parse("anthropic");
        assert_eq!(plain.provider, "anthropic");
        assert_eq!(plain.slot, None);
        assert_eq!(plain.to_wire(), "anthropic");
        let slotted = SlotKey::parse("anthropic#team-2");
        assert_eq!(slotted.slot.as_deref(), Some("team-2"));
        assert_eq!(slotted.to_wire(), "anthropic#team-2");

        let head = PluginMessage::event(
            EVENT_HEAD,
            json!({"id": 5, "status": 206, "headers": {"x-a": "b", "n": 1}}),
        );
        assert_eq!(
            RpcEvent::from_message(&head).expect("head"),
            Some(RpcEvent::Head {
                id: 5,
                status: 206,
                headers: BTreeMap::from([("x-a".to_string(), "b".to_string())])
            })
        );
        let chunk = PluginMessage::event(EVENT_CHUNK, json!({"id": 5, "data": "aGk="}));
        assert_eq!(
            RpcEvent::from_message(&chunk).expect("chunk"),
            Some(RpcEvent::Chunk {
                id: 5,
                data: "aGk=".to_string()
            })
        );
        assert_eq!(
            RpcEvent::from_message(&PluginMessage::result(5, Value::Null)).expect("other"),
            None
        );
    }
}
