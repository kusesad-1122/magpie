//! JSON-Lines framing for the plugin host protocol.
//!
//! Every frame is one JSON object terminated by a newline. The codec accepts
//! both host-to-magpie replies/events and magpie-to-host requests/control
//! frames so tests and transports share one canonical representation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{ProtocolError, RpcError};

fn deserialize_present<'de, D>(deserializer: D) -> Result<Option<Value>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Value::deserialize(deserializer).map(Some)
}

/// One decoded protocol message.
///
/// Unknown top-level fields are preserved in extra so newer hosts and
/// plugins round-trip without losing data.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PluginMessage {
    /// Request / reply correlation id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    /// RPC method name for requests and control frames.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Method parameters.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present"
    )]
    pub params: Option<Value>,
    /// Successful reply payload.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_present"
    )]
    pub result: Option<Value>,
    /// Failed reply error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
    /// Event name for unsolicited host messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
    /// Extra event fields (status, headers, data, level, ...).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl PluginMessage {
    /// Build a request frame {id, method, params}.
    pub fn request(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            id: Some(id),
            method: Some(method.into()),
            params: Some(params),
            ..Self::default()
        }
    }

    /// Build a success reply {id, result}.
    pub fn result(id: u64, result: Value) -> Self {
        Self {
            id: Some(id),
            result: Some(result),
            ..Self::default()
        }
    }

    /// Build an error reply {id, error}.
    pub fn error(id: u64, error: RpcError) -> Self {
        Self {
            id: Some(id),
            error: Some(error),
            ..Self::default()
        }
    }

    /// Build an unsolicited event {event, ...fields}.
    pub fn event(name: impl Into<String>, fields: Value) -> Self {
        let mut extra = BTreeMap::new();
        let mut id = None;
        match fields {
            Value::Object(map) => {
                for (key, value) in map {
                    if key == "id"
                        && let Some(number) = value.as_u64()
                    {
                        id = Some(number);
                        continue;
                    }
                    extra.insert(key, value);
                }
            }
            Value::Null => {}
            other => {
                extra.insert("value".to_string(), other);
            }
        }
        Self {
            id,
            event: Some(name.into()),
            extra,
            ..Self::default()
        }
    }

    /// Whether this message is an event frame.
    pub fn is_event(&self) -> bool {
        self.event.is_some()
    }

    /// Event name, when this is an event frame.
    pub fn event_name(&self) -> Option<&str> {
        self.event.as_deref()
    }

    /// Read one flattened event field.
    pub fn field(&self, key: &str) -> Option<&Value> {
        self.extra.get(key)
    }
}

/// Encode a protocol message as one JSON-Lines frame (trailing newline included).
pub fn encode_frame(msg: &PluginMessage) -> Result<Vec<u8>, ProtocolError> {
    let mut line = serde_json::to_vec(msg)?;
    line.push(b'\n');
    Ok(line)
}

/// Decode one JSON-Lines frame, accepting an optional trailing CR/LF.
pub fn decode_frame(line: &[u8]) -> Result<PluginMessage, ProtocolError> {
    let mut end = line.len();
    while end > 0 && (line[end - 1] == b'\n' || line[end - 1] == b'\r') {
        end -= 1;
    }
    let trimmed = &line[..end];
    if trimmed.iter().all(u8::is_ascii_whitespace) {
        return Err(ProtocolError::EmptyFrame);
    }
    Ok(serde_json::from_slice::<PluginMessage>(trimmed)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn round_trips_requests_replies_and_events() {
        let frames = vec![
            PluginMessage::request(7, "fetch", json!({"url": "http://x", "window": 65536})),
            PluginMessage::result(7, Value::Null),
            PluginMessage::error(
                8,
                RpcError {
                    code: -1,
                    message: "boom".to_string(),
                },
            ),
            PluginMessage::event(
                "head",
                json!({"id": 9, "status": 200, "headers": {"x": "y"}}),
            ),
            PluginMessage::event("chunk", json!({"id": 9, "data": "aGk="})),
            PluginMessage::event("log", json!({"level": "warn", "message": "hello"})),
        ];
        for frame in frames {
            let encoded = encode_frame(&frame).expect("encode");
            assert!(encoded.ends_with(b"\n"));
            assert_eq!(encoded.iter().filter(|&&b| b == b'\n').count(), 1);
            let decoded = decode_frame(&encoded).expect("decode");
            assert_eq!(decoded, frame);
        }
    }

    #[test]
    fn unknown_fields_are_preserved() {
        let decoded = decode_frame(br#"{"id":1,"result":null,"future":{"a":1}}"#).expect("decode");
        assert_eq!(decoded.field("future"), Some(&json!({"a": 1})));
        let encoded = encode_frame(&decoded).expect("encode");
        assert!(
            String::from_utf8(encoded)
                .unwrap()
                .contains(r#""future":{"a":1}"#)
        );
    }

    #[test]
    fn empty_and_invalid_frames_are_rejected() {
        assert!(matches!(
            decode_frame(b"  \r\n"),
            Err(ProtocolError::EmptyFrame)
        ));
        assert!(matches!(
            decode_frame(b"not json"),
            Err(ProtocolError::Json(_))
        ));
    }
}
