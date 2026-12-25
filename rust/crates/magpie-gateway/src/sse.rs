//! Incremental Server-Sent Events parser and encoder.
//!
//! The parser accepts arbitrary chunk boundaries (a multi-byte UTF-8 sequence
//! or a single SSE line may be split across network reads), CRLF or LF line
//! endings, comments and multi-line `data:` payloads. Events are dispatched
//! on a blank line, matching the SSE specification.

use bytes::Bytes;

/// One parsed Server-Sent Event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    /// Optional `event:` name.
    pub event: Option<String>,
    /// Joined `data:` payload lines.
    pub data: String,
    /// Optional `id:` value.
    pub id: Option<String>,
}

impl SseEvent {
    /// Parse the payload as JSON, if it is valid JSON.
    pub fn json(&self) -> Option<serde_json::Value> {
        serde_json::from_str(&self.data).ok()
    }
}

/// Incremental SSE parser.
#[derive(Debug, Default)]
pub struct SseParser {
    buffer: Vec<u8>,
    event: Option<String>,
    data: String,
    id: Option<String>,
    has_data: bool,
}

impl SseParser {
    /// Create an empty parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed a network chunk and return every event completed by it.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<SseEvent> {
        self.buffer.extend_from_slice(chunk);
        let mut events = Vec::new();
        while let Some(pos) = self
            .buffer
            .iter()
            .position(|&byte| byte == b'\n' || byte == b'\r')
        {
            let mut consume = pos + 1;
            if self.buffer[pos] == b'\r' && self.buffer.get(pos + 1) == Some(&b'\n') {
                consume += 1;
            }
            let line_bytes: Vec<u8> = self.buffer[..pos].to_vec();
            self.buffer.drain(..consume);
            let line = String::from_utf8_lossy(&line_bytes).to_string();
            if line.is_empty() {
                if let Some(event) = self.dispatch() {
                    events.push(event);
                }
                continue;
            }
            self.process_line(&line);
        }
        events
    }

    fn process_line(&mut self, line: &str) {
        if line.is_empty() || line.starts_with(':') {
            return;
        }
        if let Some(rest) = line.strip_prefix("event:") {
            self.event = Some(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        } else if let Some(rest) = line.strip_prefix("data:") {
            let rest = rest.strip_prefix(' ').unwrap_or(rest);
            if self.has_data {
                self.data.push('\n');
            }
            self.data.push_str(rest);
            self.has_data = true;
        } else if let Some(rest) = line.strip_prefix("id:") {
            self.id = Some(rest.strip_prefix(' ').unwrap_or(rest).to_string());
        }
    }

    /// Flush a trailing event that was not followed by a blank line.
    pub fn finish(&mut self) -> Option<SseEvent> {
        if !self.buffer.is_empty() {
            let trailing = std::mem::take(&mut self.buffer);
            let line = String::from_utf8_lossy(&trailing).to_string();
            self.process_line(&line);
        }
        self.dispatch()
    }

    fn dispatch(&mut self) -> Option<SseEvent> {
        let event = self.event.take();
        let id = self.id.take();
        if self.has_data {
            self.has_data = false;
            Some(SseEvent {
                event,
                data: std::mem::take(&mut self.data),
                id,
            })
        } else {
            None
        }
    }
}

/// Encode one SSE event, or a bare `data:` event when `event` is `None`.
pub fn encode_event(event: Option<&str>, data: &str) -> Bytes {
    let mut out = String::with_capacity(data.len() + 32);
    if let Some(name) = event {
        out.push_str("event: ");
        out.push_str(name);
        out.push('\n');
    }
    for line in data.split('\n') {
        out.push_str("data: ");
        out.push_str(line);
        out.push('\n');
    }
    out.push('\n');
    Bytes::from(out)
}

/// Encode a bare `data:` SSE event.
pub fn encode_data(data: &str) -> Bytes {
    encode_event(None, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_events_split_across_chunks() {
        let mut parser = SseParser::new();
        let mut events = Vec::new();
        events.extend(parser.push(b"event: message_st"));
        events.extend(parser.push(b"art\ndata: {\"type\":\"message_start\"}\n"));
        events.extend(parser.push(b"\ndata: [DONE]\n\n"));
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].event.as_deref(), Some("message_start"));
        assert_eq!(events[0].data, "{\"type\":\"message_start\"}");
        assert_eq!(events[1].data, "[DONE]");
    }

    #[test]
    fn handles_crlf_comments_and_multiline_data() {
        let mut parser = SseParser::new();
        let events =
            parser.push(b": keepalive\r\nid: 7\r\ndata: line one\r\ndata: line two\r\n\r\n");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].id.as_deref(), Some("7"));
        assert_eq!(events[0].data, "line one\nline two");
        assert!(events[0].json().is_none());
    }

    #[test]
    fn finish_flushes_trailing_event_without_blank_line() {
        let mut parser = SseParser::new();
        assert!(parser.push(b"data: tail").is_empty());
        let event = parser.finish().expect("flushed");
        assert_eq!(event.data, "tail");
        assert!(parser.finish().is_none());
    }

    #[test]
    fn encoder_round_trips_through_parser() {
        let encoded = encode_event(Some("delta"), "hello\nworld");
        let mut parser = SseParser::new();
        let events = parser.push(&encoded);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].event.as_deref(), Some("delta"));
        assert_eq!(events[0].data, "hello\nworld");
    }
}
