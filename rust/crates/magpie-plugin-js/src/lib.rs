//! Single-file moejs middleware engine (Phase 2).
//!
//! Single-file plugins (onRequest / onEvent / onResponse) run in an embedded
//! rquickjs engine by default. When loading or execution detects an unsupported
//! Intl / ES / built-in API feature, the plugin is routed to magpie-plugin-bun
//! and the fallback verdict is cached under <config_dir>/plugin-host/.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use magpie_storage::write_atomic;
use rquickjs::{Context, Runtime};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Execution engine chosen for a single-file plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsEngine {
    /// Embedded QuickJS (rquickjs) without CLDR tables.
    QuickJs,
    /// Bun host fallback for plugins that need full Bun/Intl support.
    BunFallback,
}

impl JsEngine {
    /// Choose the engine for a plugin load.
    ///
    /// fallback is the cached verdict from a previous rquickjs
    /// incompatibility detection.
    pub fn select(fallback: bool) -> Self {
        if fallback {
            Self::BunFallback
        } else {
            Self::QuickJs
        }
    }
}

/// Errors raised while loading or running a single-file JS middleware.
#[derive(Debug, thiserror::Error)]
pub enum JsError {
    /// QuickJS reported a runtime error.
    #[error("quickjs runtime error: {0}")]
    Runtime(String),
    /// QuickJS reported a syntax error.
    #[error("quickjs syntax error: {0}")]
    Syntax(String),
    /// The script needs a feature rquickjs does not provide; fall back to Bun.
    #[error("unsupported js feature for rquickjs: {0}")]
    Unsupported(String),
    /// JSON serialization or parsing failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Persisting the fallback cache failed.
    #[error("fallback cache I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl JsError {
    /// Whether this error means the plugin should run on the Bun fallback.
    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::Unsupported(_))
    }
}

/// Cached fallback verdict for one single-file plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FallbackVerdict {
    /// Always true for stored verdicts (kept explicit for readability).
    pub fallback: bool,
    /// Why rquickjs could not run the plugin.
    pub reason: String,
    /// When the verdict was recorded (unix milliseconds).
    pub at_unix_ms: u64,
}

/// Persistent cache of rquickjs -> bun fallback verdicts.
#[derive(Debug, Clone)]
pub struct FallbackCache {
    path: PathBuf,
}

impl FallbackCache {
    /// Open (or create lazily) the cache at <config_dir>/plugin-host/js-fallback.json.
    pub fn new(config_dir: &Path) -> Self {
        Self {
            path: config_dir.join("plugin-host").join("js-fallback.json"),
        }
    }

    /// Cache file path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load_all(&self) -> BTreeMap<String, FallbackVerdict> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    fn save_all(&self, entries: &BTreeMap<String, FallbackVerdict>) -> Result<(), JsError> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let bytes = serde_json::to_vec_pretty(entries)?;
        write_atomic(&self.path, &bytes)?;
        Ok(())
    }

    /// Read a cached verdict.
    pub fn get(&self, plugin_id: &str) -> Option<FallbackVerdict> {
        self.load_all().remove(plugin_id)
    }

    /// Whether this plugin is known to need the Bun fallback.
    pub fn is_fallback(&self, plugin_id: &str) -> bool {
        self.load_all()
            .get(plugin_id)
            .is_some_and(|verdict| verdict.fallback)
    }

    /// Persist a fallback verdict.
    pub fn mark_fallback(&self, plugin_id: &str, reason: &str) -> Result<(), JsError> {
        let mut entries = self.load_all();
        entries.insert(
            plugin_id.to_string(),
            FallbackVerdict {
                fallback: true,
                reason: reason.to_string(),
                at_unix_ms: SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|duration| duration.as_millis() as u64)
                    .unwrap_or(0),
            },
        );
        self.save_all(&entries)
    }

    /// Remove a cached verdict (e.g. after upgrading rquickjs).
    pub fn clear(&self, plugin_id: &str) -> Result<(), JsError> {
        let mut entries = self.load_all();
        if entries.remove(plugin_id).is_some() {
            self.save_all(&entries)?;
        }
        Ok(())
    }
}

/// Select the engine for a plugin using its cached fallback verdict.
pub fn select_engine(cache: &FallbackCache, plugin_id: &str) -> JsEngine {
    JsEngine::select(cache.is_fallback(plugin_id))
}

const CALL_WRAPPER: &str = r#"(function () {
  try {
    var ctx = JSON.parse(__magpie_ctx);
    var input = JSON.parse(__magpie_input);
    var fn = globalThis[__magpie_hook];
    if (typeof fn !== 'function') return JSON.stringify({ "__magpie_missing": true });
    var out = fn(ctx, input);
    if (out && typeof out.then === 'function') {
      return JSON.stringify({ "__magpie_unsupported": "async/Promise result" });
    }
    if (out === undefined || out === null) {
      return JSON.stringify({ "__magpie_unchanged": true });
    }
    return JSON.stringify({ "__magpie_ok": true, "value": out });
  } catch (e) {
    var msg = (e && (e.message || String(e))) || 'error';
    var name = (e && e.name) || 'Error';
    return JSON.stringify({ "__magpie_error": name + ': ' + msg });
  }
})()"#;

/// An embedded QuickJS middleware instance for one single-file plugin.
pub struct JsMiddleware {
    source: String,
    _runtime: Runtime,
    context: Context,
}

impl std::fmt::Debug for JsMiddleware {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("JsMiddleware")
            .field("source_len", &self.source.len())
            .finish()
    }
}

impl JsMiddleware {
    /// Compile and load one single-file plugin source.
    pub fn load(source: &str) -> Result<Self, JsError> {
        let runtime = Runtime::new().map_err(|error| JsError::Runtime(error.to_string()))?;
        let context =
            Context::full(&runtime).map_err(|error| JsError::Runtime(error.to_string()))?;
        let load_result: Result<(), JsError> = context.with(|ctx| {
            ctx.eval::<(), _>(source.as_bytes()).map_err(|error| {
                let text = error.to_string();
                if looks_unsupported(&text) || source_uses_unsupported(&text, source) {
                    JsError::Unsupported(text)
                } else {
                    JsError::Syntax(text)
                }
            })
        });
        load_result?;
        Ok(Self {
            source: source.to_string(),
            _runtime: runtime,
            context,
        })
    }

    /// Original source text.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Whether the script defines the named hook function.
    pub fn has_hook(&self, hook: &str) -> bool {
        if !matches!(hook, "onRequest" | "onResponse" | "onEvent") {
            return false;
        }
        let script = format!("typeof globalThis.{hook} === 'function'");
        self.context
            .with(|ctx| ctx.eval::<bool, _>(script.as_bytes()).unwrap_or(false))
    }

    /// Call onRequest(context, body); None means unchanged or hook absent.
    pub fn call_on_request(
        &mut self,
        context: &Value,
        body: &Value,
    ) -> Result<Option<Value>, JsError> {
        self.call_hook("onRequest", context, body)
    }

    /// Call onResponse(context, reply); None means unchanged or hook absent.
    pub fn call_on_response(
        &mut self,
        context: &Value,
        reply: &Value,
    ) -> Result<Option<Value>, JsError> {
        self.call_hook("onResponse", context, reply)
    }

    /// Call onEvent(event, context); None means unchanged or hook absent.
    pub fn call_on_event(
        &mut self,
        event: &Value,
        context: &Value,
    ) -> Result<Option<Value>, JsError> {
        self.call_hook("onEvent", event, context)
    }

    fn call_hook(
        &mut self,
        hook: &str,
        first: &Value,
        second: &Value,
    ) -> Result<Option<Value>, JsError> {
        if !matches!(hook, "onRequest" | "onResponse" | "onEvent") {
            return Err(JsError::Runtime(format!("unknown hook {hook}")));
        }
        let ctx_json = serde_json::to_string(first)?;
        let input_json = serde_json::to_string(second)?;
        let outcome = self.context.with(|ctx| -> Result<String, JsError> {
            let globals = ctx.globals();
            globals
                .set("__magpie_hook", hook.to_string())
                .map_err(|error| JsError::Runtime(error.to_string()))?;
            globals
                .set("__magpie_ctx", ctx_json.clone())
                .map_err(|error| JsError::Runtime(error.to_string()))?;
            globals
                .set("__magpie_input", input_json.clone())
                .map_err(|error| JsError::Runtime(error.to_string()))?;
            ctx.eval::<String, _>(CALL_WRAPPER.as_bytes())
                .map_err(|error| JsError::Runtime(error.to_string()))
        });
        let text = match outcome {
            Ok(text) => text,
            Err(error) if error.is_unsupported() => return Err(error),
            Err(JsError::Runtime(text)) => {
                if looks_unsupported(&text) {
                    return Err(JsError::Unsupported(text));
                }
                return Err(JsError::Runtime(text));
            }
            Err(other) => return Err(other),
        };
        let parsed: Value = serde_json::from_str(&text)?;
        if parsed.get("__magpie_missing").is_some() || parsed.get("__magpie_unchanged").is_some() {
            return Ok(None);
        }
        if let Some(reason) = parsed.get("__magpie_unsupported").and_then(Value::as_str) {
            return Err(JsError::Unsupported(reason.to_string()));
        }
        if let Some(message) = parsed.get("__magpie_error").and_then(Value::as_str) {
            if looks_unsupported(message) {
                return Err(JsError::Unsupported(message.to_string()));
            }
            return Err(JsError::Runtime(message.to_string()));
        }
        if parsed.get("__magpie_ok").and_then(Value::as_bool) == Some(true) {
            return Ok(Some(parsed.get("value").cloned().unwrap_or(Value::Null)));
        }
        Ok(Some(parsed))
    }
}

fn looks_unsupported(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    [
        "intl",
        "is not defined",
        "not a function",
        "not a constructor",
        "cannot find module",
        "require",
        "bun is not",
        "buffer is not",
        "process is not",
        "async/promise",
        "not supported",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

fn source_uses_unsupported(error_text: &str, source: &str) -> bool {
    let lower_source = source.to_ascii_lowercase();
    (lower_source.contains("intl.") || lower_source.contains("new intl"))
        && looks_unsupported(error_text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selects_quickjs_until_fallback_is_cached() {
        assert_eq!(JsEngine::select(false), JsEngine::QuickJs);
        assert_eq!(JsEngine::select(true), JsEngine::BunFallback);
    }

    #[test]
    fn runs_request_response_and_event_hooks() {
        let source = r#"
            function onRequest(context, body) {
                return { body: body, model: context.model, seen: true };
            }
            function onResponse(context, reply) {
                return { reply: reply, status: context.status };
            }
            function onEvent(event, context) {
                return { event: event, id: context.id };
            }
        "#;
        let mut middleware = JsMiddleware::load(source).expect("load");
        assert!(middleware.has_hook("onRequest"));
        assert!(middleware.has_hook("onResponse"));
        assert!(middleware.has_hook("onEvent"));
        assert!(!middleware.has_hook("onBogus"));

        let request = middleware
            .call_on_request(&json!({"model": "gpt-test"}), &json!({"input": "hi"}))
            .expect("onRequest")
            .expect("changed");
        assert_eq!(request["model"], "gpt-test");
        assert_eq!(request["body"]["input"], "hi");

        let response = middleware
            .call_on_response(&json!({"status": 200}), &json!({"ok": true}))
            .expect("onResponse")
            .expect("changed");
        assert_eq!(response["status"], 200);

        let event = middleware
            .call_on_event(&json!({"type": "usage"}), &json!({"id": 7}))
            .expect("onEvent")
            .expect("changed");
        assert_eq!(event["event"]["type"], "usage");
    }

    #[test]
    fn missing_or_unchanged_hooks_return_none() {
        let mut middleware =
            JsMiddleware::load("function onRequest() { return undefined; }").expect("load");
        assert!(
            middleware
                .call_on_request(&json!({}), &json!({}))
                .expect("call")
                .is_none()
        );
        let mut empty = JsMiddleware::load("const x = 1;").expect("load");
        assert!(!empty.has_hook("onRequest"));
        assert!(
            empty
                .call_on_request(&json!({}), &json!({}))
                .expect("call")
                .is_none()
        );
    }

    #[test]
    fn intl_and_async_detect_fallback() {
        let mut intl = JsMiddleware::load(
            "function onRequest(ctx, body) { return { t: new Intl.DateTimeFormat('en').format(new Date()) }; }",
        )
        .expect("load");
        let error = intl
            .call_on_request(&json!({}), &json!({}))
            .expect_err("Intl must fall back");
        assert!(error.is_unsupported(), "unexpected error: {error}");

        let mut asynchronous = JsMiddleware::load(
            "function onRequest(ctx, body) { return Promise.resolve({ ok: true }); }",
        )
        .expect("load");
        let error = asynchronous
            .call_on_request(&json!({}), &json!({}))
            .expect_err("Promise must fall back");
        assert!(error.is_unsupported(), "unexpected error: {error}");
    }

    #[test]
    fn syntax_errors_are_reported() {
        let error = JsMiddleware::load("function onRequest( {").expect_err("syntax");
        assert!(matches!(error, JsError::Syntax(_)), "unexpected: {error}");
    }

    #[test]
    fn fallback_verdicts_persist_across_reloads() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = FallbackCache::new(dir.path());
        assert_eq!(select_engine(&cache, "plugin-a"), JsEngine::QuickJs);
        cache
            .mark_fallback("plugin-a", "ReferenceError: Intl is not defined")
            .expect("mark");
        assert!(cache.is_fallback("plugin-a"));
        let verdict = cache.get("plugin-a").expect("verdict");
        assert!(verdict.fallback);
        assert!(verdict.reason.contains("Intl"));

        let reloaded = FallbackCache::new(dir.path());
        assert_eq!(select_engine(&reloaded, "plugin-a"), JsEngine::BunFallback);
        assert_eq!(select_engine(&reloaded, "plugin-b"), JsEngine::QuickJs);
        reloaded.clear("plugin-a").expect("clear");
        assert_eq!(select_engine(&reloaded, "plugin-a"), JsEngine::QuickJs);
    }
}
