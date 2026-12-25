//! Token usage extraction across the three upstream wire formats and the
//! OpenAI `stream_options.include_usage` injection.

use serde_json::{Value, json};

/// Normalized token usage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TokenUsage {
    /// Prompt/input tokens.
    pub prompt_tokens: u64,
    /// Completion/output tokens.
    pub completion_tokens: u64,
    /// Cached input tokens read.
    pub cache_read_tokens: u64,
    /// Cached input tokens written.
    pub cache_write_tokens: u64,
    /// Total tokens (upstream value when present).
    pub total_tokens: u64,
}

impl TokenUsage {
    /// Total tokens, falling back to prompt + completion when the upstream
    /// omitted `total_tokens`.
    pub fn total(&self) -> u64 {
        if self.total_tokens > 0 {
            self.total_tokens
        } else {
            self.prompt_tokens
                + self.completion_tokens
                + self.cache_read_tokens
                + self.cache_write_tokens
        }
    }

    /// Merge newer fields into `self` (non-zero values win).
    pub fn merge(&mut self, other: TokenUsage) {
        if other.prompt_tokens > 0 {
            self.prompt_tokens = other.prompt_tokens;
        }
        if other.completion_tokens > 0 {
            self.completion_tokens = other.completion_tokens;
        }
        if other.cache_read_tokens > 0 {
            self.cache_read_tokens = other.cache_read_tokens;
        }
        if other.cache_write_tokens > 0 {
            self.cache_write_tokens = other.cache_write_tokens;
        }
        if other.total_tokens > 0 {
            self.total_tokens = other.total_tokens;
        }
    }
}

fn as_u64(value: Option<&Value>) -> u64 {
    value.and_then(Value::as_u64).unwrap_or(0)
}

/// Extract usage from an OpenAI Chat/Responses response or stream chunk.
pub fn usage_from_openai(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usage")?;
    if !usage.is_object() {
        return None;
    }
    let prompt = as_u64(usage.get("prompt_tokens")).max(as_u64(usage.get("input_tokens")));
    let completion = as_u64(usage.get("completion_tokens")).max(as_u64(usage.get("output_tokens")));
    let cached = as_u64(
        usage
            .get("prompt_tokens_details")
            .and_then(|details| details.get("cached_tokens")),
    )
    .max(as_u64(
        usage
            .get("input_tokens_details")
            .and_then(|details| details.get("cached_tokens")),
    ));
    let total = as_u64(usage.get("total_tokens"));
    if prompt == 0 && completion == 0 && total == 0 {
        return None;
    }
    Some(TokenUsage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        cache_read_tokens: cached,
        cache_write_tokens: 0,
        total_tokens: total,
    })
}

/// Extract usage from an Anthropic Messages response or SSE event.
pub fn usage_from_anthropic(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usage").or_else(|| {
        value
            .get("message")
            .and_then(|message| message.get("usage"))
    })?;
    if !usage.is_object() {
        return None;
    }
    let prompt = as_u64(usage.get("input_tokens"));
    let completion = as_u64(usage.get("output_tokens"));
    let cache_read = as_u64(usage.get("cache_read_input_tokens"));
    let cache_write = as_u64(usage.get("cache_creation_input_tokens"));
    if prompt == 0 && completion == 0 && cache_read == 0 && cache_write == 0 {
        return None;
    }
    Some(TokenUsage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        cache_read_tokens: cache_read,
        cache_write_tokens: cache_write,
        total_tokens: 0,
    })
}

/// Extract usage from a Gemini generateContent response or stream chunk.
pub fn usage_from_gemini(value: &Value) -> Option<TokenUsage> {
    let usage = value.get("usageMetadata")?;
    if !usage.is_object() {
        return None;
    }
    let prompt = as_u64(usage.get("promptTokenCount"));
    let completion = as_u64(usage.get("candidatesTokenCount"));
    let total = as_u64(usage.get("totalTokenCount"));
    let cached = as_u64(usage.get("cachedContentTokenCount"));
    if prompt == 0 && completion == 0 && total == 0 {
        return None;
    }
    Some(TokenUsage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        cache_read_tokens: cached,
        cache_write_tokens: 0,
        total_tokens: total,
    })
}

/// Force `stream_options.include_usage = true` on a streaming OpenAI Chat
/// request so the upstream reports usage in its final chunk.
pub fn inject_stream_options(body: &mut Value) {
    let streaming = body.get("stream").and_then(Value::as_bool).unwrap_or(false);
    if !streaming {
        return;
    }
    let Some(object) = body.as_object_mut() else {
        return;
    };
    let entry = object.entry("stream_options").or_insert_with(|| json!({}));
    if !entry.is_object() {
        *entry = json!({});
    }
    if let Some(options) = entry.as_object_mut() {
        options.insert("include_usage".to_string(), Value::Bool(true));
    }
}

/// Rough prompt-token estimate used to pre-reserve quota before the upstream
/// reports real usage (4 characters per token).
pub fn estimate_tokens(body: &Value) -> u64 {
    let text = body.to_string();
    ((text.len() as u64) / 4).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_usage_from_all_protocols() {
        let openai = json!({"usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15, "prompt_tokens_details": {"cached_tokens": 3}}});
        let usage = usage_from_openai(&openai).expect("openai usage");
        assert_eq!(usage.prompt_tokens, 10);
        assert_eq!(usage.completion_tokens, 5);
        assert_eq!(usage.cache_read_tokens, 3);
        assert_eq!(usage.total(), 15);

        let anthropic = json!({"usage": {"input_tokens": 12, "output_tokens": 7, "cache_read_input_tokens": 2}});
        let usage = usage_from_anthropic(&anthropic).expect("anthropic usage");
        assert_eq!(usage.prompt_tokens, 12);
        assert_eq!(usage.completion_tokens, 7);
        assert_eq!(usage.cache_read_tokens, 2);
        assert_eq!(usage.total(), 21);

        let gemini = json!({"usageMetadata": {"promptTokenCount": 20, "candidatesTokenCount": 9, "totalTokenCount": 29}});
        let usage = usage_from_gemini(&gemini).expect("gemini usage");
        assert_eq!(usage.prompt_tokens, 20);
        assert_eq!(usage.completion_tokens, 9);
        assert_eq!(usage.total(), 29);
    }

    #[test]
    fn inject_stream_options_only_for_streaming() {
        let mut body = json!({"model": "m", "stream": true});
        inject_stream_options(&mut body);
        assert_eq!(body["stream_options"]["include_usage"], json!(true));

        let mut body = json!({"model": "m"});
        inject_stream_options(&mut body);
        assert!(body.get("stream_options").is_none());

        let mut body = json!({"model": "m", "stream": true, "stream_options": {"include_usage": false, "other": 1}});
        inject_stream_options(&mut body);
        assert_eq!(body["stream_options"]["include_usage"], json!(true));
        assert_eq!(body["stream_options"]["other"], json!(1));
    }

    #[test]
    fn merge_prefers_new_nonzero_fields() {
        let mut usage = TokenUsage {
            prompt_tokens: 10,
            completion_tokens: 0,
            ..TokenUsage::default()
        };
        usage.merge(TokenUsage {
            prompt_tokens: 0,
            completion_tokens: 5,
            total_tokens: 15,
            ..TokenUsage::default()
        });
        assert_eq!(usage.prompt_tokens, 10);
        assert_eq!(usage.completion_tokens, 5);
        assert_eq!(usage.total(), 15);
    }
}
