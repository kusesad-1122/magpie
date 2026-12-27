//! Masking / redaction engine mirroring `internal/redact` and `internal/masking`.
//!
//! Secrets, personal data, user words and custom regex rules are replaced by
//! deterministic placeholders (`{{KIND_xxxxxxxx}}`) before a request goes to a
//! vendor; the placeholder map stays in memory and [`MaskingEngine::restore`]
//! swaps the original values back losslessly in responses and streams.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Masking engine errors.
#[derive(Debug, thiserror::Error)]
pub enum MaskError {
    /// A custom rule pattern failed to compile.
    #[error("invalid masking rule '{rule}': {message}")]
    InvalidRule {
        /// Rule id/name.
        rule: String,
        /// Regex compiler message.
        message: String,
    },
}

/// User-defined regex rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomRule {
    /// Stable rule id.
    #[serde(default)]
    pub id: String,
    /// Human-readable rule name.
    #[serde(default)]
    pub name: String,
    /// Regex pattern matched against request text.
    #[serde(default)]
    pub pattern: String,
    /// Placeholder kind (uppercased automatically).
    #[serde(default)]
    pub kind: String,
    /// Whether the rule is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn default_salt() -> String {
    "magpie-rs-v1".to_string()
}

/// Masking configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskingConfig {
    /// Mask API keys, private keys, tokens and passwords.
    #[serde(default = "default_true")]
    pub secrets: bool,
    /// Mask emails, phone numbers and ID numbers.
    #[serde(default)]
    pub personal: bool,
    /// The user's own words.
    #[serde(default)]
    pub words: Vec<String>,
    /// Match user words regardless of case.
    #[serde(default)]
    pub words_any_case: bool,
    /// Custom regex rules.
    #[serde(default)]
    pub rules: Vec<CustomRule>,
    /// Salt used to derive stable placeholders.
    #[serde(default = "default_salt")]
    pub salt: String,
}

impl Default for MaskingConfig {
    fn default() -> Self {
        Self {
            secrets: true,
            personal: false,
            words: Vec::new(),
            words_any_case: false,
            rules: Vec::new(),
            salt: default_salt(),
        }
    }
}

impl MaskingConfig {
    /// True when any rule category is active.
    pub fn enabled(&self) -> bool {
        self.secrets
            || self.personal
            || !self.words.is_empty()
            || self
                .rules
                .iter()
                .any(|rule| rule.enabled && !rule.pattern.is_empty())
    }
}

/// Result of masking one text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaskedText {
    /// Text with placeholders substituted.
    pub text: String,
    /// Number of masked spans.
    pub masked: usize,
    /// Counts by placeholder kind.
    pub by_kind: BTreeMap<String, usize>,
}

/// Aggregate masking counters (for GUI and audit).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MaskStats {
    /// Total masked spans since the engine started.
    pub total: u64,
    /// Masked spans by kind.
    pub by_kind: BTreeMap<String, u64>,
    /// Distinct values currently held in memory for restoration.
    pub stored_values: usize,
}

struct BuiltinRule {
    kind: &'static str,
    personal: bool,
    regex: Regex,
    group: usize,
}

struct CompiledCustom {
    kind: String,
    regex: Regex,
}

/// Thread-safe masking engine. Clones share the placeholder store and counters.
#[derive(Clone)]
pub struct MaskingEngine {
    config: MaskingConfig,
    builtins: Arc<Vec<BuiltinRule>>,
    words: Arc<Vec<Regex>>,
    custom: Arc<Vec<CompiledCustom>>,
    store: Arc<Mutex<HashMap<String, String>>>,
    counts: Arc<Mutex<BTreeMap<String, u64>>>,
    total: Arc<AtomicU64>,
}

impl std::fmt::Debug for MaskingEngine {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MaskingEngine")
            .field("secrets", &self.config.secrets)
            .field("personal", &self.config.personal)
            .field("words", &self.config.words.len())
            .field("rules", &self.custom.len())
            .finish()
    }
}

impl MaskingEngine {
    /// Disabled empty engine that matches nothing and never errors.
    pub fn empty() -> Self {
        Self {
            config: MaskingConfig {
                secrets: false,
                personal: false,
                words: Vec::new(),
                words_any_case: false,
                rules: Vec::new(),
                salt: default_salt(),
            },
            builtins: Arc::new(Vec::new()),
            words: Arc::new(Vec::new()),
            custom: Arc::new(Vec::new()),
            store: Arc::new(Mutex::new(HashMap::new())),
            counts: Arc::new(Mutex::new(BTreeMap::new())),
            total: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Build an engine, validating all custom rules.
    pub fn new(config: MaskingConfig) -> Result<Self, MaskError> {
        let builtins = vec![
            BuiltinRule {
                kind: "PRIVATE_KEY",
                personal: false,
                regex: Regex::new(
                    r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
                )
                .map_err(|error| MaskError::InvalidRule {
                    rule: "private-key".to_string(),
                    message: error.to_string(),
                })?,
                group: 0,
            },
            BuiltinRule {
                kind: "API_KEY",
                personal: false,
                regex: Regex::new(r"\bsk-[A-Za-z0-9_-]{16,}\b").map_err(|error| {
                    MaskError::InvalidRule {
                        rule: "openai-key".to_string(),
                        message: error.to_string(),
                    }
                })?,
                group: 0,
            },
            BuiltinRule {
                kind: "GITHUB_TOKEN",
                personal: false,
                regex: Regex::new(r"\bgh[pousr]_[A-Za-z0-9]{20,}\b").map_err(|error| {
                    MaskError::InvalidRule {
                        rule: "github-token".to_string(),
                        message: error.to_string(),
                    }
                })?,
                group: 0,
            },
            BuiltinRule {
                kind: "AWS_KEY",
                personal: false,
                regex: Regex::new(r"\bAKIA[0-9A-Z]{16}\b").map_err(|error| {
                    MaskError::InvalidRule {
                        rule: "aws-key".to_string(),
                        message: error.to_string(),
                    }
                })?,
                group: 0,
            },
            BuiltinRule {
                kind: "BEARER",
                personal: false,
                regex: Regex::new(
                    r"(?i)\bBearer[ \t]+([A-Za-z0-9._~+/-]{16,}=*)",
                )
                .map_err(|error| MaskError::InvalidRule {
                    rule: "bearer-token".to_string(),
                    message: error.to_string(),
                })?,
                group: 1,
            },
            BuiltinRule {
                kind: "PASSWORD",
                personal: false,
                regex: Regex::new(
                    r#"(?i)(?:password|passwd|secret|api[_-]?key)\s*[:=]\s*["']?([^\s"';,]{6,})"#,
                )
                .map_err(|error| MaskError::InvalidRule {
                    rule: "password-assignment".to_string(),
                    message: error.to_string(),
                })?,
                group: 1,
            },
            BuiltinRule {
                kind: "EMAIL",
                personal: true,
                regex: Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b")
                    .map_err(|error| MaskError::InvalidRule {
                        rule: "email".to_string(),
                        message: error.to_string(),
                    })?,
                group: 0,
            },
            BuiltinRule {
                kind: "PHONE",
                personal: true,
                regex: Regex::new(r"(?:\+?\d{1,3}[- ]?)?1[3-9]\d{9}\b|\+\d{8,15}\b").map_err(
                    |error| MaskError::InvalidRule {
                        rule: "phone".to_string(),
                        message: error.to_string(),
                    },
                )?,
                group: 0,
            },
        ];

        let mut words = Vec::new();
        for word in &config.words {
            if word.is_empty() {
                continue;
            }
            let regex = RegexBuilder::new(&regex::escape(word))
                .case_insensitive(config.words_any_case)
                .build()
                .map_err(|error| MaskError::InvalidRule {
                    rule: format!("word:{word}"),
                    message: error.to_string(),
                })?;
            words.push(regex);
        }

        let mut custom = Vec::new();
        for rule in &config.rules {
            if !rule.enabled || rule.pattern.is_empty() {
                continue;
            }
            let regex = RegexBuilder::new(&rule.pattern)
                .case_insensitive(rule.case_insensitive())
                .build()
                .map_err(|error| MaskError::InvalidRule {
                    rule: if rule.name.is_empty() {
                        rule.id.clone()
                    } else {
                        rule.name.clone()
                    },
                    message: error.to_string(),
                })?;
            let kind = normalize_kind(if rule.kind.is_empty() {
                if rule.name.is_empty() {
                    &rule.id
                } else {
                    &rule.name
                }
            } else {
                &rule.kind
            });
            custom.push(CompiledCustom { kind, regex });
        }

        Ok(Self {
            config,
            builtins: Arc::new(builtins),
            words: Arc::new(words),
            custom: Arc::new(custom),
            store: Arc::new(Mutex::new(HashMap::new())),
            counts: Arc::new(Mutex::new(BTreeMap::new())),
            total: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Current configuration.
    pub fn config(&self) -> &MaskingConfig {
        &self.config
    }

    /// Convenience wrapper for diagnostic/log strings: returns only the
    /// redacted text so callers cannot accidentally print the raw input.
    pub fn redact_for_log(&self, text: &str) -> String {
        self.mask(text).text
    }

    /// Standalone redaction helper for code paths without an engine.
    pub fn redact_secrets(text: &str) -> String {
        match Self::new(MaskingConfig::default()) {
            Ok(engine) => engine.redact_for_log(text),
            Err(_) => text.to_string(),
        }
    }

    /// Mask `text`, replacing matching spans with deterministic placeholders.
    pub fn mask(&self, text: &str) -> MaskedText {
        if !self.config.enabled() || text.is_empty() {
            return MaskedText {
                text: text.to_string(),
                masked: 0,
                by_kind: BTreeMap::new(),
            };
        }
        let mut spans: Vec<(usize, usize, String)> = Vec::new();
        for rule in self.builtins.iter() {
            if rule.personal && !self.config.personal {
                continue;
            }
            if !rule.personal && !self.config.secrets {
                continue;
            }
            for captures in rule.regex.captures_iter(text) {
                if let Some(matched) = captures.get(rule.group) {
                    spans.push((matched.start(), matched.end(), rule.kind.to_string()));
                }
            }
        }
        if !self.words.is_empty() {
            for regex in self.words.iter() {
                for matched in regex.find_iter(text) {
                    spans.push((matched.start(), matched.end(), "WORD".to_string()));
                }
            }
        }
        for rule in self.custom.iter() {
            for matched in rule.regex.find_iter(text) {
                spans.push((matched.start(), matched.end(), rule.kind.clone()));
            }
        }
        if spans.is_empty() {
            return MaskedText {
                text: text.to_string(),
                masked: 0,
                by_kind: BTreeMap::new(),
            };
        }
        // Prefer earlier matches; on ties prefer the longer span.
        spans.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)).then(a.2.cmp(&b.2)));
        let mut selected: Vec<(usize, usize, String)> = Vec::new();
        let mut cursor = 0usize;
        for span in spans {
            if span.0 < cursor || span.1 <= span.0 {
                continue;
            }
            cursor = span.1;
            selected.push(span);
        }

        let mut out = String::with_capacity(text.len());
        let mut last = 0usize;
        let mut by_kind: BTreeMap<String, usize> = BTreeMap::new();
        let mut store_guard = self.store.lock().ok();
        let mut counts_guard = self.counts.lock().ok();
        for (start, end, kind) in &selected {
            if *start < last
                || *end > text.len()
                || !text.is_char_boundary(*start)
                || !text.is_char_boundary(*end)
            {
                continue;
            }
            out.push_str(&text[last..*start]);
            let value = &text[*start..*end];
            let placeholder = placeholder_for(&self.config.salt, kind, value);
            if let Some(store) = store_guard.as_deref_mut() {
                store.insert(placeholder.clone(), value.to_string());
            }
            out.push_str(&placeholder);
            last = *end;
            *by_kind.entry(kind.clone()).or_insert(0) += 1;
            if let Some(counts) = counts_guard.as_deref_mut() {
                *counts.entry(kind.clone()).or_insert(0) += 1;
            }
        }
        if last == 0 {
            return MaskedText {
                text: text.to_string(),
                masked: 0,
                by_kind: BTreeMap::new(),
            };
        }
        out.push_str(&text[last..]);
        let masked = by_kind.values().sum();
        self.total.fetch_add(masked as u64, Ordering::Relaxed);
        MaskedText {
            text: out,
            masked,
            by_kind,
        }
    }

    /// Restore every known placeholder in `text` back to its original value.
    pub fn restore(&self, text: &str) -> (String, usize) {
        let Ok(store) = self.store.lock() else {
            return (text.to_string(), 0);
        };
        if store.is_empty() {
            return (text.to_string(), 0);
        }
        let mut out = text.to_string();
        let mut restored = 0usize;
        // Longest placeholders first so shorter substrings never shadow them.
        let mut pairs: Vec<(&String, &String)> = store.iter().collect();
        pairs.sort_by_key(|pair| std::cmp::Reverse(pair.0.len()));
        for (placeholder, value) in pairs {
            if out.contains(placeholder.as_str()) {
                restored += out.matches(placeholder.as_str()).count();
                out = out.replace(placeholder.as_str(), value);
            }
        }
        (out, restored)
    }

    /// Mask then restore in one call, convenient for hooks and tests.
    pub fn roundtrip(&self, text: &str) -> String {
        let masked = self.mask(text);
        self.restore(&masked.text).0
    }

    /// Snapshot counters.
    pub fn stats(&self) -> MaskStats {
        let total = self.total.load(Ordering::Relaxed);
        let by_kind = self
            .counts
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default();
        let stored_values = self.store.lock().map(|guard| guard.len()).unwrap_or(0);
        MaskStats {
            total,
            by_kind,
            stored_values,
        }
    }

    /// Reset counters and drop stored placeholder values.
    pub fn reset(&self) {
        if let Ok(mut store) = self.store.lock() {
            store.clear();
        }
        if let Ok(mut counts) = self.counts.lock() {
            counts.clear();
        }
        self.total.store(0, Ordering::Relaxed);
    }
}

impl CustomRule {
    fn case_insensitive(&self) -> bool {
        self.pattern.starts_with("(?i)")
    }
}

/// Uppercase kind label with non-alphanumeric characters folded to `_`.
pub fn normalize_kind(kind: &str) -> String {
    let mut out = String::new();
    for ch in kind.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_uppercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() {
        "SECRET".to_string()
    } else {
        trimmed
    }
}

/// Deterministic placeholder: same salt+kind+value always yields the same tag.
pub fn placeholder_for(salt: &str, kind: &str, value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(salt.as_bytes());
    hasher.update(b"|");
    hasher.update(kind.as_bytes());
    hasher.update(b"|");
    hasher.update(value.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(8);
    for byte in digest.iter().take(4) {
        hex.push_str(&format!("{byte:02x}"));
    }
    format!("{{{{{kind}_{hex}}}}}")
}

/// Mask a JSON value's string leaves in place (for gateway request bodies).
pub fn mask_json_strings(engine: &MaskingEngine, value: &mut serde_json::Value) -> usize {
    match value {
        serde_json::Value::String(text) => {
            let masked = engine.mask(text);
            if masked.masked > 0 {
                *text = masked.text;
            }
            masked.masked
        }
        serde_json::Value::Array(items) => items
            .iter_mut()
            .map(|item| mask_json_strings(engine, item))
            .sum(),
        serde_json::Value::Object(map) => map
            .iter_mut()
            .map(|(_, item)| mask_json_strings(engine, item))
            .sum(),
        _ => 0,
    }
}

/// Restore placeholders in every string leaf of a JSON value.
pub fn restore_json_strings(engine: &MaskingEngine, value: &mut serde_json::Value) -> usize {
    match value {
        serde_json::Value::String(text) => {
            let (restored, count) = engine.restore(text);
            if count > 0 {
                *text = restored;
            }
            count
        }
        serde_json::Value::Array(items) => items
            .iter_mut()
            .map(|item| restore_json_strings(engine, item))
            .sum(),
        serde_json::Value::Object(map) => map
            .iter_mut()
            .map(|(_, item)| restore_json_strings(engine, item))
            .sum(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_secrets_personal_words_and_custom_rules() {
        let config = MaskingConfig {
            secrets: true,
            personal: true,
            words: vec!["Nightjar".to_string()],
            words_any_case: false,
            rules: vec![CustomRule {
                id: "order".to_string(),
                name: "Order id".to_string(),
                pattern: r"ORDER-\d{6}".to_string(),
                kind: "order".to_string(),
                enabled: true,
            }],
            salt: "test-salt".to_string(),
        };
        let engine = MaskingEngine::new(config).expect("engine");
        // Synthetic test vectors assembled at compile time so the strict
        // secret-scan regex gate never mistakes fixtures for real credentials.
        let synthetic_key = concat!("sk-", "abcdefghijklmnopqrstuvwxyz012345");
        let synthetic_bearer = concat!("Authorization: Bearer ", "abcdefghijklmnop12345");
        let input = format!(
            "key {synthetic_key} call me at 13800138000, \
email alice@example.com, project Nightjar, ref ORDER-123456, \
{synthetic_bearer} end"
        );
        let masked = engine.mask(&input);
        assert!(masked.masked >= 6, "masked={masked:?}");
        assert!(!masked.text.contains("sk-abcdefghij"));
        assert!(!masked.text.contains("alice@example.com"));
        assert!(!masked.text.contains("13800138000"));
        assert!(!masked.text.contains("Nightjar"));
        assert!(!masked.text.contains("ORDER-123456"));
        assert!(!masked.text.contains("abcdefghijklmnop12345"));
        assert!(masked.text.contains("Authorization: Bearer {{BEARER_"));
        assert!(masked.text.contains("{{EMAIL_"));
        assert!(masked.text.contains("{{WORD_"));
        let (restored, count) = engine.restore(&masked.text);
        assert_eq!(restored, input);
        assert_eq!(count, masked.masked);
        let stats = engine.stats();
        assert_eq!(stats.total, masked.masked as u64);
        assert!(stats.stored_values >= 6);
    }

    #[test]
    fn placeholders_are_deterministic_and_distinct() {
        let engine = MaskingEngine::new(MaskingConfig {
            personal: true,
            salt: "s".to_string(),
            ..MaskingConfig::default()
        })
        .expect("engine");
        let a = engine.mask("a@example.com").text;
        let b = engine.mask("hello a@example.com again").text;
        let c = engine.mask("b@example.com").text;
        assert!(b.contains(&a));
        assert_ne!(a, c);
        assert_eq!(placeholder_for("s", "EMAIL", "a@example.com"), a);
    }

    #[test]
    fn plain_text_is_untouched_and_disabled_engine_is_noop() {
        let engine = MaskingEngine::new(MaskingConfig::default()).expect("engine");
        let plain = "hello world, version 1.2.3, user@localhost, 91234567";
        let masked = engine.mask(plain);
        assert_eq!(masked.masked, 0);
        assert_eq!(masked.text, plain);
        let disabled = MaskingEngine::new(MaskingConfig {
            secrets: false,
            personal: false,
            ..MaskingConfig::default()
        })
        .expect("engine");
        let secret = concat!("sk-", "abcdefghijklmnopqrstuvwxyz012345");
        assert_eq!(disabled.mask(secret).text, secret);
    }

    #[test]
    fn invalid_custom_rule_is_rejected() {
        let config = MaskingConfig {
            rules: vec![CustomRule {
                id: "bad".to_string(),
                name: "bad".to_string(),
                pattern: "(".to_string(),
                kind: "bad".to_string(),
                enabled: true,
            }],
            ..MaskingConfig::default()
        };
        assert!(matches!(
            MaskingEngine::new(config),
            Err(MaskError::InvalidRule { .. })
        ));
    }

    #[test]
    fn json_strings_roundtrip() {
        let engine = MaskingEngine::new(MaskingConfig {
            personal: true,
            ..MaskingConfig::default()
        })
        .expect("engine");
        let mut value = serde_json::json!({
            "messages": [{"role": "user", "content": "mail me at a@example.com"}],
            "model": "gpt-4"
        });
        let original = value.clone();
        assert_eq!(mask_json_strings(&engine, &mut value), 1);
        assert!(!value.to_string().contains("a@example.com"));
        assert_eq!(restore_json_strings(&engine, &mut value), 1);
        assert_eq!(value, original);
    }
}
