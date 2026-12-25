//! The 14 BASE plugin events plus passthrough for unknown event types.

use serde_json::{Map, Value};

use crate::ProtocolError;

/// One parsed plugin host event.
#[derive(Debug, Clone, PartialEq)]
pub enum BaseEvent {
    /// A sign-in was saved or refreshed.
    Auth {
        /// Provider id.
        provider: String,
        /// Account slot key, when present.
        account: Option<String>,
        /// True when an already signed-in account was saved again.
        again: bool,
    },
    /// Base64 body chunk for a streaming fetch.
    Chunk {
        /// Request id the chunk belongs to.
        id: u64,
        /// Base64-encoded bytes.
        data: String,
    },
    /// Streaming fetch response head.
    Head {
        /// Request id the head belongs to.
        id: u64,
        /// Upstream HTTP status.
        status: u16,
        /// Response headers as raw JSON object.
        headers: Value,
    },
    /// Host memory pressure report.
    Heavy {
        /// Reported held megabytes.
        count: u64,
    },
    /// Per-model busy percentage update.
    Load {
        /// Provider id.
        provider: String,
        /// Model id to busy percent map.
        loads: Value,
    },
    /// Plugin log line.
    Log {
        /// Log level (info, warn, error, ...).
        level: String,
        /// Log message.
        message: String,
    },
    /// A broken plugin account was recovered.
    Recovered {
        /// Provider id.
        provider: String,
        /// Account slot key, when present.
        account: Option<String>,
    },
    /// A sign-in renewal is under way.
    Renewing {
        /// Provider id.
        provider: String,
        /// Account slot key, when present.
        account: Option<String>,
    },
    /// A gateway hook's sign-in notice.
    SignIn {
        /// Provider id.
        provider: String,
        /// Account slot key, when present.
        account: Option<String>,
        /// Sign-in state text.
        state: Option<String>,
    },
    /// A plugin changed model tags.
    Tag {
        /// Provider id.
        provider: String,
        /// Model tag map.
        tags: Value,
    },
    /// A plugin showed a toast.
    Toast {
        /// Toast title.
        title: String,
        /// Optional toast body.
        message: Option<String>,
        /// Optional toast variant.
        variant: Option<String>,
    },
    /// A plugin reported usage it spent on its own.
    Usage {
        /// Provider id.
        provider: String,
        /// Account slot key, when present.
        account: Option<String>,
        /// Raw usage payload.
        usage: Value,
    },
    /// CLI installation download progress.
    CliProgress {
        /// Provider id.
        provider: String,
        /// Bytes downloaded so far.
        done: i64,
        /// Total bytes, or 0 when unknown.
        total: i64,
    },
    /// Plugin loading progress (spec absent means loads begin).
    Loading {
        /// Plugin spec whose load is next.
        spec: Option<String>,
    },
    /// Any event type this version does not know, preserved verbatim.
    Unknown {
        /// Event name.
        event: String,
        /// Original event object.
        value: Value,
    },
}

fn object(value: &Value) -> Result<&Map<String, Value>, ProtocolError> {
    value
        .as_object()
        .ok_or_else(|| ProtocolError::InvalidEvent("event frame must be a JSON object".to_string()))
}

fn text(map: &Map<String, Value>, key: &str) -> Option<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|value| !value.is_empty())
}

fn required_text(map: &Map<String, Value>, key: &str) -> Result<String, ProtocolError> {
    text(map, key)
        .or_else(|| map.get(key).and_then(Value::as_str).map(str::to_string))
        .ok_or_else(|| ProtocolError::InvalidEvent(format!("missing string field {key}")))
}

fn integer(map: &Map<String, Value>, key: &str) -> Option<i64> {
    map.get(key).and_then(Value::as_i64)
}

fn required_u64(map: &Map<String, Value>, key: &str) -> Result<u64, ProtocolError> {
    map.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| ProtocolError::InvalidEvent(format!("missing integer field {key}")))
}

/// Parse one plugin BASE event object into the 14 known variants, preserving
/// unrecognized event types as BaseEvent::Unknown.
pub fn parse_base_event(value: &Value) -> Result<BaseEvent, ProtocolError> {
    let map = object(value)?;
    let event = text(map, "event")
        .ok_or_else(|| ProtocolError::InvalidEvent("missing string field event".to_string()))?;
    let event = match event.as_str() {
        "auth" => BaseEvent::Auth {
            provider: required_text(map, "provider")?,
            account: text(map, "account"),
            again: map.get("again").and_then(Value::as_bool).unwrap_or(false),
        },
        "chunk" => BaseEvent::Chunk {
            id: required_u64(map, "id")?,
            data: map
                .get("data")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        },
        "head" => BaseEvent::Head {
            id: required_u64(map, "id")?,
            status: u16::try_from(integer(map, "status").unwrap_or(200)).unwrap_or(200),
            headers: map.get("headers").cloned().unwrap_or(Value::Null),
        },
        "heavy" => BaseEvent::Heavy {
            count: integer(map, "count").unwrap_or(0).max(0) as u64,
        },
        "load" => BaseEvent::Load {
            provider: required_text(map, "provider")?,
            loads: map.get("loads").cloned().unwrap_or(Value::Null),
        },
        "log" => BaseEvent::Log {
            level: text(map, "level").unwrap_or_else(|| "info".to_string()),
            message: text(map, "message").unwrap_or_default(),
        },
        "recovered" => BaseEvent::Recovered {
            provider: required_text(map, "provider")?,
            account: text(map, "account"),
        },
        "renewing" => BaseEvent::Renewing {
            provider: required_text(map, "provider")?,
            account: text(map, "account"),
        },
        "signIn" => BaseEvent::SignIn {
            provider: required_text(map, "provider")?,
            account: text(map, "account"),
            state: text(map, "state").or_else(|| text(map, "said")),
        },
        "tag" => BaseEvent::Tag {
            provider: required_text(map, "provider")?,
            tags: map.get("tags").cloned().unwrap_or(Value::Null),
        },
        "toast" => BaseEvent::Toast {
            title: text(map, "title").unwrap_or_default(),
            message: text(map, "message"),
            variant: text(map, "variant"),
        },
        "usage" => BaseEvent::Usage {
            provider: required_text(map, "provider")?,
            account: text(map, "account"),
            usage: map.get("usage").cloned().unwrap_or(Value::Null),
        },
        "cliProgress" => BaseEvent::CliProgress {
            provider: required_text(map, "provider")?,
            done: integer(map, "done").unwrap_or(0),
            total: integer(map, "total").unwrap_or(0),
        },
        "loading" => BaseEvent::Loading {
            spec: text(map, "spec"),
        },
        _ => BaseEvent::Unknown {
            event,
            value: value.clone(),
        },
    };
    Ok(event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_all_fourteen_base_events() {
        let cases = vec![
            (
                json!({"event":"auth","provider":"p","account":"p#2","again":true}),
                "auth",
            ),
            (json!({"event":"chunk","id":1,"data":"aGk="}), "chunk"),
            (
                json!({"event":"head","id":1,"status":200,"headers":{"a":"b"}}),
                "head",
            ),
            (json!({"event":"heavy","count":12}), "heavy"),
            (
                json!({"event":"load","provider":"p","loads":{"m":50}}),
                "load",
            ),
            (json!({"event":"log","level":"warn","message":"x"}), "log"),
            (
                json!({"event":"recovered","provider":"p","account":"p"}),
                "recovered",
            ),
            (
                json!({"event":"renewing","provider":"p","account":"p"}),
                "renewing",
            ),
            (
                json!({"event":"signIn","provider":"p","account":"p","state":"expired"}),
                "signIn",
            ),
            (
                json!({"event":"tag","provider":"p","tags":{"m":"fast"}}),
                "tag",
            ),
            (
                json!({"event":"toast","title":"Hi","message":"There","variant":"info"}),
                "toast",
            ),
            (
                json!({"event":"usage","provider":"p","account":"p","usage":{"input":1}}),
                "usage",
            ),
            (
                json!({"event":"cliProgress","provider":"p","done":10,"total":100}),
                "cliProgress",
            ),
            (json!({"event":"loading","spec":"pkg"}), "loading"),
        ];
        for (value, name) in cases {
            let parsed = parse_base_event(&value).expect(name);
            assert!(
                !matches!(parsed, BaseEvent::Unknown { .. }),
                "{name} parsed as unknown"
            );
        }
        assert!(matches!(
            parse_base_event(&json!({"event":"auth","provider":"p","again":true})).unwrap(),
            BaseEvent::Auth { again: true, .. }
        ));
        assert!(matches!(
            parse_base_event(&json!({"event":"loading"})).unwrap(),
            BaseEvent::Loading { spec: None }
        ));
    }

    #[test]
    fn unknown_events_pass_through_verbatim() {
        let value = json!({"event":"futureThing","payload":{"n":1}});
        assert_eq!(
            parse_base_event(&value).unwrap(),
            BaseEvent::Unknown {
                event: "futureThing".to_string(),
                value
            }
        );
        assert!(matches!(
            parse_base_event(&json!({"id":1})),
            Err(ProtocolError::InvalidEvent(_))
        ));
    }
}
