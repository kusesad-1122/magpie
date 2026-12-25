//! Stateful SSE stream converters between the four wire protocols.
//!
//! Each converter consumes upstream [`SseEvent`]s and yields client-facing
//! events incrementally (no buffering of the whole response), so memory stays
//! bounded regardless of stream length. [`ChainedConverter`] composes two
//! converters when a request needs an intermediate OpenAI Chat hop.

use std::collections::HashMap;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::sse::{SseEvent, encode_event};
use crate::translate::now_unix_secs;
use crate::usage::{TokenUsage, usage_from_anthropic, usage_from_gemini, usage_from_openai};

/// Incremental SSE event converter.
pub trait SseConverter: Send {
    /// Consume one upstream event and return zero or more client events.
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent>;
    /// Flush any pending closing events at end of stream.
    fn finish(&mut self) -> Vec<SseEvent>;
}

fn data_event(value: &Value) -> SseEvent {
    SseEvent {
        event: None,
        data: value.to_string(),
        id: None,
    }
}

fn named_event(name: &str, value: &Value) -> SseEvent {
    SseEvent {
        event: Some(name.to_string()),
        data: value.to_string(),
        id: None,
    }
}

fn done_event() -> SseEvent {
    SseEvent {
        event: None,
        data: "[DONE]".to_string(),
        id: None,
    }
}

fn openai_usage(usage: TokenUsage) -> Value {
    json!({
        "prompt_tokens": usage.prompt_tokens,
        "completion_tokens": usage.completion_tokens,
        "total_tokens": usage.total()
    })
}

fn openai_chunk(
    id: &str,
    model: &str,
    created: u64,
    delta: Value,
    finish_reason: Option<&str>,
) -> SseEvent {
    data_event(&json!({
        "id": id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{ "index": 0, "delta": delta, "finish_reason": finish_reason }]
    }))
}

fn openai_finish_reason(reason: &str) -> &'static str {
    match reason {
        "length" => "length",
        "tool_calls" | "function_call" => "tool_calls",
        "content_filter" => "content_filter",
        _ => "stop",
    }
}

fn anthropic_stop_reason(reason: &str) -> &'static str {
    match reason {
        "length" => "max_tokens",
        "tool_calls" | "function_call" => "tool_use",
        "content_filter" => "refusal",
        _ => "end_turn",
    }
}

fn gemini_finish_reason(reason: &str) -> &'static str {
    match reason {
        "MAX_TOKENS" => "length",
        "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" => "content_filter",
        _ => "stop",
    }
}

/// OpenAI Chat chunks → Anthropic Messages SSE events.
pub struct OpenAiToAnthropicStream {
    started: bool,
    finished: bool,
    message_id: String,
    model: String,
    next_block: u64,
    text_block: Option<u64>,
    tool_blocks: HashMap<u64, u64>,
    usage: TokenUsage,
    stop_reason: String,
}

impl OpenAiToAnthropicStream {
    /// Create a converter for the given model.
    pub fn new(model: &str) -> Self {
        Self {
            started: false,
            finished: false,
            message_id: format!("msg_{}", Uuid::new_v4().simple()),
            model: model.to_string(),
            next_block: 0,
            text_block: None,
            tool_blocks: HashMap::new(),
            usage: TokenUsage::default(),
            stop_reason: "end_turn".to_string(),
        }
    }

    fn ensure_started(&mut self, out: &mut Vec<SseEvent>) {
        if self.started {
            return;
        }
        self.started = true;
        out.push(named_event(
            "message_start",
            &json!({
                "type": "message_start",
                "message": {
                    "id": self.message_id,
                    "type": "message",
                    "role": "assistant",
                    "model": self.model,
                    "content": [],
                    "stop_reason": null,
                    "stop_sequence": null,
                    "usage": { "input_tokens": 0, "output_tokens": 0 }
                }
            }),
        ));
    }

    fn close_text_block(&mut self, out: &mut Vec<SseEvent>) {
        if let Some(index) = self.text_block.take() {
            out.push(named_event(
                "content_block_stop",
                &json!({ "type": "content_block_stop", "index": index }),
            ));
        }
    }
}

impl SseConverter for OpenAiToAnthropicStream {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if event.data.trim() == "[DONE]" {
            out.extend(self.finish());
            return out;
        }
        let Some(chunk) = event.json() else {
            return out;
        };
        self.ensure_started(&mut out);
        if let Some(usage) = usage_from_openai(&chunk) {
            self.usage.merge(usage);
        }
        let choice = chunk
            .get("choices")
            .and_then(|choices| choices.get(0))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(delta) = choice.get("delta") {
            if let Some(text) = delta.get("content").and_then(Value::as_str)
                && !text.is_empty()
            {
                let index = match self.text_block {
                    Some(index) => index,
                    None => {
                        let index = self.next_block;
                        self.next_block += 1;
                        self.text_block = Some(index);
                        out.push(named_event(
                            "content_block_start",
                            &json!({
                                "type": "content_block_start",
                                "index": index,
                                "content_block": { "type": "text", "text": "" }
                            }),
                        ));
                        index
                    }
                };
                out.push(named_event(
                    "content_block_delta",
                    &json!({
                        "type": "content_block_delta",
                        "index": index,
                        "delta": { "type": "text_delta", "text": text }
                    }),
                ));
            }
            for call in delta
                .get("tool_calls")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
            {
                let tool_index = call.get("index").and_then(Value::as_u64).unwrap_or(0);
                let function = call.get("function").cloned().unwrap_or(Value::Null);
                let block_index = match self.tool_blocks.get(&tool_index) {
                    Some(index) => *index,
                    None => {
                        self.close_text_block(&mut out);
                        let index = self.next_block;
                        self.next_block += 1;
                        self.tool_blocks.insert(tool_index, index);
                        out.push(named_event(
                            "content_block_start",
                            &json!({
                                "type": "content_block_start",
                                "index": index,
                                "content_block": {
                                    "type": "tool_use",
                                    "id": call.get("id").and_then(Value::as_str).unwrap_or(""),
                                    "name": function.get("name").and_then(Value::as_str).unwrap_or(""),
                                    "input": {}
                                }
                            }),
                        ));
                        index
                    }
                };
                if let Some(arguments) = function.get("arguments").and_then(Value::as_str)
                    && !arguments.is_empty()
                {
                    out.push(named_event(
                        "content_block_delta",
                        &json!({
                            "type": "content_block_delta",
                            "index": block_index,
                            "delta": { "type": "input_json_delta", "partial_json": arguments }
                        }),
                    ));
                }
            }
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.stop_reason = anthropic_stop_reason(reason).to_string();
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if self.finished {
            return out;
        }
        self.ensure_started(&mut out);
        self.close_text_block(&mut out);
        let mut tool_indices: Vec<u64> = self.tool_blocks.values().copied().collect();
        tool_indices.sort_unstable();
        for index in tool_indices {
            out.push(named_event(
                "content_block_stop",
                &json!({ "type": "content_block_stop", "index": index }),
            ));
        }
        out.push(named_event(
            "message_delta",
            &json!({
                "type": "message_delta",
                "delta": { "stop_reason": self.stop_reason, "stop_sequence": null },
                "usage": {
                    "input_tokens": self.usage.prompt_tokens,
                    "output_tokens": self.usage.completion_tokens
                }
            }),
        ));
        out.push(named_event(
            "message_stop",
            &json!({ "type": "message_stop" }),
        ));
        self.finished = true;
        out
    }
}

/// Anthropic Messages SSE events → OpenAI Chat chunks.
pub struct AnthropicToOpenAiStream {
    id: String,
    model: String,
    created: u64,
    role_sent: bool,
    finished: bool,
    done_sent: bool,
    tool_map: HashMap<u64, u64>,
    next_tool: u64,
    usage: TokenUsage,
    finish_reason: String,
}

impl AnthropicToOpenAiStream {
    /// Create a converter for the given fallback model.
    pub fn new(model: &str) -> Self {
        Self {
            id: format!("chatcmpl-{}", Uuid::new_v4().simple()),
            model: model.to_string(),
            created: now_unix_secs(),
            role_sent: false,
            finished: false,
            done_sent: false,
            tool_map: HashMap::new(),
            next_tool: 0,
            usage: TokenUsage::default(),
            finish_reason: "stop".to_string(),
        }
    }

    fn ensure_role(&mut self, out: &mut Vec<SseEvent>) {
        if self.role_sent {
            return;
        }
        self.role_sent = true;
        out.push(openai_chunk(
            &self.id,
            &self.model,
            self.created,
            json!({ "role": "assistant", "content": "" }),
            None,
        ));
    }

    fn emit_finish(&mut self, out: &mut Vec<SseEvent>) {
        if !self.finished {
            self.finished = true;
            self.ensure_role(out);
            out.push(openai_chunk(
                &self.id,
                &self.model,
                self.created,
                json!({}),
                Some(&self.finish_reason),
            ));
            out.push(data_event(&json!({
                "id": self.id,
                "object": "chat.completion.chunk",
                "created": self.created,
                "model": self.model,
                "choices": [],
                "usage": openai_usage(self.usage)
            })));
        }
        if !self.done_sent {
            self.done_sent = true;
            out.push(done_event());
        }
    }
}

impl SseConverter for AnthropicToOpenAiStream {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        let Some(value) = event.json() else {
            return out;
        };
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or("");
        match kind {
            "message_start" => {
                if let Some(message) = value.get("message") {
                    if let Some(id) = message.get("id").and_then(Value::as_str) {
                        self.id = format!("chatcmpl-{id}");
                    }
                    if let Some(model) = message.get("model").and_then(Value::as_str) {
                        self.model = model.to_string();
                    }
                }
                if let Some(usage) = usage_from_anthropic(&value) {
                    self.usage.merge(usage);
                }
                self.ensure_role(&mut out);
            }
            "content_block_start" => {
                self.ensure_role(&mut out);
                if let Some(block) = value.get("content_block")
                    && block.get("type").and_then(Value::as_str) == Some("tool_use")
                {
                    let block_index = value.get("index").and_then(Value::as_u64).unwrap_or(0);
                    let tool_index = self.next_tool;
                    self.next_tool += 1;
                    self.tool_map.insert(block_index, tool_index);
                    out.push(openai_chunk(
                        &self.id,
                        &self.model,
                        self.created,
                        json!({
                            "tool_calls": [{
                                "index": tool_index,
                                "id": block.get("id").and_then(Value::as_str).unwrap_or(""),
                                "type": "function",
                                "function": {
                                    "name": block.get("name").and_then(Value::as_str).unwrap_or(""),
                                    "arguments": ""
                                }
                            }]
                        }),
                        None,
                    ));
                }
            }
            "content_block_delta" => {
                self.ensure_role(&mut out);
                if let Some(delta) = value.get("delta") {
                    match delta.get("type").and_then(Value::as_str) {
                        Some("text_delta") => {
                            let text = delta.get("text").and_then(Value::as_str).unwrap_or("");
                            out.push(openai_chunk(
                                &self.id,
                                &self.model,
                                self.created,
                                json!({ "content": text }),
                                None,
                            ));
                        }
                        Some("input_json_delta") => {
                            let block_index =
                                value.get("index").and_then(Value::as_u64).unwrap_or(0);
                            let tool_index = self.tool_map.get(&block_index).copied().unwrap_or(0);
                            let partial = delta
                                .get("partial_json")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            out.push(openai_chunk(
                                &self.id,
                                &self.model,
                                self.created,
                                json!({
                                    "tool_calls": [{
                                        "index": tool_index,
                                        "function": { "arguments": partial }
                                    }]
                                }),
                                None,
                            ));
                        }
                        _ => {}
                    }
                }
            }
            "message_delta" => {
                if let Some(usage) = usage_from_anthropic(&value) {
                    self.usage.merge(usage);
                }
                if let Some(reason) = value
                    .get("delta")
                    .and_then(|delta| delta.get("stop_reason"))
                    .and_then(Value::as_str)
                {
                    self.finish_reason = openai_finish_reason(reason).to_string();
                }
                self.emit_finish(&mut out);
            }
            "message_stop" => {
                self.emit_finish(&mut out);
            }
            _ => {}
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        self.emit_finish(&mut out);
        out
    }
}

/// Gemini SSE chunks → OpenAI Chat chunks.
pub struct GeminiToOpenAiStream {
    id: String,
    model: String,
    created: u64,
    role_sent: bool,
    finished: bool,
    done_sent: bool,
    usage: TokenUsage,
    finish_reason: String,
    tool_index: u64,
}

impl GeminiToOpenAiStream {
    /// Create a converter for the given model.
    pub fn new(model: &str) -> Self {
        Self {
            id: format!("chatcmpl-{}", Uuid::new_v4().simple()),
            model: model.to_string(),
            created: now_unix_secs(),
            role_sent: false,
            finished: false,
            done_sent: false,
            usage: TokenUsage::default(),
            finish_reason: "stop".to_string(),
            tool_index: 0,
        }
    }

    fn ensure_role(&mut self, out: &mut Vec<SseEvent>) {
        if self.role_sent {
            return;
        }
        self.role_sent = true;
        out.push(openai_chunk(
            &self.id,
            &self.model,
            self.created,
            json!({ "role": "assistant", "content": "" }),
            None,
        ));
    }

    fn emit_finish(&mut self, out: &mut Vec<SseEvent>) {
        if !self.finished {
            self.finished = true;
            self.ensure_role(out);
            out.push(openai_chunk(
                &self.id,
                &self.model,
                self.created,
                json!({}),
                Some(&self.finish_reason),
            ));
            out.push(data_event(&json!({
                "id": self.id,
                "object": "chat.completion.chunk",
                "created": self.created,
                "model": self.model,
                "choices": [],
                "usage": openai_usage(self.usage)
            })));
        }
        if !self.done_sent {
            self.done_sent = true;
            out.push(done_event());
        }
    }
}

impl SseConverter for GeminiToOpenAiStream {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if event.data.trim() == "[DONE]" {
            self.emit_finish(&mut out);
            return out;
        }
        let Some(chunk) = event.json() else {
            return out;
        };
        self.ensure_role(&mut out);
        if let Some(usage) = usage_from_gemini(&chunk) {
            self.usage.merge(usage);
        }
        let candidate = chunk
            .get("candidates")
            .and_then(|candidates| candidates.get(0))
            .cloned()
            .unwrap_or(Value::Null);
        for part in candidate
            .get("content")
            .and_then(|content| content.get("parts"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                out.push(openai_chunk(
                    &self.id,
                    &self.model,
                    self.created,
                    json!({ "content": text }),
                    None,
                ));
            }
            if let Some(call) = part.get("functionCall") {
                let index = self.tool_index;
                self.tool_index += 1;
                out.push(openai_chunk(
                    &self.id,
                    &self.model,
                    self.created,
                    json!({
                        "tool_calls": [{
                            "index": index,
                            "id": format!("call_{}", Uuid::new_v4().simple()),
                            "type": "function",
                            "function": {
                                "name": call.get("name").and_then(Value::as_str).unwrap_or(""),
                                "arguments": call.get("args").cloned().unwrap_or_else(|| json!({})).to_string()
                            }
                        }]
                    }),
                    None,
                ));
            }
        }
        if let Some(reason) = candidate.get("finishReason").and_then(Value::as_str) {
            self.finish_reason = gemini_finish_reason(reason).to_string();
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        self.emit_finish(&mut out);
        out
    }
}

/// OpenAI Chat chunks → Gemini SSE chunks.
pub struct OpenAiToGeminiStream {
    model: String,
    finished: bool,
    usage: TokenUsage,
    finish_reason: String,
    sent_any: bool,
}

impl OpenAiToGeminiStream {
    /// Create a converter for the given model.
    pub fn new(model: &str) -> Self {
        Self {
            model: model.to_string(),
            finished: false,
            usage: TokenUsage::default(),
            finish_reason: "STOP".to_string(),
            sent_any: false,
        }
    }

    fn gemini_finish(reason: &str) -> &'static str {
        match reason {
            "length" => "MAX_TOKENS",
            "content_filter" => "SAFETY",
            _ => "STOP",
        }
    }

    fn emit_finish(&mut self, out: &mut Vec<SseEvent>) {
        if self.finished {
            return;
        }
        self.finished = true;
        out.push(data_event(&json!({
            "candidates": [{
                "content": { "role": "model", "parts": [{ "text": "" }] },
                "finishReason": self.finish_reason,
                "index": 0
            }],
            "usageMetadata": {
                "promptTokenCount": self.usage.prompt_tokens,
                "candidatesTokenCount": self.usage.completion_tokens,
                "totalTokenCount": self.usage.total()
            },
            "modelVersion": self.model
        })));
    }
}

impl SseConverter for OpenAiToGeminiStream {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if event.data.trim() == "[DONE]" {
            self.emit_finish(&mut out);
            return out;
        }
        let Some(chunk) = event.json() else {
            return out;
        };
        if let Some(usage) = usage_from_openai(&chunk) {
            self.usage.merge(usage);
        }
        let choice = chunk
            .get("choices")
            .and_then(|choices| choices.get(0))
            .cloned()
            .unwrap_or(Value::Null);
        let text = choice
            .get("delta")
            .and_then(|delta| delta.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if !text.is_empty() {
            self.sent_any = true;
            out.push(data_event(&json!({
                "candidates": [{
                    "content": { "role": "model", "parts": [{ "text": text }] },
                    "index": 0
                }],
                "modelVersion": self.model
            })));
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish_reason = Self::gemini_finish(reason).to_string();
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        self.emit_finish(&mut out);
        out
    }
}

/// OpenAI Chat chunks → OpenAI Responses SSE events.
pub struct OpenAiToResponsesStream {
    response_id: String,
    message_id: String,
    model: String,
    created: u64,
    started: bool,
    finished: bool,
    text: String,
    usage: TokenUsage,
    finish_reason: String,
}

impl OpenAiToResponsesStream {
    /// Create a converter for the given model.
    pub fn new(model: &str) -> Self {
        Self {
            response_id: format!("resp_{}", Uuid::new_v4().simple()),
            message_id: format!("msg_{}", Uuid::new_v4().simple()),
            model: model.to_string(),
            created: now_unix_secs(),
            started: false,
            finished: false,
            text: String::new(),
            usage: TokenUsage::default(),
            finish_reason: "stop".to_string(),
        }
    }

    fn ensure_started(&mut self, out: &mut Vec<SseEvent>) {
        if self.started {
            return;
        }
        self.started = true;
        out.push(named_event(
            "response.created",
            &json!({
                "type": "response.created",
                "response": {
                    "id": self.response_id,
                    "object": "response",
                    "created_at": self.created,
                    "status": "in_progress",
                    "model": self.model,
                    "output": []
                }
            }),
        ));
        out.push(named_event(
            "response.output_item.added",
            &json!({
                "type": "response.output_item.added",
                "output_index": 0,
                "item": {
                    "id": self.message_id,
                    "type": "message",
                    "status": "in_progress",
                    "role": "assistant",
                    "content": []
                }
            }),
        ));
        out.push(named_event(
            "response.content_part.added",
            &json!({
                "type": "response.content_part.added",
                "item_id": self.message_id,
                "output_index": 0,
                "content_index": 0,
                "part": { "type": "output_text", "text": "", "annotations": [] }
            }),
        ));
    }

    fn emit_completed(&mut self, out: &mut Vec<SseEvent>) {
        if self.finished {
            return;
        }
        self.finished = true;
        self.ensure_started(out);
        out.push(named_event(
            "response.output_text.done",
            &json!({
                "type": "response.output_text.done",
                "item_id": self.message_id,
                "output_index": 0,
                "content_index": 0,
                "text": self.text
            }),
        ));
        out.push(named_event(
            "response.content_part.done",
            &json!({
                "type": "response.content_part.done",
                "item_id": self.message_id,
                "output_index": 0,
                "content_index": 0,
                "part": { "type": "output_text", "text": self.text, "annotations": [] }
            }),
        ));
        let item = json!({
            "id": self.message_id,
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [{ "type": "output_text", "text": self.text, "annotations": [] }]
        });
        out.push(named_event(
            "response.output_item.done",
            &json!({ "type": "response.output_item.done", "output_index": 0, "item": item }),
        ));
        out.push(named_event(
            "response.completed",
            &json!({
                "type": "response.completed",
                "response": {
                    "id": self.response_id,
                    "object": "response",
                    "created_at": self.created,
                    "status": "completed",
                    "model": self.model,
                    "output": [item],
                    "output_text": self.text,
                    "usage": {
                        "input_tokens": self.usage.prompt_tokens,
                        "output_tokens": self.usage.completion_tokens,
                        "total_tokens": self.usage.total()
                    }
                }
            }),
        ));
    }
}

impl SseConverter for OpenAiToResponsesStream {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        if event.data.trim() == "[DONE]" {
            self.emit_completed(&mut out);
            return out;
        }
        let Some(chunk) = event.json() else {
            return out;
        };
        self.ensure_started(&mut out);
        if let Some(usage) = usage_from_openai(&chunk) {
            self.usage.merge(usage);
        }
        let choice = chunk
            .get("choices")
            .and_then(|choices| choices.get(0))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(text) = choice
            .get("delta")
            .and_then(|delta| delta.get("content"))
            .and_then(Value::as_str)
            && !text.is_empty()
        {
            self.text.push_str(text);
            out.push(named_event(
                "response.output_text.delta",
                &json!({
                    "type": "response.output_text.delta",
                    "item_id": self.message_id,
                    "output_index": 0,
                    "content_index": 0,
                    "delta": text
                }),
            ));
        }
        if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish_reason = reason.to_string();
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        self.emit_completed(&mut out);
        out
    }
}

/// OpenAI Responses SSE events → OpenAI Chat chunks.
pub struct ResponsesToOpenAiStream {
    id: String,
    model: String,
    created: u64,
    role_sent: bool,
    finished: bool,
    done_sent: bool,
    usage: TokenUsage,
    finish_reason: String,
}

impl ResponsesToOpenAiStream {
    /// Create a converter for the given fallback model.
    pub fn new(model: &str) -> Self {
        Self {
            id: format!("chatcmpl-{}", Uuid::new_v4().simple()),
            model: model.to_string(),
            created: now_unix_secs(),
            role_sent: false,
            finished: false,
            done_sent: false,
            usage: TokenUsage::default(),
            finish_reason: "stop".to_string(),
        }
    }

    fn ensure_role(&mut self, out: &mut Vec<SseEvent>) {
        if self.role_sent {
            return;
        }
        self.role_sent = true;
        out.push(openai_chunk(
            &self.id,
            &self.model,
            self.created,
            json!({ "role": "assistant", "content": "" }),
            None,
        ));
    }

    fn emit_finish(&mut self, out: &mut Vec<SseEvent>) {
        if !self.finished {
            self.finished = true;
            self.ensure_role(out);
            out.push(openai_chunk(
                &self.id,
                &self.model,
                self.created,
                json!({}),
                Some(&self.finish_reason),
            ));
            out.push(data_event(&json!({
                "id": self.id,
                "object": "chat.completion.chunk",
                "created": self.created,
                "model": self.model,
                "choices": [],
                "usage": openai_usage(self.usage)
            })));
        }
        if !self.done_sent {
            self.done_sent = true;
            out.push(done_event());
        }
    }
}

impl SseConverter for ResponsesToOpenAiStream {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        let Some(value) = event.json() else {
            return out;
        };
        let kind = value
            .get("type")
            .and_then(Value::as_str)
            .or(event.event.as_deref())
            .unwrap_or("");
        match kind {
            "response.created" => {
                if let Some(response) = value.get("response") {
                    if let Some(id) = response.get("id").and_then(Value::as_str) {
                        self.id = format!("chatcmpl-{id}");
                    }
                    if let Some(model) = response.get("model").and_then(Value::as_str) {
                        self.model = model.to_string();
                    }
                }
                self.ensure_role(&mut out);
            }
            "response.output_text.delta" => {
                self.ensure_role(&mut out);
                let delta = value.get("delta").and_then(Value::as_str).unwrap_or("");
                out.push(openai_chunk(
                    &self.id,
                    &self.model,
                    self.created,
                    json!({ "content": delta }),
                    None,
                ));
            }
            "response.completed" => {
                if let Some(usage) = value
                    .get("response")
                    .and_then(|response| response.get("usage"))
                    .and_then(|usage| usage_from_openai(&json!({ "usage": usage })))
                {
                    self.usage.merge(usage);
                }
                self.emit_finish(&mut out);
            }
            "response.failed" | "error" => {
                self.finish_reason = "stop".to_string();
                self.emit_finish(&mut out);
            }
            _ => {}
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        self.emit_finish(&mut out);
        out
    }
}

/// Compose two converters (`first` feeds `second`).
pub struct ChainedConverter {
    first: Box<dyn SseConverter>,
    second: Box<dyn SseConverter>,
}

impl ChainedConverter {
    /// Chain `first` into `second`.
    pub fn new(first: Box<dyn SseConverter>, second: Box<dyn SseConverter>) -> Self {
        Self { first, second }
    }
}

impl SseConverter for ChainedConverter {
    fn feed(&mut self, event: &SseEvent) -> Vec<SseEvent> {
        let mut out = Vec::new();
        for intermediate in self.first.feed(event) {
            out.extend(self.second.feed(&intermediate));
        }
        out
    }

    fn finish(&mut self) -> Vec<SseEvent> {
        let mut out = Vec::new();
        for intermediate in self.first.finish() {
            out.extend(self.second.feed(&intermediate));
        }
        out.extend(self.second.finish());
        out
    }
}

/// Encode a list of events as SSE wire bytes.
pub fn encode_events(events: &[SseEvent]) -> Vec<u8> {
    let mut out = Vec::new();
    for event in events {
        out.extend_from_slice(&encode_event(event.event.as_deref(), &event.data));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sse::SseParser;

    fn feed_all(converter: &mut dyn SseConverter, raw: &[u8]) -> Vec<SseEvent> {
        let mut parser = SseParser::new();
        let mut out = Vec::new();
        for event in parser.push(raw) {
            out.extend(converter.feed(&event));
        }
        if let Some(event) = parser.finish() {
            out.extend(converter.feed(&event));
        }
        out.extend(converter.finish());
        out
    }

    fn texts(events: &[SseEvent]) -> Vec<String> {
        events
            .iter()
            .filter_map(|event| event.json())
            .filter_map(|value| {
                value
                    .pointer("/choices/0/delta/content")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .filter(|text| !text.is_empty())
            .collect()
    }

    #[test]
    fn openai_stream_to_anthropic_events() {
        let raw = b"data: {\"id\":\"c1\",\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Hel\"},\"finish_reason\":null}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"lo\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":5,\"completion_tokens\":2,\"total_tokens\":7}}\n\ndata: [DONE]\n\n";
        let mut converter = OpenAiToAnthropicStream::new("claude-x");
        let events = feed_all(&mut converter, raw);
        let names: Vec<&str> = events.iter().filter_map(|e| e.event.as_deref()).collect();
        assert_eq!(names.first().copied(), Some("message_start"));
        assert!(names.contains(&"content_block_start"));
        assert_eq!(
            names
                .iter()
                .filter(|n| **n == "content_block_delta")
                .count(),
            2
        );
        assert!(names.contains(&"message_delta"));
        assert!(names.contains(&"message_stop"));
        let joined: String = events
            .iter()
            .filter_map(|e| e.json())
            .filter_map(|v| {
                v.pointer("/delta/text")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert_eq!(joined, "Hello");
    }

    #[test]
    fn anthropic_stream_to_openai_chunks() {
        let raw = b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-x\",\"usage\":{\"input_tokens\":9}}}\n\nevent: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Hi\"}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        let mut converter = AnthropicToOpenAiStream::new("claude-x");
        let events = feed_all(&mut converter, raw);
        assert_eq!(texts(&events), vec!["Hi".to_string()]);
        let json: Vec<Value> = events.iter().filter_map(|e| e.json()).collect();
        assert!(json.iter().any(|v| {
            v.pointer("/choices/0/finish_reason")
                .and_then(Value::as_str)
                == Some("stop")
        }));
        assert!(
            json.iter()
                .any(|v| v.pointer("/usage/total_tokens").and_then(Value::as_u64) == Some(12))
        );
        assert!(events.iter().any(|e| e.data == "[DONE]"));
    }

    #[test]
    fn gemini_stream_to_openai_chunks() {
        let raw = b"data: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"A\"}]}}]}\n\ndata: {\"candidates\":[{\"content\":{\"role\":\"model\",\"parts\":[{\"text\":\"B\"}]},\"finishReason\":\"STOP\"}],\"usageMetadata\":{\"promptTokenCount\":4,\"candidatesTokenCount\":2,\"totalTokenCount\":6}}\n\n";
        let mut converter = GeminiToOpenAiStream::new("gemini-x");
        let events = feed_all(&mut converter, raw);
        assert_eq!(texts(&events), vec!["A".to_string(), "B".to_string()]);
        assert!(events.iter().any(|e| e.data == "[DONE]"));
    }

    #[test]
    fn openai_stream_to_gemini_chunks() {
        let raw = b"data: {\"choices\":[{\"delta\":{\"content\":\"A\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"B\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":1,\"completion_tokens\":2,\"total_tokens\":3}}\n\ndata: [DONE]\n\n";
        let mut converter = OpenAiToGeminiStream::new("gemini-x");
        let events = feed_all(&mut converter, raw);
        let text: String = events
            .iter()
            .filter_map(|e| e.json())
            .filter_map(|v| {
                v.pointer("/candidates/0/content/parts/0/text")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .collect();
        assert_eq!(text, "AB");
        assert!(events.iter().filter_map(|e| e.json()).any(|v| {
            v.pointer("/candidates/0/finishReason")
                .and_then(Value::as_str)
                == Some("STOP")
        }));
    }

    #[test]
    fn openai_stream_to_responses_and_back() {
        let raw = b"data: {\"choices\":[{\"delta\":{\"role\":\"assistant\",\"content\":\"Hello\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\" world\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":7,\"completion_tokens\":2,\"total_tokens\":9}}\n\ndata: [DONE]\n\n";
        let mut converter = OpenAiToResponsesStream::new("gpt-x");
        let events = feed_all(&mut converter, raw);
        let names: Vec<&str> = events.iter().filter_map(|e| e.event.as_deref()).collect();
        assert!(names.contains(&"response.created"));
        assert_eq!(
            names
                .iter()
                .filter(|n| **n == "response.output_text.delta")
                .count(),
            2
        );
        assert!(names.contains(&"response.completed"));
        let completed = events
            .iter()
            .filter_map(|e| e.json())
            .find(|v| v["type"] == "response.completed")
            .expect("completed");
        assert_eq!(completed["response"]["output_text"], "Hello world");
        assert_eq!(completed["response"]["usage"]["total_tokens"], 9);

        let mut back = ResponsesToOpenAiStream::new("gpt-x");
        let mut out = Vec::new();
        for event in &events {
            out.extend(back.feed(event));
        }
        out.extend(back.finish());
        assert_eq!(texts(&out).join(""), "Hello world");
        assert!(out.iter().any(|e| e.data == "[DONE]"));
    }

    #[test]
    fn chained_converter_composes_anthropic_to_responses() {
        let raw = b"event: message_start\ndata: {\"type\":\"message_start\",\"message\":{\"id\":\"m1\",\"model\":\"claude-x\",\"usage\":{\"input_tokens\":3}}}\n\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"ok\"}}\n\nevent: message_delta\ndata: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":1}}\n\nevent: message_stop\ndata: {\"type\":\"message_stop\"}\n\n";
        let mut chained = ChainedConverter::new(
            Box::new(AnthropicToOpenAiStream::new("claude-x")),
            Box::new(OpenAiToResponsesStream::new("claude-x")),
        );
        let events = feed_all(&mut chained, raw);
        assert!(
            events
                .iter()
                .any(|e| e.event.as_deref() == Some("response.completed"))
        );
    }
}
