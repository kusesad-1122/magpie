//! Non-streaming protocol translation between OpenAI Chat, OpenAI Responses,
//! Anthropic Messages and Gemini generateContent.
//!
//! Conversions preserve text, images (data URIs), tools/tool calls, stop
//! reasons and token usage for the common request/response shapes used by
//! coding agents. Unknown fields are dropped on translation (the native
//! passthrough path keeps them byte-for-byte).

use serde_json::{Value, json};
use uuid::Uuid;

use magpie_core::GatewayError;

use crate::usage::{TokenUsage, usage_from_anthropic, usage_from_gemini, usage_from_openai};

/// Current Unix timestamp in seconds.
pub fn now_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn bad_request(message: impl Into<String>) -> GatewayError {
    GatewayError::BadRequest(message.into())
}

/// Extract plain text from a string or an array of content parts.
pub fn extract_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join(""),
        _ => String::new(),
    }
}

fn parse_arguments(raw: &Value) -> Value {
    match raw {
        Value::String(text) => {
            serde_json::from_str(text).unwrap_or_else(|_| json!({ "raw": text }))
        }
        other => other.clone(),
    }
}

fn openai_usage_json(usage: TokenUsage) -> Value {
    json!({
        "prompt_tokens": usage.prompt_tokens,
        "completion_tokens": usage.completion_tokens,
        "total_tokens": usage.total(),
        "prompt_tokens_details": { "cached_tokens": usage.cache_read_tokens }
    })
}

fn anthropic_usage_json(usage: TokenUsage) -> Value {
    json!({
        "input_tokens": usage.prompt_tokens,
        "output_tokens": usage.completion_tokens,
        "cache_read_input_tokens": usage.cache_read_tokens,
        "cache_creation_input_tokens": usage.cache_write_tokens
    })
}

fn openai_content_to_anthropic(content: &Value) -> Value {
    match content {
        Value::String(text) => json!([{ "type": "text", "text": text }]),
        Value::Array(parts) => {
            let mut blocks = Vec::new();
            for part in parts {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") | Some("input_text") | Some("output_text") => {
                        blocks.push(json!({
                            "type": "text",
                            "text": part.get("text").and_then(Value::as_str).unwrap_or("")
                        }));
                    }
                    Some("image_url") => {
                        let url = part
                            .get("image_url")
                            .and_then(|image| image.get("url"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if let Some(rest) = url.strip_prefix("data:")
                            && let Some((meta, data)) = rest.split_once(',')
                        {
                            let media_type = meta.split(';').next().unwrap_or("image/png");
                            blocks.push(json!({
                                "type": "image",
                                "source": { "type": "base64", "media_type": media_type, "data": data }
                            }));
                        } else if !url.is_empty() {
                            blocks.push(json!({
                                "type": "image",
                                "source": { "type": "url", "url": url }
                            }));
                        }
                    }
                    _ => {}
                }
            }
            if blocks.is_empty() {
                json!([{ "type": "text", "text": extract_text(content) }])
            } else {
                Value::Array(blocks)
            }
        }
        _ => json!([{ "type": "text", "text": "" }]),
    }
}

fn push_anthropic_message(messages: &mut Vec<Value>, role: &str, content: Vec<Value>) {
    if let Some(last) = messages.last_mut()
        && last.get("role").and_then(Value::as_str) == Some(role)
        && let Some(existing) = last.get_mut("content").and_then(Value::as_array_mut)
    {
        existing.extend(content);
        return;
    }
    messages.push(json!({ "role": role, "content": content }));
}

fn map_anthropic_tool_choice(choice: &Value) -> Option<Value> {
    match choice {
        Value::String(text) => match text.as_str() {
            "auto" => Some(json!({ "type": "auto" })),
            "required" => Some(json!({ "type": "any" })),
            "none" => Some(json!({ "type": "none" })),
            _ => None,
        },
        Value::Object(_) if choice.get("type").and_then(Value::as_str) == Some("function") => {
            let name = choice
                .get("function")
                .and_then(|function| function.get("name"))
                .and_then(Value::as_str)?;
            Some(json!({ "type": "tool", "name": name }))
        }
        _ => None,
    }
}

/// Convert an OpenAI Chat Completions request to an Anthropic Messages request.
pub fn openai_chat_to_anthropic(req: &Value) -> Result<Value, GatewayError> {
    let model = req
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| bad_request("missing model"))?;
    let max_tokens = req
        .get("max_tokens")
        .or_else(|| req.get("max_completion_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(4096);
    let mut out = json!({ "model": model, "max_tokens": max_tokens });

    if let Some(value) = req.get("temperature") {
        out["temperature"] = value.clone();
    }
    if let Some(value) = req.get("top_p") {
        out["top_p"] = value.clone();
    }
    if let Some(stop) = req.get("stop") {
        out["stop_sequences"] = match stop {
            Value::String(text) => json!([text]),
            Value::Array(_) => stop.clone(),
            _ => Value::Null,
        };
    }
    if let Some(stream) = req.get("stream").and_then(Value::as_bool) {
        out["stream"] = json!(stream);
    }

    let mut system_parts = Vec::new();
    let mut messages: Vec<Value> = Vec::new();
    for message in req
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        match role {
            "system" | "developer" => {
                let text = extract_text(message.get("content").unwrap_or(&Value::Null));
                if !text.is_empty() {
                    system_parts.push(text);
                }
            }
            "tool" => {
                let tool_use_id = message
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let text = extract_text(message.get("content").unwrap_or(&Value::Null));
                push_anthropic_message(
                    &mut messages,
                    "user",
                    vec![json!({
                        "type": "tool_result",
                        "tool_use_id": tool_use_id,
                        "content": text
                    })],
                );
            }
            "assistant" => {
                let mut blocks = Vec::new();
                let text = extract_text(message.get("content").unwrap_or(&Value::Null));
                if !text.is_empty() {
                    blocks.push(json!({ "type": "text", "text": text }));
                }
                for call in message
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    let function = call.get("function").cloned().unwrap_or(Value::Null);
                    blocks.push(json!({
                        "type": "tool_use",
                        "id": call.get("id").and_then(Value::as_str).unwrap_or(""),
                        "name": function.get("name").and_then(Value::as_str).unwrap_or(""),
                        "input": parse_arguments(function.get("arguments").unwrap_or(&Value::Null))
                    }));
                }
                if blocks.is_empty() {
                    blocks.push(json!({ "type": "text", "text": "" }));
                }
                push_anthropic_message(&mut messages, "assistant", blocks);
            }
            _ => {
                let content = message.get("content").unwrap_or(&Value::Null);
                let blocks = openai_content_to_anthropic(content)
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                push_anthropic_message(&mut messages, "user", blocks);
            }
        }
    }
    if !system_parts.is_empty() {
        out["system"] = json!(system_parts.join("\n\n"));
    }
    out["messages"] = Value::Array(messages);

    if let Some(tools) = req.get("tools").and_then(Value::as_array) {
        let mut converted = Vec::new();
        for tool in tools {
            if tool
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("function")
                != "function"
            {
                continue;
            }
            let function = tool.get("function").cloned().unwrap_or(Value::Null);
            let Some(name) = function.get("name").and_then(Value::as_str) else {
                continue;
            };
            converted.push(json!({
                "name": name,
                "description": function.get("description").cloned().unwrap_or(json!("")),
                "input_schema": function.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
            }));
        }
        if !converted.is_empty() {
            out["tools"] = Value::Array(converted);
        }
    }
    if let Some(choice) = req.get("tool_choice")
        && let Some(mapped) = map_anthropic_tool_choice(choice)
    {
        out["tool_choice"] = mapped;
    }
    Ok(out)
}

fn map_anthropic_stop_reason(reason: &str) -> &'static str {
    match reason {
        "max_tokens" => "length",
        "tool_use" => "tool_calls",
        "refusal" => "content_filter",
        _ => "stop",
    }
}

/// Convert an Anthropic Messages response to an OpenAI Chat Completion.
pub fn anthropic_to_openai_response(resp: &Value, model: &str) -> Result<Value, GatewayError> {
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for block in resp
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => text.push_str(block.get("text").and_then(Value::as_str).unwrap_or("")),
            Some("tool_use") => {
                tool_calls.push(json!({
                    "id": block.get("id").and_then(Value::as_str).unwrap_or(""),
                    "type": "function",
                    "function": {
                        "name": block.get("name").and_then(Value::as_str).unwrap_or(""),
                        "arguments": block.get("input").cloned().unwrap_or_else(|| json!({})).to_string()
                    }
                }));
            }
            _ => {}
        }
    }
    let finish_reason = map_anthropic_stop_reason(
        resp.get("stop_reason")
            .and_then(Value::as_str)
            .unwrap_or("end_turn"),
    );
    let usage = usage_from_anthropic(resp).unwrap_or_default();
    let mut message = json!({
        "role": "assistant",
        "content": if text.is_empty() && !tool_calls.is_empty() { Value::Null } else { json!(text) }
    });
    if !tool_calls.is_empty() {
        message["tool_calls"] = Value::Array(tool_calls);
    }
    let id = resp
        .get("id")
        .and_then(Value::as_str)
        .map(|id| format!("chatcmpl-{id}"))
        .unwrap_or_else(|| format!("chatcmpl-{}", Uuid::new_v4()));
    Ok(json!({
        "id": id,
        "object": "chat.completion",
        "created": now_unix_secs(),
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "finish_reason": finish_reason
        }],
        "usage": openai_usage_json(usage)
    }))
}

fn map_openai_tool_choice(choice: &Value) -> Option<Value> {
    match choice {
        Value::String(text) => match text.as_str() {
            "auto" => Some(json!({ "type": "auto" })),
            "required" => Some(json!({ "type": "any" })),
            "none" => Some(json!({ "type": "none" })),
            _ => None,
        },
        Value::Object(_) => {
            let name = choice
                .get("function")
                .and_then(|function| function.get("name"))
                .and_then(Value::as_str)?;
            Some(json!({ "type": "tool", "name": name }))
        }
        _ => None,
    }
}

fn anthropic_blocks_to_openai_content(blocks: &[Value]) -> (Value, Vec<Value>, Vec<Value>) {
    // Returns (content, tool_calls, tool_result_messages).
    let mut text = String::new();
    let mut parts = Vec::new();
    let mut has_image = false;
    let mut tool_calls = Vec::new();
    let mut tool_results = Vec::new();
    for block in blocks {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => {
                let chunk = block.get("text").and_then(Value::as_str).unwrap_or("");
                text.push_str(chunk);
                parts.push(json!({ "type": "text", "text": chunk }));
            }
            Some("image") => {
                has_image = true;
                let source = block.get("source").cloned().unwrap_or(Value::Null);
                if source.get("type").and_then(Value::as_str) == Some("base64") {
                    let media_type = source
                        .get("media_type")
                        .and_then(Value::as_str)
                        .unwrap_or("image/png");
                    let data = source.get("data").and_then(Value::as_str).unwrap_or("");
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": { "url": format!("data:{media_type};base64,{data}") }
                    }));
                } else if let Some(url) = source.get("url").and_then(Value::as_str) {
                    parts.push(json!({ "type": "image_url", "image_url": { "url": url } }));
                }
            }
            Some("tool_use") => {
                tool_calls.push(json!({
                    "id": block.get("id").and_then(Value::as_str).unwrap_or(""),
                    "type": "function",
                    "function": {
                        "name": block.get("name").and_then(Value::as_str).unwrap_or(""),
                        "arguments": block.get("input").cloned().unwrap_or_else(|| json!({})).to_string()
                    }
                }));
            }
            Some("tool_result") => {
                let content = block.get("content").cloned().unwrap_or(Value::Null);
                tool_results.push(json!({
                    "role": "tool",
                    "tool_call_id": block.get("tool_use_id").and_then(Value::as_str).unwrap_or(""),
                    "content": extract_text(&content)
                }));
            }
            _ => {}
        }
    }
    let content = if has_image {
        Value::Array(parts)
    } else {
        Value::String(text)
    };
    (content, tool_calls, tool_results)
}

/// Convert an Anthropic Messages request to an OpenAI Chat Completions request.
pub fn anthropic_to_openai_chat_request(req: &Value) -> Result<Value, GatewayError> {
    let model = req
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| bad_request("missing model"))?;
    let mut out = json!({ "model": model });
    if let Some(max_tokens) = req.get("max_tokens").and_then(Value::as_u64) {
        out["max_tokens"] = json!(max_tokens);
    }
    for key in ["temperature", "top_p"] {
        if let Some(value) = req.get(key) {
            out[key] = value.clone();
        }
    }
    if let Some(stream) = req.get("stream").and_then(Value::as_bool) {
        out["stream"] = json!(stream);
    }
    if let Some(stop) = req.get("stop_sequences") {
        out["stop"] = stop.clone();
    }

    let mut messages: Vec<Value> = Vec::new();
    if let Some(system) = req.get("system") {
        let text = extract_text(system);
        if !text.is_empty() {
            messages.push(json!({ "role": "system", "content": text }));
        }
    }
    for message in req
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        let content = message.get("content").cloned().unwrap_or(Value::Null);
        match content {
            Value::String(text) => {
                messages.push(json!({ "role": role, "content": text }));
            }
            Value::Array(blocks) => {
                let (openai_content, tool_calls, tool_results) =
                    anthropic_blocks_to_openai_content(&blocks);
                for tool_result in tool_results {
                    messages.push(tool_result);
                }
                if role == "assistant" {
                    let mut assistant = json!({
                        "role": "assistant",
                        "content": if openai_content.as_str() == Some("") && !tool_calls.is_empty() {
                            Value::Null
                        } else {
                            openai_content
                        }
                    });
                    if !tool_calls.is_empty() {
                        assistant["tool_calls"] = Value::Array(tool_calls);
                    }
                    messages.push(assistant);
                } else if openai_content.as_str() != Some("") || openai_content.is_array() {
                    messages.push(json!({ "role": "user", "content": openai_content }));
                }
            }
            _ => {}
        }
    }
    out["messages"] = Value::Array(messages);

    if let Some(tools) = req.get("tools").and_then(Value::as_array) {
        let mut converted = Vec::new();
        for tool in tools {
            let Some(name) = tool.get("name").and_then(Value::as_str) else {
                continue;
            };
            converted.push(json!({
                "type": "function",
                "function": {
                    "name": name,
                    "description": tool.get("description").cloned().unwrap_or(json!("")),
                    "parameters": tool.get("input_schema").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
                }
            }));
        }
        if !converted.is_empty() {
            out["tools"] = Value::Array(converted);
        }
    }
    if let Some(choice) = req.get("tool_choice")
        && let Some(mapped) = map_openai_tool_choice(choice)
    {
        out["tool_choice"] = mapped;
    }
    Ok(out)
}

/// Convert an OpenAI Chat Completions response to an Anthropic Messages response.
pub fn openai_chat_to_anthropic_response(resp: &Value, model: &str) -> Result<Value, GatewayError> {
    let choice = resp
        .get("choices")
        .and_then(|choices| choices.get(0))
        .cloned()
        .unwrap_or(Value::Null);
    let message = choice.get("message").cloned().unwrap_or(Value::Null);
    let mut content = Vec::new();
    let text = extract_text(message.get("content").unwrap_or(&Value::Null));
    if !text.is_empty() {
        content.push(json!({ "type": "text", "text": text }));
    }
    for call in message
        .get("tool_calls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let function = call.get("function").cloned().unwrap_or(Value::Null);
        content.push(json!({
            "type": "tool_use",
            "id": call.get("id").and_then(Value::as_str).unwrap_or(""),
            "name": function.get("name").and_then(Value::as_str).unwrap_or(""),
            "input": parse_arguments(function.get("arguments").unwrap_or(&Value::Null))
        }));
    }
    if content.is_empty() {
        content.push(json!({ "type": "text", "text": "" }));
    }
    let stop_reason = match choice.get("finish_reason").and_then(Value::as_str) {
        Some("length") => "max_tokens",
        Some("tool_calls") | Some("function_call") => "tool_use",
        Some("content_filter") => "refusal",
        _ => "end_turn",
    };
    let usage = usage_from_openai(resp).unwrap_or_default();
    let id = resp
        .get("id")
        .and_then(Value::as_str)
        .map(|id| format!("msg_{id}"))
        .unwrap_or_else(|| format!("msg_{}", Uuid::new_v4()));
    Ok(json!({
        "id": id,
        "type": "message",
        "role": "assistant",
        "model": model,
        "content": content,
        "stop_reason": stop_reason,
        "stop_sequence": Value::Null,
        "usage": anthropic_usage_json(usage)
    }))
}

fn gemini_parts_from_openai_content(content: &Value) -> Vec<Value> {
    match content {
        Value::String(text) => vec![json!({ "text": text })],
        Value::Array(parts) => {
            let mut out = Vec::new();
            for part in parts {
                match part.get("type").and_then(Value::as_str) {
                    Some("text") | Some("input_text") | Some("output_text") => {
                        out.push(json!({
                            "text": part.get("text").and_then(Value::as_str).unwrap_or("")
                        }));
                    }
                    Some("image_url") => {
                        let url = part
                            .get("image_url")
                            .and_then(|image| image.get("url"))
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if let Some(rest) = url.strip_prefix("data:")
                            && let Some((meta, data)) = rest.split_once(',')
                        {
                            let mime_type = meta.split(';').next().unwrap_or("image/png");
                            out.push(json!({
                                "inlineData": { "mimeType": mime_type, "data": data }
                            }));
                        }
                    }
                    _ => {}
                }
            }
            if out.is_empty() {
                vec![json!({ "text": extract_text(content) })]
            } else {
                out
            }
        }
        _ => vec![json!({ "text": "" })],
    }
}

/// Convert an OpenAI Chat Completions request to a Gemini generateContent body.
pub fn openai_chat_to_gemini(req: &Value, model: Option<&str>) -> Result<Value, GatewayError> {
    let mut system_parts = Vec::new();
    let mut contents = Vec::new();
    for message in req
        .get("messages")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        let content = message.get("content").cloned().unwrap_or(Value::Null);
        match role {
            "system" | "developer" => {
                let text = extract_text(&content);
                if !text.is_empty() {
                    system_parts.push(json!({ "text": text }));
                }
            }
            "tool" => {
                contents.push(json!({
                    "role": "user",
                    "parts": [{
                        "functionResponse": {
                            "name": message.get("tool_call_id").and_then(Value::as_str).unwrap_or("tool"),
                            "response": { "result": extract_text(&content) }
                        }
                    }]
                }));
            }
            "assistant" => {
                let mut parts = gemini_parts_from_openai_content(&content);
                for call in message
                    .get("tool_calls")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                {
                    let function = call.get("function").cloned().unwrap_or(Value::Null);
                    parts.push(json!({
                        "functionCall": {
                            "name": function.get("name").and_then(Value::as_str).unwrap_or(""),
                            "args": parse_arguments(function.get("arguments").unwrap_or(&Value::Null))
                        }
                    }));
                }
                contents.push(json!({ "role": "model", "parts": parts }));
            }
            _ => {
                contents.push(json!({
                    "role": "user",
                    "parts": gemini_parts_from_openai_content(&content)
                }));
            }
        }
    }

    let mut out = json!({ "contents": contents });
    if !system_parts.is_empty() {
        out["systemInstruction"] = json!({ "parts": system_parts });
    }
    let mut generation = serde_json::Map::new();
    if let Some(temperature) = req.get("temperature") {
        generation.insert("temperature".to_string(), temperature.clone());
    }
    if let Some(top_p) = req.get("top_p") {
        generation.insert("topP".to_string(), top_p.clone());
    }
    if let Some(max_tokens) = req
        .get("max_tokens")
        .or_else(|| req.get("max_completion_tokens"))
        .and_then(Value::as_u64)
    {
        generation.insert("maxOutputTokens".to_string(), json!(max_tokens));
    }
    if let Some(stop) = req.get("stop") {
        let stops = match stop {
            Value::String(text) => vec![Value::String(text.clone())],
            Value::Array(items) => items.clone(),
            _ => Vec::new(),
        };
        if !stops.is_empty() {
            generation.insert("stopSequences".to_string(), Value::Array(stops));
        }
    }
    if !generation.is_empty() {
        out["generationConfig"] = Value::Object(generation);
    }
    if let Some(tools) = req.get("tools").and_then(Value::as_array) {
        let mut declarations = Vec::new();
        for tool in tools {
            let function = tool.get("function").cloned().unwrap_or(Value::Null);
            let Some(name) = function.get("name").and_then(Value::as_str) else {
                continue;
            };
            declarations.push(json!({
                "name": name,
                "description": function.get("description").cloned().unwrap_or(json!("")),
                "parameters": function.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
            }));
        }
        if !declarations.is_empty() {
            out["tools"] = json!([{ "functionDeclarations": declarations }]);
        }
    }
    if let Some(model) = model {
        out["model"] = json!(model);
    }
    Ok(out)
}

fn map_gemini_finish_reason(reason: &str) -> &'static str {
    match reason {
        "MAX_TOKENS" => "length",
        "SAFETY" | "RECITATION" | "BLOCKLIST" | "PROHIBITED_CONTENT" => "content_filter",
        _ => "stop",
    }
}

/// Convert a Gemini generateContent response to an OpenAI Chat Completion.
pub fn gemini_to_openai_response(resp: &Value, model: &str) -> Result<Value, GatewayError> {
    let candidate = resp
        .get("candidates")
        .and_then(|candidates| candidates.get(0))
        .cloned()
        .unwrap_or(Value::Null);
    let parts = candidate
        .get("content")
        .and_then(|content| content.get("parts"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    for part in &parts {
        if let Some(chunk) = part.get("text").and_then(Value::as_str) {
            text.push_str(chunk);
        }
        if let Some(call) = part.get("functionCall") {
            tool_calls.push(json!({
                "id": format!("call_{}", Uuid::new_v4().simple()),
                "type": "function",
                "function": {
                    "name": call.get("name").and_then(Value::as_str).unwrap_or(""),
                    "arguments": call.get("args").cloned().unwrap_or_else(|| json!({})).to_string()
                }
            }));
        }
    }
    let finish_reason = map_gemini_finish_reason(
        candidate
            .get("finishReason")
            .and_then(Value::as_str)
            .unwrap_or("STOP"),
    );
    let usage = usage_from_gemini(resp).unwrap_or_default();
    let mut message = json!({
        "role": "assistant",
        "content": if text.is_empty() && !tool_calls.is_empty() { Value::Null } else { json!(text) }
    });
    if !tool_calls.is_empty() {
        message["tool_calls"] = Value::Array(tool_calls);
    }
    Ok(json!({
        "id": format!("chatcmpl-{}", Uuid::new_v4()),
        "object": "chat.completion",
        "created": now_unix_secs(),
        "model": model,
        "choices": [{
            "index": 0,
            "message": message,
            "finish_reason": finish_reason
        }],
        "usage": openai_usage_json(usage)
    }))
}

/// Convert a Gemini generateContent request to an OpenAI Chat request.
pub fn gemini_to_chat_request(req: &Value, model: &str) -> Result<Value, GatewayError> {
    let mut messages = Vec::new();
    if let Some(system) = req.get("systemInstruction") {
        let text = extract_text(system.get("parts").unwrap_or(&Value::Null));
        if !text.is_empty() {
            messages.push(json!({ "role": "system", "content": text }));
        }
    }
    for content in req
        .get("contents")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let role = content
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("user");
        let parts = content
            .get("parts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut text = String::new();
        let mut tool_calls = Vec::new();
        let mut openai_parts = Vec::new();
        let mut has_image = false;
        for part in &parts {
            if let Some(chunk) = part.get("text").and_then(Value::as_str) {
                text.push_str(chunk);
                openai_parts.push(json!({ "type": "text", "text": chunk }));
            }
            if let Some(call) = part.get("functionCall") {
                tool_calls.push(json!({
                    "id": format!("call_{}", Uuid::new_v4().simple()),
                    "type": "function",
                    "function": {
                        "name": call.get("name").and_then(Value::as_str).unwrap_or(""),
                        "arguments": call.get("args").cloned().unwrap_or_else(|| json!({})).to_string()
                    }
                }));
            }
            if let Some(inline) = part.get("inlineData") {
                has_image = true;
                let mime = inline
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .unwrap_or("image/png");
                let data = inline.get("data").and_then(Value::as_str).unwrap_or("");
                openai_parts.push(json!({
                    "type": "image_url",
                    "image_url": { "url": format!("data:{mime};base64,{data}") }
                }));
            }
        }
        if role == "model" || role == "assistant" {
            let mut message = json!({
                "role": "assistant",
                "content": if text.is_empty() && !tool_calls.is_empty() { Value::Null } else { json!(text) }
            });
            if !tool_calls.is_empty() {
                message["tool_calls"] = Value::Array(tool_calls);
            }
            messages.push(message);
        } else {
            messages.push(json!({
                "role": "user",
                "content": if has_image { Value::Array(openai_parts) } else { Value::String(text) }
            }));
        }
    }
    let mut out = json!({ "model": model, "messages": messages });
    if let Some(config) = req.get("generationConfig") {
        if let Some(temperature) = config.get("temperature") {
            out["temperature"] = temperature.clone();
        }
        if let Some(top_p) = config.get("topP") {
            out["top_p"] = top_p.clone();
        }
        if let Some(max_tokens) = config.get("maxOutputTokens").and_then(Value::as_u64) {
            out["max_tokens"] = json!(max_tokens);
        }
        if let Some(stops) = config.get("stopSequences") {
            out["stop"] = stops.clone();
        }
    }
    if let Some(tools) = req.get("tools").and_then(Value::as_array) {
        let mut converted = Vec::new();
        for tool in tools {
            for declaration in tool
                .get("functionDeclarations")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
            {
                let Some(name) = declaration.get("name").and_then(Value::as_str) else {
                    continue;
                };
                converted.push(json!({
                    "type": "function",
                    "function": {
                        "name": name,
                        "description": declaration.get("description").cloned().unwrap_or(json!("")),
                        "parameters": declaration.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
                    }
                }));
            }
        }
        if !converted.is_empty() {
            out["tools"] = Value::Array(converted);
        }
    }
    Ok(out)
}

/// Convert an OpenAI Chat Completion to a Gemini generateContent response.
pub fn chat_to_gemini_response(resp: &Value, model: &str) -> Result<Value, GatewayError> {
    let choice = resp
        .get("choices")
        .and_then(|choices| choices.get(0))
        .cloned()
        .unwrap_or(Value::Null);
    let message = choice.get("message").cloned().unwrap_or(Value::Null);
    let mut parts = Vec::new();
    let text = extract_text(message.get("content").unwrap_or(&Value::Null));
    if !text.is_empty() {
        parts.push(json!({ "text": text }));
    }
    for call in message
        .get("tool_calls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let function = call.get("function").cloned().unwrap_or(Value::Null);
        parts.push(json!({
            "functionCall": {
                "name": function.get("name").and_then(Value::as_str).unwrap_or(""),
                "args": parse_arguments(function.get("arguments").unwrap_or(&Value::Null))
            }
        }));
    }
    if parts.is_empty() {
        parts.push(json!({ "text": "" }));
    }
    let finish_reason = match choice.get("finish_reason").and_then(Value::as_str) {
        Some("length") => "MAX_TOKENS",
        Some("content_filter") => "SAFETY",
        _ => "STOP",
    };
    let usage = usage_from_openai(resp).unwrap_or_default();
    Ok(json!({
        "candidates": [{
            "content": { "role": "model", "parts": parts },
            "finishReason": finish_reason,
            "index": 0
        }],
        "usageMetadata": {
            "promptTokenCount": usage.prompt_tokens,
            "candidatesTokenCount": usage.completion_tokens,
            "totalTokenCount": usage.total()
        },
        "modelVersion": model
    }))
}

/// Convert an OpenAI Responses request to an OpenAI Chat Completions request.
pub fn responses_to_chat_request(req: &Value) -> Result<Value, GatewayError> {
    let model = req
        .get("model")
        .and_then(Value::as_str)
        .filter(|model| !model.is_empty())
        .ok_or_else(|| bad_request("missing model"))?;
    let mut messages = Vec::new();
    if let Some(instructions) = req.get("instructions").and_then(Value::as_str)
        && !instructions.is_empty()
    {
        messages.push(json!({ "role": "system", "content": instructions }));
    }
    match req.get("input") {
        Some(Value::String(text)) => {
            messages.push(json!({ "role": "user", "content": text }));
        }
        Some(Value::Array(items)) => {
            for item in items {
                let item_type = item.get("type").and_then(Value::as_str);
                match item_type {
                    Some("function_call") => {
                        messages.push(json!({
                            "role": "assistant",
                            "content": Value::Null,
                            "tool_calls": [{
                                "id": item.get("call_id").and_then(Value::as_str).unwrap_or(""),
                                "type": "function",
                                "function": {
                                    "name": item.get("name").and_then(Value::as_str).unwrap_or(""),
                                    "arguments": item.get("arguments").and_then(Value::as_str).unwrap_or("{}")
                                }
                            }]
                        }));
                    }
                    Some("function_call_output") => {
                        messages.push(json!({
                            "role": "tool",
                            "tool_call_id": item.get("call_id").and_then(Value::as_str).unwrap_or(""),
                            "content": item.get("output").and_then(Value::as_str).unwrap_or("")
                        }));
                    }
                    _ => {
                        let role = item.get("role").and_then(Value::as_str).unwrap_or("user");
                        let content = item.get("content").cloned().unwrap_or(Value::Null);
                        let text = extract_text(&content);
                        messages.push(json!({ "role": role, "content": text }));
                    }
                }
            }
        }
        _ => {}
    }
    let mut out = json!({ "model": model, "messages": messages });
    if let Some(max_tokens) = req.get("max_output_tokens").and_then(Value::as_u64) {
        out["max_tokens"] = json!(max_tokens);
    }
    for key in ["temperature", "top_p"] {
        if let Some(value) = req.get(key) {
            out[key] = value.clone();
        }
    }
    if let Some(stream) = req.get("stream").and_then(Value::as_bool) {
        out["stream"] = json!(stream);
    }
    if let Some(tools) = req.get("tools").and_then(Value::as_array) {
        let mut converted = Vec::new();
        for tool in tools {
            if tool.get("type").and_then(Value::as_str) != Some("function") {
                continue;
            }
            let Some(name) = tool.get("name").and_then(Value::as_str) else {
                continue;
            };
            converted.push(json!({
                "type": "function",
                "function": {
                    "name": name,
                    "description": tool.get("description").cloned().unwrap_or(json!("")),
                    "parameters": tool.get("parameters").cloned().unwrap_or_else(|| json!({"type": "object", "properties": {}}))
                }
            }));
        }
        if !converted.is_empty() {
            out["tools"] = Value::Array(converted);
        }
    }
    Ok(out)
}

/// Convert an OpenAI Chat Completion to an OpenAI Responses response object.
pub fn chat_to_responses_response(resp: &Value, model: &str) -> Result<Value, GatewayError> {
    let choice = resp
        .get("choices")
        .and_then(|choices| choices.get(0))
        .cloned()
        .unwrap_or(Value::Null);
    let message = choice.get("message").cloned().unwrap_or(Value::Null);
    let text = extract_text(message.get("content").unwrap_or(&Value::Null));
    let mut output = Vec::new();
    if !text.is_empty() || message.get("tool_calls").is_none() {
        output.push(json!({
            "id": format!("msg_{}", Uuid::new_v4().simple()),
            "type": "message",
            "status": "completed",
            "role": "assistant",
            "content": [{
                "type": "output_text",
                "text": text,
                "annotations": []
            }]
        }));
    }
    for call in message
        .get("tool_calls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let function = call.get("function").cloned().unwrap_or(Value::Null);
        output.push(json!({
            "id": format!("fc_{}", Uuid::new_v4().simple()),
            "type": "function_call",
            "status": "completed",
            "call_id": call.get("id").and_then(Value::as_str).unwrap_or(""),
            "name": function.get("name").and_then(Value::as_str).unwrap_or(""),
            "arguments": function.get("arguments").and_then(Value::as_str).unwrap_or("{}")
        }));
    }
    let usage = usage_from_openai(resp).unwrap_or_default();
    Ok(json!({
        "id": format!("resp_{}", Uuid::new_v4().simple()),
        "object": "response",
        "created_at": now_unix_secs(),
        "status": "completed",
        "model": model,
        "output": output,
        "output_text": text,
        "usage": {
            "input_tokens": usage.prompt_tokens,
            "input_tokens_details": {
                "cached_tokens": usage.cache_read_tokens,
                "cache_write_tokens": usage.cache_write_tokens
            },
            "output_tokens": usage.completion_tokens,
            "output_tokens_details": { "reasoning_tokens": 0 },
            "total_tokens": usage.total()
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openai_chat_to_anthropic_maps_system_messages_tools_and_stop() {
        let req = json!({
            "model": "claude-x",
            "max_tokens": 256,
            "stream": true,
            "stop": "END",
            "messages": [
                {"role": "system", "content": "be brief"},
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": "hello", "tool_calls": [{"id": "call_1", "type": "function", "function": {"name": "lookup", "arguments": "{\"q\":1}"}}]},
                {"role": "tool", "tool_call_id": "call_1", "content": "result"}
            ],
            "tools": [{"type": "function", "function": {"name": "lookup", "description": "d", "parameters": {"type": "object"}}}],
            "tool_choice": "auto"
        });
        let out = openai_chat_to_anthropic(&req).expect("convert");
        assert_eq!(out["model"], "claude-x");
        assert_eq!(out["max_tokens"], 256);
        assert_eq!(out["system"], "be brief");
        assert_eq!(out["stream"], true);
        assert_eq!(out["stop_sequences"], json!(["END"]));
        assert_eq!(out["messages"].as_array().map(Vec::len), Some(3));
        assert_eq!(out["messages"][1]["content"][1]["type"], "tool_use");
        assert_eq!(out["messages"][1]["content"][1]["input"], json!({"q": 1}));
        assert_eq!(out["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(out["tools"][0]["name"], "lookup");
        assert_eq!(out["tool_choice"]["type"], "auto");
    }

    #[test]
    fn anthropic_response_maps_back_to_openai() {
        let resp = json!({
            "id": "msg_1",
            "content": [
                {"type": "text", "text": "hello "},
                {"type": "tool_use", "id": "tu_1", "name": "lookup", "input": {"q": 2}}
            ],
            "stop_reason": "tool_use",
            "usage": {"input_tokens": 11, "output_tokens": 7}
        });
        let out = anthropic_to_openai_response(&resp, "claude-x").expect("convert");
        assert_eq!(out["choices"][0]["message"]["content"], "hello ");
        assert_eq!(out["choices"][0]["finish_reason"], "tool_calls");
        assert_eq!(
            out["choices"][0]["message"]["tool_calls"][0]["function"]["name"],
            "lookup"
        );
        assert_eq!(out["usage"]["prompt_tokens"], 11);
        assert_eq!(out["usage"]["completion_tokens"], 7);
        assert_eq!(out["usage"]["total_tokens"], 18);
    }

    #[test]
    fn anthropic_request_maps_to_openai_chat() {
        let req = json!({
            "model": "claude-x",
            "max_tokens": 100,
            "system": [{"type": "text", "text": "sys"}],
            "messages": [
                {"role": "user", "content": "hi"},
                {"role": "assistant", "content": [{"type": "text", "text": "calling"}, {"type": "tool_use", "id": "t1", "name": "f", "input": {"a": 1}}]},
                {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}, {"type": "text", "text": "next"}]}
            ],
            "tools": [{"name": "f", "description": "d", "input_schema": {"type": "object"}}]
        });
        let out = anthropic_to_openai_chat_request(&req).expect("convert");
        assert_eq!(out["model"], "claude-x");
        let messages = out["messages"].as_array().expect("messages");
        assert_eq!(messages[0]["role"], "system");
        assert_eq!(messages[1]["content"], "hi");
        assert_eq!(messages[2]["tool_calls"][0]["function"]["name"], "f");
        assert!(
            messages
                .iter()
                .any(|m| m["role"] == "tool" && m["tool_call_id"] == "t1")
        );
        assert_eq!(out["tools"][0]["function"]["name"], "f");
    }

    #[test]
    fn openai_to_gemini_and_back_round_trips_text_and_usage() {
        let req = json!({
            "model": "gemini-x",
            "messages": [
                {"role": "system", "content": "sys"},
                {"role": "user", "content": "hello"}
            ],
            "temperature": 0.2,
            "max_tokens": 64,
            "stop": ["END"]
        });
        let gemini = openai_chat_to_gemini(&req, None).expect("to gemini");
        assert_eq!(gemini["systemInstruction"]["parts"][0]["text"], "sys");
        assert_eq!(gemini["contents"][0]["role"], "user");
        assert_eq!(gemini["contents"][0]["parts"][0]["text"], "hello");
        assert_eq!(gemini["generationConfig"]["maxOutputTokens"], 64);
        assert_eq!(gemini["generationConfig"]["stopSequences"], json!(["END"]));

        let resp = json!({
            "candidates": [{"content": {"role": "model", "parts": [{"text": "world"}]}, "finishReason": "STOP"}],
            "usageMetadata": {"promptTokenCount": 5, "candidatesTokenCount": 3, "totalTokenCount": 8}
        });
        let openai = gemini_to_openai_response(&resp, "gemini-x").expect("to openai");
        assert_eq!(openai["choices"][0]["message"]["content"], "world");
        assert_eq!(openai["choices"][0]["finish_reason"], "stop");
        assert_eq!(openai["usage"]["total_tokens"], 8);
    }

    #[test]
    fn gemini_request_and_chat_response_convert() {
        let req = json!({
            "contents": [{"role": "user", "parts": [{"text": "hi"}]}],
            "generationConfig": {"temperature": 0.5, "maxOutputTokens": 32},
            "systemInstruction": {"parts": [{"text": "sys"}]}
        });
        let chat = gemini_to_chat_request(&req, "gemini-x").expect("to chat");
        assert_eq!(chat["model"], "gemini-x");
        assert_eq!(chat["messages"][0]["role"], "system");
        assert_eq!(chat["messages"][1]["content"], "hi");
        assert_eq!(chat["max_tokens"], 32);

        let resp = json!({
            "choices": [{"message": {"role": "assistant", "content": "yo"}, "finish_reason": "length"}],
            "usage": {"prompt_tokens": 4, "completion_tokens": 2, "total_tokens": 6}
        });
        let gemini = chat_to_gemini_response(&resp, "gemini-x").expect("to gemini");
        assert_eq!(gemini["candidates"][0]["content"]["parts"][0]["text"], "yo");
        assert_eq!(gemini["candidates"][0]["finishReason"], "MAX_TOKENS");
        assert_eq!(gemini["usageMetadata"]["totalTokenCount"], 6);
    }

    #[test]
    fn responses_request_and_chat_response_convert() {
        let req = json!({
            "model": "gpt-x",
            "instructions": "be terse",
            "input": [{"role": "user", "content": [{"type": "input_text", "text": "hi"}]}],
            "max_output_tokens": 48,
            "stream": true
        });
        let chat = responses_to_chat_request(&req).expect("to chat");
        assert_eq!(chat["model"], "gpt-x");
        assert_eq!(chat["max_tokens"], 48);
        assert_eq!(chat["stream"], true);
        assert_eq!(chat["messages"][0]["role"], "system");
        assert_eq!(chat["messages"][1]["content"], "hi");

        let resp = json!({
            "choices": [{"message": {"role": "assistant", "content": "hello"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 9, "completion_tokens": 4, "total_tokens": 13}
        });
        let responses = chat_to_responses_response(&resp, "gpt-x").expect("to responses");
        assert_eq!(responses["object"], "response");
        assert_eq!(responses["output_text"], "hello");
        assert_eq!(responses["output"][0]["content"][0]["type"], "output_text");
        assert_eq!(responses["usage"]["total_tokens"], 13);
    }
}
