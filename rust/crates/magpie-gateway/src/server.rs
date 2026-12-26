//! Axum gateway data plane: endpoints, auth, failover, circuit breaking,
//! quota settlement and zero-buffer SSE forwarding.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{ConnectInfo, Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use bytes::Bytes;
use futures::StreamExt;
use moka::sync::Cache;
use serde_json::{Value, json};
use tokio::time::sleep;
use uuid::Uuid;

use magpie_agent::masking::{
    CustomRule, MaskStats, MaskingConfig, MaskingEngine, mask_json_strings, restore_json_strings,
};
use magpie_core::{
    CALLER_KEYS_FILE, CallerKey, GatewayError, PROVIDERS_FILE, Provider, ProvidersConfig,
    SETTINGS_FILE, Settings, load_caller_keys, load_providers, load_settings,
};
use magpie_storage::{Database, UsageRecord};

use crate::WireProtocol;

use crate::auth::{AuthContext, AuthPolicy, Authorizer, extract_secret};
use crate::hooks::{
    GatewayHook, HookContext, HookDecision, HookEvent, NoopHook, NoopPluginRouter, PluginRouter,
    ProviderRequest,
};
use crate::ledger::{Ledger, QuotaGuard};
use crate::pool::{Account, AccountPool, BreakerConfig, CircuitBreaker, accounts_from_providers};
use crate::sse::{SseEvent, SseParser, encode_event};
use crate::stream_convert::{
    AnthropicToOpenAiStream, ChainedConverter, GeminiToOpenAiStream, OpenAiToAnthropicStream,
    OpenAiToGeminiStream, OpenAiToResponsesStream, ResponsesToOpenAiStream, SseConverter,
    encode_events,
};
use crate::translate::{
    anthropic_to_openai_chat_request, anthropic_to_openai_response, chat_to_gemini_response,
    chat_to_responses_response, gemini_to_chat_request, gemini_to_openai_response,
    openai_chat_to_anthropic, openai_chat_to_anthropic_response, openai_chat_to_gemini,
    responses_to_chat_request,
};
use crate::upstream::{UpstreamBytes, UpstreamClient, build_provider_request, response_stream};
use crate::usage::{
    TokenUsage, estimate_tokens, inject_stream_options, usage_from_anthropic, usage_from_gemini,
    usage_from_openai,
};

/// Fresh fallback engine when a custom regex rule fails to compile.
fn fallback_masker() -> MaskingEngine {
    MaskingEngine::new(MaskingConfig::default()).unwrap_or_else(|_| MaskingEngine::empty())
}

/// Current Unix time in milliseconds (for trace timestamps).
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Client-facing endpoint kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientEndpoint {
    /// `POST /v1/chat/completions`.
    Chat,
    /// `POST /v1/messages` (Anthropic Messages).
    Messages,
    /// `POST /v1/responses` (OpenAI Responses).
    Responses,
    /// `POST /v1beta/models/{model}:generateContent`.
    Gemini,
    /// `POST /v1beta/models/{model}:streamGenerateContent`.
    GeminiStream,
    /// `POST /v1/embeddings`.
    Embeddings,
}

impl ClientEndpoint {
    /// Short protocol label used in traces and logs (no secrets).
    pub fn label(self) -> &'static str {
        match self {
            Self::Chat => "chat",
            Self::Messages => "messages",
            Self::Responses => "responses",
            Self::Gemini => "gemini",
            Self::GeminiStream => "gemini-stream",
            Self::Embeddings => "embeddings",
        }
    }

    fn is_gemini(self) -> bool {
        matches!(self, Self::Gemini | Self::GeminiStream)
    }

    fn client_protocol(self) -> WireProtocol {
        match self {
            Self::Chat | Self::Embeddings => WireProtocol::OpenAiChat,
            Self::Messages => WireProtocol::AnthropicMessages,
            Self::Responses => WireProtocol::OpenAiResponses,
            Self::Gemini | Self::GeminiStream => WireProtocol::GeminiGenerateContent,
        }
    }

    fn protocol_order(self) -> Vec<WireProtocol> {
        match self {
            Self::Chat => vec![
                WireProtocol::OpenAiChat,
                WireProtocol::AnthropicMessages,
                WireProtocol::GeminiGenerateContent,
            ],
            Self::Messages => vec![
                WireProtocol::AnthropicMessages,
                WireProtocol::OpenAiChat,
                WireProtocol::GeminiGenerateContent,
            ],
            Self::Responses => vec![
                WireProtocol::OpenAiResponses,
                WireProtocol::OpenAiChat,
                WireProtocol::AnthropicMessages,
                WireProtocol::GeminiGenerateContent,
            ],
            // Go routes non-stream generateContent through OpenAI chat when the
            // provider has a chat base, while streaming uses native Gemini.
            Self::Gemini => vec![
                WireProtocol::OpenAiChat,
                WireProtocol::GeminiGenerateContent,
                WireProtocol::AnthropicMessages,
            ],
            Self::GeminiStream => vec![
                WireProtocol::GeminiGenerateContent,
                WireProtocol::OpenAiChat,
                WireProtocol::AnthropicMessages,
            ],
            Self::Embeddings => vec![WireProtocol::OpenAiChat],
        }
    }

    fn wants_stream(self, body: &Value) -> bool {
        match self {
            Self::GeminiStream => true,
            Self::Gemini => false,
            _ => body.get("stream").and_then(Value::as_bool).unwrap_or(false),
        }
    }
}

/// One routing candidate: an account serving a specific protocol.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Upstream account.
    pub account: Account,
    /// Protocol the account serves.
    pub protocol: WireProtocol,
}

impl Candidate {
    fn key(&self) -> String {
        format!("{:?}:{}", self.protocol, self.account.id)
    }
}

/// Dynamic configuration rebuilt when config files change on disk.
pub struct RuntimeConfig {
    /// Loaded settings.
    pub settings: Settings,
    /// Loaded providers document (providers.json plus plugin-providers.json).
    pub providers: ProvidersConfig,
    /// Account pools per protocol.
    pub pools: HashMap<WireProtocol, AccountPool>,
    /// Status codes that trigger failover/retry.
    pub retry_codes: Vec<u16>,
    /// Configured in-place retry count (None = upstream default).
    pub retry_count: Option<usize>,
}

impl RuntimeConfig {
    fn build(settings: Settings, providers: ProvidersConfig) -> Self {
        let provider_list = providers.providers.clone().unwrap_or_default();
        let mut pools = HashMap::new();
        for protocol in [
            WireProtocol::OpenAiChat,
            WireProtocol::OpenAiResponses,
            WireProtocol::AnthropicMessages,
            WireProtocol::GeminiGenerateContent,
        ] {
            pools.insert(
                protocol,
                AccountPool::new(accounts_from_providers(&provider_list, protocol)),
            );
        }
        let retry_codes = parse_retry_codes(settings.retry_codes.as_deref());
        let retry_count = settings.retry_count.map(|value| value.max(0) as usize);
        Self {
            settings,
            providers,
            pools,
            retry_codes,
            retry_count,
        }
    }
}

/// One redacted routing decision recorded by the gateway.
///
/// No request body or secret is stored; only the candidate that was used,
/// the resulting status and token usage.
#[derive(Debug, Clone, PartialEq)]
pub struct RoutingTrace {
    /// Request id.
    pub request_id: String,
    /// Unix milliseconds.
    pub ts_ms: i64,
    /// Requested model (or `unknown`).
    pub model: String,
    /// Endpoint protocol label.
    pub endpoint: String,
    /// Candidate that answered successfully, or the last one attempted.
    pub account: String,
    /// Provider id, when known.
    pub provider: String,
    /// Final client-facing status.
    pub status: Option<u16>,
    /// Total tokens settled, when the response completed.
    pub total_tokens: u64,
    /// Whether a circuit breaker opened during this request.
    pub circuit_opened: bool,
}

/// Bounded in-memory ring buffer of recent routing decisions.
///
/// Holds at most `MAX_ROUTING_TRACES` entries (200) so the Routing page can
/// show real recent hits without unbounded growth.
#[derive(Debug, Clone, Default)]
pub struct RoutingTraceBuffer {
    traces: std::collections::VecDeque<RoutingTrace>,
}

impl RoutingTraceBuffer {
    /// Capacity of the buffer.
    pub const MAX: usize = 200;

    /// Record one trace, dropping the oldest when full.
    pub fn record(&mut self, trace: RoutingTrace) {
        if self.traces.len() >= Self::MAX {
            self.traces.pop_front();
        }
        self.traces.push_back(trace);
    }

    /// Most recent traces, newest first.
    pub fn recent(&self) -> Vec<RoutingTrace> {
        self.traces.iter().rev().cloned().collect()
    }

    /// Number of stored traces.
    pub fn len(&self) -> usize {
        self.traces.len()
    }

    /// Whether the buffer is empty.
    pub fn is_empty(&self) -> bool {
        self.traces.is_empty()
    }
}

/// Optional SQLite persistence for settled usage rows (`usage_records`).
#[derive(Debug, Clone)]
pub struct UsagePersister {
    inner: Arc<std::sync::Mutex<Option<Database>>>,
}

impl UsagePersister {
    /// Open `<config_dir>/usage.db` for WAL writes.
    pub fn open(config_dir: &Path) -> Self {
        let db = Database::open(&config_dir.join("usage.db")).ok();
        Self {
            inner: Arc::new(std::sync::Mutex::new(db)),
        }
    }

    /// Insert one settled usage row; never panics on IO failure.
    pub fn record(&self, record: &UsageRecord) {
        if let Ok(guard) = self.inner.lock()
            && let Some(database) = guard.as_ref()
        {
            let _ = database.insert_usage(record);
        }
    }
}

/// Convert `settings.json` redaction flags into a `MaskingConfig`.
pub fn masking_config_from_settings(settings: &Settings) -> MaskingConfig {
    let off = settings.masking_off.unwrap_or(false);
    let custom = settings
        .redact_rules
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|rule| {
            let pattern = rule.regex.as_deref().unwrap_or("").trim().to_string();
            if pattern.is_empty() {
                return None;
            }
            let kind = rule
                .kind
                .clone()
                .or_else(|| rule.prefix.clone())
                .unwrap_or_else(|| "CUSTOM".to_string());
            Some(CustomRule {
                id: kind.to_ascii_lowercase(),
                name: kind.clone(),
                pattern,
                kind,
                enabled: !off,
            })
        })
        .collect();
    MaskingConfig {
        secrets: !off && settings.redact.unwrap_or(false),
        personal: !off && settings.redact_personal.unwrap_or(false),
        words: if off {
            Vec::new()
        } else {
            settings.redact_words.clone().unwrap_or_default()
        },
        words_any_case: settings.redact_words_any_case.unwrap_or(false),
        rules: custom,
        salt: "magpie-rs-gateway".to_string(),
    }
}

/// Shared gateway state.
pub struct GatewayState {
    runtime: RwLock<Arc<RuntimeConfig>>,
    /// Token ledger and in-flight guards.
    pub ledger: Ledger,
    authorizer: RwLock<Arc<Authorizer>>,
    /// Per-account circuit breaker.
    pub breaker: CircuitBreaker,
    /// Plugin middleware hook.
    pub hook: Arc<dyn GatewayHook>,
    /// Plugin provider router.
    pub router: Arc<dyn PluginRouter>,
    /// Upstream HTTP client.
    pub upstream: UpstreamClient,
    /// Process start instant.
    pub started_at: Instant,
    /// Config directory this state was loaded from, if any.
    pub config_dir: Option<std::path::PathBuf>,
    /// Bounded recent-routing trace buffer (no payload text).
    pub traces: Mutex<RoutingTraceBuffer>,
    /// moka cache: provider_id:model -> effective price-rate multiplier.
    pub pricing_cache: Cache<String, f64>,
    /// moka cache: endpoint:model -> ordered active routing candidates.
    pub active_cache: Cache<String, Vec<Candidate>>,
    /// Last observed config-file fingerprint used to invalidate hot caches.
    config_stamp: Mutex<Option<u64>>,
    /// Masking engine rebuilt on settings reload (masking + hit counters).
    pub masker: RwLock<MaskingEngine>,
    /// Optional SQLite persistence for settled usage rows (`usage_records`).
    pub persister: Option<UsagePersister>,
}

impl GatewayState {
    /// Build state from loaded configuration parts.
    pub fn from_parts(
        settings: Settings,
        providers: ProvidersConfig,
        caller_keys: Vec<CallerKey>,
        breaker_config: BreakerConfig,
    ) -> Self {
        let settings_clone_for_masker = settings.clone();
        let runtime = Arc::new(RuntimeConfig::build(settings, providers));
        let authorizer = Arc::new(Authorizer::new(AuthPolicy::from_settings(
            &runtime.settings,
            caller_keys,
        )));
        let pricing_cache = Cache::builder()
            .max_capacity(4096)
            .time_to_live(Duration::from_secs(300))
            .build();
        let active_cache = Cache::builder()
            .max_capacity(1024)
            .time_to_live(Duration::from_secs(60))
            .build();
        Self {
            runtime: RwLock::new(runtime),
            ledger: Ledger::new(None),
            authorizer: RwLock::new(authorizer),
            breaker: CircuitBreaker::new(breaker_config),
            hook: Arc::new(NoopHook),
            router: Arc::new(NoopPluginRouter),
            upstream: UpstreamClient::new(Duration::from_secs(600)),
            started_at: Instant::now(),
            config_dir: None,
            traces: Mutex::new(RoutingTraceBuffer::default()),
            pricing_cache,
            active_cache,
            config_stamp: Mutex::new(None),
            masker: RwLock::new(
                MaskingEngine::new(masking_config_from_settings(&settings_clone_for_masker))
                    .unwrap_or_else(|_| fallback_masker()),
            ),
            persister: None,
        }
    }

    /// Record a routing trace without storing any payload text.
    pub fn record_trace(&self, trace: RoutingTrace) {
        if let Ok(mut guard) = self.traces.lock() {
            guard.record(trace);
        }
    }

    /// Recent routing traces, newest first.
    pub fn recent_traces(&self) -> Vec<RoutingTrace> {
        self.traces
            .lock()
            .map(|guard| guard.recent())
            .unwrap_or_default()
    }

    /// Config directory this state was loaded from, if any.
    pub fn config_dir_path(&self) -> Option<std::path::PathBuf> {
        self.config_dir.clone()
    }

    /// Current masking engine handle.
    pub fn masker(&self) -> MaskingEngine {
        self.masker
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// Masking hit statistics (counts + distinct in-memory placeholders).
    pub fn mask_stats(&self) -> MaskStats {
        self.masker().stats()
    }

    /// Number of stored trace rows.
    pub fn trace_buffer_len(&self) -> usize {
        self.traces.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    /// Load `settings.json`, `providers.json` and `caller-keys.json` from
    /// `dir` and build gateway state.
    pub fn from_config_dir(dir: &Path) -> Result<Self, GatewayError> {
        let (settings, providers, caller_keys) = load_runtime_files(dir)?;
        let mut state =
            Self::from_parts(settings, providers, caller_keys, BreakerConfig::default());
        state.config_dir = Some(dir.to_path_buf());
        state.persister = Some(UsagePersister::open(dir));
        let stamp = state.config_fingerprint();
        *state
            .config_stamp
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = stamp;
        Ok(state)
    }

    /// Fingerprint of the config files backing this state (length + mtime).
    fn config_fingerprint(&self) -> Option<u64> {
        use std::hash::{Hash, Hasher};

        let dir = self.config_dir.as_ref()?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for file in [
            SETTINGS_FILE,
            PROVIDERS_FILE,
            CALLER_KEYS_FILE,
            PLUGIN_PROVIDERS_FILE,
        ] {
            file.hash(&mut hasher);
            match std::fs::metadata(dir.join(file)) {
                Ok(meta) => {
                    1u8.hash(&mut hasher);
                    meta.len().hash(&mut hasher);
                    if let Ok(modified) = meta.modified()
                        && let Ok(duration) = modified.duration_since(std::time::UNIX_EPOCH)
                    {
                        duration.as_nanos().hash(&mut hasher);
                    }
                }
                Err(_) => 0u8.hash(&mut hasher),
            }
        }
        Some(hasher.finish())
    }

    fn runtime_snapshot(&self) -> Arc<RuntimeConfig> {
        self.runtime
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    fn authorizer_snapshot(&self) -> Arc<Authorizer> {
        self.authorizer
            .read()
            .unwrap_or_else(|error| error.into_inner())
            .clone()
    }

    /// Drop every hot-path moka cache: auth decisions, pricing and active channels.
    pub fn invalidate_caches(&self) {
        self.authorizer_snapshot().invalidate();
        self.pricing_cache.invalidate_all();
        self.active_cache.invalidate_all();
    }

    /// Reload settings/providers/plugin-providers/caller-keys when any config
    /// file changed on disk. Rebuilds provider pools and swaps the authorizer.
    pub fn reload_config(&self) -> Result<bool, GatewayError> {
        let Some(stamp) = self.config_fingerprint() else {
            return Ok(false);
        };
        let mut observed = self
            .config_stamp
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if *observed == Some(stamp) {
            return Ok(false);
        }
        let Some(dir) = self.config_dir.as_deref() else {
            return Ok(false);
        };
        let (settings, providers, caller_keys) = load_runtime_files(dir)?;
        if let Ok(next_masker) = MaskingEngine::new(masking_config_from_settings(&settings)) {
            *self
                .masker
                .write()
                .unwrap_or_else(|error| error.into_inner()) = next_masker;
        }
        let authorizer = Arc::new(Authorizer::new(AuthPolicy::from_settings(
            &settings,
            caller_keys,
        )));
        let runtime = Arc::new(RuntimeConfig::build(settings, providers));
        *self
            .runtime
            .write()
            .unwrap_or_else(|error| error.into_inner()) = runtime;
        *self
            .authorizer
            .write()
            .unwrap_or_else(|error| error.into_inner()) = authorizer;
        self.invalidate_caches();
        *observed = Some(stamp);
        Ok(true)
    }

    /// Invalidate (and reload when files changed) hot-path caches.
    pub fn refresh_caches_if_config_changed(&self) {
        if let Err(error) = self.reload_config() {
            tracing::warn!("gateway config reload skipped: {error}");
        }
    }

    /// Effective price-rate multiplier for a provider/model pair (moka cached).
    pub fn price_rate_for(&self, provider_id: &str, model: &str) -> f64 {
        let key = format!("{provider_id}:{model}");
        if let Some(rate) = self.pricing_cache.get(&key) {
            return rate;
        }
        let runtime = self.runtime_snapshot();
        let rate = runtime
            .providers
            .active_providers()
            .find(|provider| provider.id.as_deref() == Some(provider_id))
            .and_then(|provider| provider.price_rate)
            .filter(|rate| rate.is_finite() && *rate > 0.0)
            .unwrap_or(1.0);
        self.pricing_cache.insert(key, rate);
        rate
    }

    /// Authorize a presented secret directly (in-process callers and tests).
    pub fn authorize_presented(
        &self,
        presented: Option<&str>,
        is_local: bool,
    ) -> Result<AuthContext, GatewayError> {
        self.authorizer_snapshot().authorize(presented, is_local)
    }

    /// Install a custom plugin hook.
    pub fn with_hook(mut self, hook: Arc<dyn GatewayHook>) -> Self {
        self.hook = hook;
        self
    }

    /// Install a custom plugin router.
    pub fn with_router(mut self, router: Arc<dyn PluginRouter>) -> Self {
        self.router = router;
        self
    }

    /// Provider ids of active providers.
    pub fn provider_ids(&self) -> Vec<String> {
        let runtime = self.runtime_snapshot();
        runtime
            .providers
            .active_providers()
            .filter_map(|provider| provider.id.clone())
            .collect()
    }

    /// OpenAI-style model list built from active providers.
    ///
    /// Mirrors Go's `/v1/models`: models offered by more than one provider get
    /// an `auto/<model>` alias first, then each provider lists
    /// `<provider>/<model>` rows in provider order.
    pub fn models(&self) -> Vec<Value> {
        let runtime = self.runtime_snapshot();
        let providers: Vec<_> = runtime.providers.active_providers().collect();
        let mut counts: HashMap<String, usize> = HashMap::new();
        for provider in &providers {
            for model in provider.model_ids() {
                *counts.entry(model).or_default() += 1;
            }
        }
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for provider in &providers {
            for model in provider.model_ids() {
                if counts.get(&model).copied().unwrap_or(0) > 1 {
                    let id = format!("auto/{model}");
                    if seen.insert(id.clone()) {
                        out.push(json!({
                            "id": id,
                            "object": "model",
                            "created": 0,
                            "owned_by": "auto"
                        }));
                    }
                }
            }
        }
        for provider in &providers {
            let provider_id = provider.id.clone().unwrap_or_default();
            for model in provider.model_ids() {
                let id = format!("{provider_id}/{model}");
                if seen.insert(id.clone()) {
                    out.push(json!({
                        "id": id,
                        "object": "model",
                        "created": 0,
                        "owned_by": provider_id
                    }));
                }
            }
        }
        out
    }

    /// Ordered routing candidates for `endpoint` and `model` (moka cached).
    pub fn candidates_for(&self, endpoint: ClientEndpoint, model: &str) -> Vec<Candidate> {
        let cache_key = format!("{endpoint:?}:{model}");
        if let Some(cached) = self.active_cache.get(&cache_key) {
            return cached;
        }
        let runtime = self.runtime_snapshot();
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for protocol in endpoint.protocol_order() {
            if let Some(pool) = runtime.pools.get(&protocol) {
                for account in pool.candidates(model, &[]) {
                    let key = format!("{protocol:?}:{}", account.id);
                    if seen.insert(key) {
                        out.push(Candidate { account, protocol });
                    }
                }
            }
        }
        self.active_cache.insert(cache_key, out.clone());
        out
    }
}

const PLUGIN_PROVIDERS_FILE: &str = "plugin-providers.json";

fn load_runtime_files(
    dir: &Path,
) -> Result<(Settings, ProvidersConfig, Vec<CallerKey>), GatewayError> {
    let settings = load_settings(&dir.join(SETTINGS_FILE))
        .map_err(|error| GatewayError::Config(error.to_string()))?;
    let mut providers = load_providers(&dir.join(PROVIDERS_FILE))
        .map_err(|error| GatewayError::Config(error.to_string()))?;
    let plugin_providers = magpie_plugin_bun::load_plugin_providers(dir).unwrap_or_default();
    merge_plugin_providers(&mut providers, &plugin_providers);
    let caller_keys = load_caller_keys(&dir.join(CALLER_KEYS_FILE))
        .map_err(|error| GatewayError::Config(error.to_string()))?;
    Ok((settings, providers, caller_keys))
}

fn merge_plugin_providers(
    providers: &mut ProvidersConfig,
    entries: &[magpie_plugin_bun::PluginProviderEntry],
) {
    if entries.is_empty() {
        return;
    }
    let list = providers.providers.get_or_insert_with(Vec::new);
    for entry in entries {
        list.retain(|existing| existing.id.as_deref() != Some(entry.id.as_str()));
        let base = entry.base.clone();
        list.push(Provider {
            id: Some(entry.id.clone()),
            name: Some(entry.name.clone().unwrap_or_else(|| entry.id.clone())),
            display_name: entry.name.clone(),
            key: entry.key.clone(),
            chat: entry.chat.clone().or_else(|| base.clone()),
            anthropic: entry.anthropic.clone().or_else(|| base.clone()),
            gemini: entry.gemini.clone().or_else(|| base.clone()),
            models: Some(entry.model_ids()),
            off: Some(entry.off),
            ..Provider::default()
        });
    }
}

/// Parse the `retryCodes` settings string (`"429,500-504"`).
pub fn parse_retry_codes(raw: Option<&str>) -> Vec<u16> {
    let mut codes = Vec::new();
    if let Some(raw) = raw {
        for part in raw.split(|ch: char| ch == ',' || ch.is_whitespace()) {
            if part.is_empty() {
                continue;
            }
            if let Some((start, end)) = part.split_once('-') {
                if let (Ok(start), Ok(end)) = (start.parse::<u16>(), end.parse::<u16>()) {
                    for code in start..=end.min(start.saturating_add(100)) {
                        codes.push(code);
                    }
                }
            } else if let Ok(code) = part.parse::<u16>() {
                codes.push(code);
            }
        }
    }
    if codes.is_empty() {
        codes = vec![408, 429, 500, 502, 503, 504];
    }
    codes.sort_unstable();
    codes.dedup();
    codes
}

/// Convert a client request body to the upstream protocol body.
pub fn convert_request(
    endpoint: ClientEndpoint,
    target: WireProtocol,
    body: &Value,
    bare_model: &str,
    stream: bool,
) -> Result<Value, GatewayError> {
    let mut request = body.clone();
    if !endpoint.is_gemini()
        && let Some(object) = request.as_object_mut()
    {
        object.insert("model".to_string(), json!(bare_model));
    }
    match (endpoint, target) {
        (ClientEndpoint::Chat, WireProtocol::OpenAiChat) => {
            inject_stream_options(&mut request);
            Ok(request)
        }
        (ClientEndpoint::Chat, WireProtocol::AnthropicMessages) => {
            openai_chat_to_anthropic(&request)
        }
        (ClientEndpoint::Chat, WireProtocol::GeminiGenerateContent) => {
            openai_chat_to_gemini(&request, Some(bare_model))
        }
        (ClientEndpoint::Messages, WireProtocol::AnthropicMessages) => Ok(request),
        (ClientEndpoint::Messages, WireProtocol::OpenAiChat) => {
            let mut converted = anthropic_to_openai_chat_request(&request)?;
            inject_stream_options(&mut converted);
            Ok(converted)
        }
        (ClientEndpoint::Messages, WireProtocol::GeminiGenerateContent) => {
            let chat = anthropic_to_openai_chat_request(&request)?;
            openai_chat_to_gemini(&chat, Some(bare_model))
        }
        (ClientEndpoint::Responses, WireProtocol::OpenAiResponses) => Ok(request),
        (ClientEndpoint::Responses, WireProtocol::OpenAiChat) => {
            let mut converted = responses_to_chat_request(&request)?;
            converted["model"] = json!(bare_model);
            inject_stream_options(&mut converted);
            Ok(converted)
        }
        (ClientEndpoint::Responses, WireProtocol::AnthropicMessages) => {
            let mut chat = responses_to_chat_request(&request)?;
            chat["model"] = json!(bare_model);
            openai_chat_to_anthropic(&chat)
        }
        (ClientEndpoint::Responses, WireProtocol::GeminiGenerateContent) => {
            let mut chat = responses_to_chat_request(&request)?;
            chat["model"] = json!(bare_model);
            openai_chat_to_gemini(&chat, Some(bare_model))
        }
        (
            ClientEndpoint::Gemini | ClientEndpoint::GeminiStream,
            WireProtocol::GeminiGenerateContent,
        ) => Ok(body.clone()),
        (ClientEndpoint::Gemini | ClientEndpoint::GeminiStream, WireProtocol::OpenAiChat) => {
            let mut converted = gemini_to_chat_request(body, bare_model)?;
            converted["stream"] = json!(stream);
            inject_stream_options(&mut converted);
            Ok(converted)
        }
        (
            ClientEndpoint::Gemini | ClientEndpoint::GeminiStream,
            WireProtocol::AnthropicMessages,
        ) => {
            let mut chat = gemini_to_chat_request(body, bare_model)?;
            chat["stream"] = json!(stream);
            openai_chat_to_anthropic(&chat)
        }
        (ClientEndpoint::Embeddings, WireProtocol::OpenAiChat) => Ok(request),
        _ => Err(GatewayError::Unsupported(format!(
            "{endpoint:?} cannot be served by {target:?}"
        ))),
    }
}

fn convert_response(
    endpoint: ClientEndpoint,
    upstream: WireProtocol,
    response: &Value,
    model: &str,
) -> Result<Value, GatewayError> {
    let chat_completion = || -> Result<Value, GatewayError> {
        match upstream {
            WireProtocol::OpenAiChat => Ok(response.clone()),
            WireProtocol::AnthropicMessages => anthropic_to_openai_response(response, model),
            WireProtocol::GeminiGenerateContent => gemini_to_openai_response(response, model),
            WireProtocol::OpenAiResponses => Err(GatewayError::Unsupported(
                "Responses upstream cannot answer a Chat request".to_string(),
            )),
        }
    };
    match endpoint {
        ClientEndpoint::Chat | ClientEndpoint::Embeddings => {
            if endpoint == ClientEndpoint::Embeddings && upstream != WireProtocol::OpenAiChat {
                return Err(GatewayError::Unsupported(
                    "embeddings require an OpenAI-compatible upstream".to_string(),
                ));
            }
            chat_completion()
        }
        ClientEndpoint::Messages => match upstream {
            WireProtocol::AnthropicMessages => Ok(response.clone()),
            WireProtocol::OpenAiChat => openai_chat_to_anthropic_response(response, model),
            WireProtocol::GeminiGenerateContent => {
                let chat = gemini_to_openai_response(response, model)?;
                openai_chat_to_anthropic_response(&chat, model)
            }
            WireProtocol::OpenAiResponses => Err(GatewayError::Unsupported(
                "Responses upstream cannot answer a Messages request".to_string(),
            )),
        },
        ClientEndpoint::Responses => match upstream {
            WireProtocol::OpenAiResponses => Ok(response.clone()),
            WireProtocol::OpenAiChat => chat_to_responses_response(response, model),
            WireProtocol::AnthropicMessages => {
                let chat = anthropic_to_openai_response(response, model)?;
                chat_to_responses_response(&chat, model)
            }
            WireProtocol::GeminiGenerateContent => {
                let chat = gemini_to_openai_response(response, model)?;
                chat_to_responses_response(&chat, model)
            }
        },
        ClientEndpoint::Gemini | ClientEndpoint::GeminiStream => match upstream {
            WireProtocol::GeminiGenerateContent => Ok(response.clone()),
            WireProtocol::OpenAiChat => chat_to_gemini_response(response, model),
            WireProtocol::AnthropicMessages => {
                let chat = anthropic_to_openai_response(response, model)?;
                chat_to_gemini_response(&chat, model)
            }
            WireProtocol::OpenAiResponses => Err(GatewayError::Unsupported(
                "Responses upstream cannot answer a Gemini request".to_string(),
            )),
        },
    }
}

fn stream_converter(
    endpoint: ClientEndpoint,
    upstream: WireProtocol,
    model: &str,
) -> Option<Box<dyn SseConverter>> {
    let native = matches!(
        (endpoint, upstream),
        (ClientEndpoint::Chat, WireProtocol::OpenAiChat)
            | (ClientEndpoint::Messages, WireProtocol::AnthropicMessages)
            | (ClientEndpoint::Responses, WireProtocol::OpenAiResponses)
            | (
                ClientEndpoint::Gemini | ClientEndpoint::GeminiStream,
                WireProtocol::GeminiGenerateContent
            )
    );
    if native {
        return None;
    }
    let converter: Box<dyn SseConverter> = match (endpoint, upstream) {
        (ClientEndpoint::Chat, WireProtocol::AnthropicMessages) => {
            Box::new(AnthropicToOpenAiStream::new(model))
        }
        (ClientEndpoint::Chat, WireProtocol::GeminiGenerateContent) => {
            Box::new(GeminiToOpenAiStream::new(model))
        }
        (ClientEndpoint::Messages, WireProtocol::OpenAiChat) => {
            Box::new(OpenAiToAnthropicStream::new(model))
        }
        (ClientEndpoint::Messages, WireProtocol::GeminiGenerateContent) => {
            Box::new(ChainedConverter::new(
                Box::new(GeminiToOpenAiStream::new(model)),
                Box::new(OpenAiToAnthropicStream::new(model)),
            ))
        }
        (ClientEndpoint::Responses, WireProtocol::OpenAiChat) => {
            Box::new(OpenAiToResponsesStream::new(model))
        }
        (ClientEndpoint::Responses, WireProtocol::AnthropicMessages) => {
            Box::new(ChainedConverter::new(
                Box::new(AnthropicToOpenAiStream::new(model)),
                Box::new(OpenAiToResponsesStream::new(model)),
            ))
        }
        (ClientEndpoint::Responses, WireProtocol::GeminiGenerateContent) => {
            Box::new(ChainedConverter::new(
                Box::new(GeminiToOpenAiStream::new(model)),
                Box::new(OpenAiToResponsesStream::new(model)),
            ))
        }
        (ClientEndpoint::Gemini | ClientEndpoint::GeminiStream, WireProtocol::OpenAiChat) => {
            Box::new(OpenAiToGeminiStream::new(model))
        }
        (
            ClientEndpoint::Gemini | ClientEndpoint::GeminiStream,
            WireProtocol::AnthropicMessages,
        ) => Box::new(ChainedConverter::new(
            Box::new(AnthropicToOpenAiStream::new(model)),
            Box::new(OpenAiToGeminiStream::new(model)),
        )),
        _ => {
            // Responses upstream for Chat/Messages/Gemini: use the Responses
            // to OpenAI stream adapter as a last resort.
            Box::new(ResponsesToOpenAiStream::new(model))
        }
    };
    Some(converter)
}

fn usage_for_protocol(protocol: WireProtocol, value: &Value) -> Option<TokenUsage> {
    match protocol {
        WireProtocol::OpenAiChat | WireProtocol::OpenAiResponses => usage_from_openai(value),
        WireProtocol::AnthropicMessages => usage_from_anthropic(value),
        WireProtocol::GeminiGenerateContent => usage_from_gemini(value),
    }
}

fn bare_model(requested: &str, account: &Account, provider_ids: &[String]) -> String {
    if let Some(rest) = requested.strip_prefix(&format!("{}/", account.provider_id)) {
        return rest.to_string();
    }
    if let Some((prefix, rest)) = requested.split_once('/')
        && provider_ids.iter().any(|id| id == prefix)
    {
        return rest.to_string();
    }
    requested.to_string()
}

fn json_response(status: u16, value: &Value) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
    (status, Json(value.clone())).into_response()
}

fn raw_response(status: u16, content_type: Option<&str>, bytes: Bytes) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    Response::builder()
        .status(status)
        .header(
            "content-type",
            content_type.unwrap_or("application/json; charset=utf-8"),
        )
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::BAD_GATEWAY.into_response())
}

fn error_response(error: &GatewayError) -> Response {
    let status =
        StatusCode::from_u16(error.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let body = json!({
        "error": {
            "message": error.to_string(),
            "type": error.error_type()
        }
    });
    (status, Json(body)).into_response()
}

fn reject_response(status: u16, message: &str) -> Response {
    let status = StatusCode::from_u16(status).unwrap_or(StatusCode::FORBIDDEN);
    let body = json!({
        "error": { "message": message, "type": "hook_rejected" }
    });
    (status, Json(body)).into_response()
}

fn extract_error_message(bytes: &[u8]) -> String {
    if let Ok(value) = serde_json::from_slice::<Value>(bytes)
        && let Some(message) = value
            .pointer("/error/message")
            .and_then(Value::as_str)
            .or_else(|| value.get("message").and_then(Value::as_str))
    {
        return message.chars().take(200).collect();
    }
    String::from_utf8_lossy(bytes).chars().take(200).collect()
}

fn query_key(uri: &Uri) -> Option<&str> {
    uri.query().and_then(|query| {
        query.split('&').find_map(|pair| {
            let (name, value) = pair.split_once('=')?;
            (name == "key" && !value.is_empty()).then_some(value)
        })
    })
}

fn authorize(
    state: &GatewayState,
    headers: &HeaderMap,
    uri: &Uri,
    peer: SocketAddr,
) -> Result<AuthContext, GatewayError> {
    state.refresh_caches_if_config_changed();
    let secret = extract_secret(
        headers
            .get("authorization")
            .and_then(|value| value.to_str().ok()),
        headers
            .get("x-api-key")
            .and_then(|value| value.to_str().ok()),
        headers
            .get("x-goog-api-key")
            .and_then(|value| value.to_str().ok()),
        query_key(uri),
    );
    state
        .authorizer_snapshot()
        .authorize(secret.as_deref(), peer.ip().is_loopback())
}

/// Build the gateway router.
pub fn build_router(state: Arc<GatewayState>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat))
        .route("/v1/responses", post(responses))
        .route("/v1/messages", post(messages))
        .route("/v1/embeddings", post(embeddings))
        .route("/v1beta/models/{model_action}", post(gemini))
        .with_state(state)
}

async fn health(State(state): State<Arc<GatewayState>>) -> Json<Value> {
    Json(json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "uptime_secs": state.started_at.elapsed().as_secs(),
        "in_flight": state.ledger.total_in_flight()
    }))
}

async fn models(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    if let Err(error) = authorize(&state, &headers, &uri, peer) {
        return error_response(&error);
    }
    Json(json!({ "object": "list", "data": state.models() })).into_response()
}

async fn chat(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Response {
    handle_proxy(state, peer, headers, uri, body, ClientEndpoint::Chat, None).await
}

async fn responses(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Response {
    handle_proxy(
        state,
        peer,
        headers,
        uri,
        body,
        ClientEndpoint::Responses,
        None,
    )
    .await
}

async fn messages(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Response {
    handle_proxy(
        state,
        peer,
        headers,
        uri,
        body,
        ClientEndpoint::Messages,
        None,
    )
    .await
}

async fn embeddings(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
) -> Response {
    handle_proxy(
        state,
        peer,
        headers,
        uri,
        body,
        ClientEndpoint::Embeddings,
        None,
    )
    .await
}

async fn gemini(
    State(state): State<Arc<GatewayState>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    uri: Uri,
    AxumPath(model_action): AxumPath<String>,
    body: Bytes,
) -> Response {
    let (model, stream) = match model_action.rsplit_once(':') {
        Some((model, "generateContent")) => (model.to_string(), false),
        Some((model, "streamGenerateContent")) => (model.to_string(), true),
        _ => {
            return error_response(&GatewayError::BadRequest(format!(
                "unknown Gemini action: {model_action}"
            )));
        }
    };
    let endpoint = if stream {
        ClientEndpoint::GeminiStream
    } else {
        ClientEndpoint::Gemini
    };
    handle_proxy(state, peer, headers, uri, body, endpoint, Some(model)).await
}

async fn handle_proxy(
    state: Arc<GatewayState>,
    peer: SocketAddr,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
    endpoint: ClientEndpoint,
    path_model: Option<String>,
) -> Response {
    match proxy_inner(state, peer, headers, uri, body, endpoint, path_model).await {
        Ok(response) => response,
        Err(error) => error_response(&error),
    }
}

#[derive(Clone)]
struct AttemptCandidate {
    candidate: Candidate,
    bare_model: String,
    stream: bool,
    request: ProviderRequest,
}

async fn proxy_inner(
    state: Arc<GatewayState>,
    peer: SocketAddr,
    headers: HeaderMap,
    uri: Uri,
    body: Bytes,
    endpoint: ClientEndpoint,
    path_model: Option<String>,
) -> Result<Response, GatewayError> {
    let auth = authorize(&state, &headers, &uri, peer)?;
    let runtime = state.runtime_snapshot();

    let mut body_json: Value = if body.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body)
            .map_err(|error| GatewayError::BadRequest(format!("invalid JSON body: {error}")))?
    };
    if !body_json.is_object() {
        return Err(GatewayError::BadRequest(
            "request body must be a JSON object".to_string(),
        ));
    }

    let requested_model = if endpoint.is_gemini() {
        path_model
            .filter(|model| !model.is_empty())
            .ok_or_else(|| GatewayError::BadRequest("missing model in path".to_string()))?
    } else {
        body_json
            .get("model")
            .and_then(Value::as_str)
            .filter(|model| !model.is_empty())
            .map(str::to_string)
            .ok_or_else(|| GatewayError::BadRequest("missing model".to_string()))?
    };

    let request_id = format!("req_{}", Uuid::new_v4().simple());
    let header_pairs: Vec<(String, String)> = headers
        .iter()
        .filter_map(|(name, value)| {
            value
                .to_str()
                .ok()
                .map(|text| (name.as_str().to_string(), text.to_string()))
        })
        .collect();
    let mut hook_ctx = HookContext {
        request_id: request_id.clone(),
        model: requested_model.clone(),
        protocol: endpoint.client_protocol(),
        caller_key_id: auth.key_id.clone(),
        body: body_json.clone(),
        headers: header_pairs,
    };
    match state.hook.on_request(&mut hook_ctx).await? {
        HookDecision::Continue => {}
        HookDecision::ReplaceBody(replaced) => {
            body_json = replaced;
            hook_ctx.body = body_json.clone();
        }
        HookDecision::Reject { status, message } => {
            return Ok(reject_response(status, &message));
        }
    }
    let _ = state
        .hook
        .on_event(&HookEvent::RequestStarted {
            request_id: request_id.clone(),
        })
        .await;

    // Phase 4 masking: mask secrets/PII/words before forwarding to the vendor
    // and restore them on the way back. Never blocks forwarding on error.
    let request_masker = state.masker();
    if request_masker.config().enabled() {
        let masked_count = mask_json_strings(&request_masker, &mut body_json);
        if masked_count > 0 {
            hook_ctx.body = body_json.clone();
        }
    }
    let candidates = state.candidates_for(endpoint, &requested_model);
    if candidates.is_empty() {
        return Err(GatewayError::NoAccount(requested_model));
    }
    state.record_trace(RoutingTrace {
        request_id: request_id.clone(),
        ts_ms: now_ms(),
        model: requested_model.clone(),
        endpoint: endpoint.label().to_string(),
        account: candidates.first().map_or_else(
            || "none".to_string(),
            |candidate| candidate.account.id.clone(),
        ),
        provider: candidates.first().map_or_else(
            || "".to_string(),
            |candidate| candidate.account.provider_id.clone(),
        ),
        status: None,
        total_tokens: 0,
        circuit_opened: false,
    });
    let provider_ids = state.provider_ids();
    let wants_stream = endpoint.wants_stream(&body_json);
    let key_id = auth.key_id.clone().unwrap_or_else(|| "local".to_string());
    let max_tokens = body_json
        .get("max_tokens")
        .or_else(|| body_json.get("max_output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(1024)
        .min(200_000);
    let estimate = estimate_tokens(&body_json).saturating_add(max_tokens);
    let mut guard = state.ledger.reserve(&key_id, estimate)?;

    let mut excluded: HashSet<String> = HashSet::new();
    let mut last_candidate: Option<AttemptCandidate> = None;
    let mut last_status: Option<u16> = None;
    let mut last_error: Option<GatewayError> = None;
    let mut in_place_retries: usize = 0;
    let mut total_attempts: usize = 0;
    let max_total_attempts = candidates.len() + runtime.retry_count.unwrap_or(3) + 2;
    let mut previous_breaker: Option<String> = None;

    loop {
        if total_attempts >= max_total_attempts {
            break;
        }
        let fresh = candidates
            .iter()
            .find(|candidate| !excluded.contains(&candidate.key()))
            .cloned();
        let is_fresh = fresh.is_some();
        let attempt = if let Some(candidate) = fresh {
            let bare = bare_model(&requested_model, &candidate.account, &provider_ids);
            match build_provider_request(
                &candidate.account,
                endpoint,
                &bare,
                &body_json,
                wants_stream,
            ) {
                Ok(request) => AttemptCandidate {
                    candidate,
                    bare_model: bare,
                    stream: wants_stream,
                    request,
                },
                Err(error) => {
                    guard.release();
                    return Err(error);
                }
            }
        } else if let Some(previous) = last_candidate.clone() {
            let limit = runtime
                .retry_count
                .unwrap_or(if last_status == Some(429) { 3 } else { 2 });
            if in_place_retries >= limit {
                break;
            }
            let backoff_ms = 25u64
                .saturating_mul(1u64 << in_place_retries.min(5))
                .min(500);
            sleep(Duration::from_millis(backoff_ms)).await;
            in_place_retries += 1;
            previous
        } else {
            break;
        };

        let breaker_key = format!(
            "{:?}:{}",
            attempt.candidate.protocol, attempt.candidate.account.id
        );
        if !state.breaker.allow(&breaker_key, Instant::now()) {
            if is_fresh {
                excluded.insert(attempt.candidate.key());
                continue;
            }
            last_error = Some(GatewayError::CircuitOpen(breaker_key));
            break;
        }

        total_attempts += 1;
        let mut request = attempt.request.clone();
        if let Some(replaced) = state.router.route_provider_request(&request).await? {
            request = replaced;
        }
        if let Some(from) = previous_breaker.take() {
            let _ = state
                .hook
                .on_event(&HookEvent::Failover {
                    request_id: request_id.clone(),
                    from,
                    to: Some(breaker_key.clone()),
                    status: last_status,
                })
                .await;
        }

        match state.upstream.send(&request).await {
            Ok(response) => {
                let status = response.status().as_u16();
                if (200..300).contains(&status) {
                    state.breaker.record_success(&breaker_key);
                    if attempt.stream {
                        let converter = stream_converter(
                            endpoint,
                            attempt.candidate.protocol,
                            &attempt.bare_model,
                        );
                        let passthrough = converter.is_none();
                        let stream_state = StreamState {
                            upstream: response_stream(response),
                            parser: SseParser::new(),
                            converter,
                            passthrough,
                            usage_protocol: attempt.candidate.protocol,
                            usage: TokenUsage::default(),
                            guard: Some(guard),
                            hook: state.hook.clone(),
                            hook_ctx,
                            status,
                            price_rate: state.price_rate_for(
                                &attempt.candidate.account.provider_id,
                                &attempt.bare_model,
                            ),
                            finished: false,
                            key_id: Some(key_id.clone()),
                            model: attempt.bare_model.clone(),
                            provider_id: Some(attempt.candidate.account.provider_id.clone()),
                            persister: state.persister.clone(),
                            trace_state: state.clone(),
                        };
                        let body_stream =
                            futures::stream::unfold(stream_state, |mut stream_state| async move {
                                stream_state
                                    .next_bytes()
                                    .await
                                    .map(|item| (item, stream_state))
                            });
                        return Response::builder()
                            .status(200)
                            .header("content-type", "text/event-stream")
                            .header("cache-control", "no-cache")
                            .body(Body::from_stream(body_stream))
                            .map_err(|error| GatewayError::InvalidResponse(error.to_string()));
                    }
                    let content_type = response
                        .headers()
                        .get("content-type")
                        .and_then(|value| value.to_str().ok())
                        .map(str::to_string);
                    let bytes = response
                        .bytes()
                        .await
                        .map_err(|error| GatewayError::Transport(error.to_string()))?;
                    let value: Value = match serde_json::from_slice(&bytes) {
                        Ok(value) => value,
                        Err(_error) => {
                            guard.release();
                            return Ok(raw_response(status, content_type.as_deref(), bytes));
                        }
                    };
                    let mut usage = TokenUsage::default();
                    if let Some(observed) = usage_for_protocol(attempt.candidate.protocol, &value) {
                        usage.merge(observed);
                    }
                    let mut response_value = value.clone();
                    if request_masker.config().enabled() {
                        restore_json_strings(&request_masker, &mut response_value);
                    }
                    let converted = match convert_response(
                        endpoint,
                        attempt.candidate.protocol,
                        &response_value,
                        &attempt.bare_model,
                    ) {
                        Ok(converted) => converted,
                        Err(error) => {
                            guard.release();
                            return Err(error);
                        }
                    };
                    let total_tokens = usage.total();
                    let price_rate = state.price_rate_for(
                        &attempt.candidate.account.provider_id,
                        &attempt.bare_model,
                    );
                    guard.record_cost(price_rate * (total_tokens as f64) / 1_000_000.0);
                    guard.record_usage(usage);
                    guard.settle();
                    if let Some(persister) = state.persister.as_ref() {
                        persister.record(&UsageRecord {
                            ts_ms: now_ms(),
                            provider_id: Some(attempt.candidate.account.provider_id.clone()),
                            model: Some(attempt.bare_model.clone()),
                            protocol: Some(endpoint.label().to_string()),
                            caller_key_id: Some(key_id.clone()),
                            prompt_tokens: usage.prompt_tokens as i64,
                            completion_tokens: usage.completion_tokens as i64,
                            cache_read_tokens: 0,
                            cache_write_tokens: 0,
                            total_tokens: total_tokens as i64,
                            cost_usd: price_rate * (total_tokens as f64) / 1_000_000.0,
                            status: Some(status as i64),
                            stream: false,
                            latency_ms: None,
                        });
                    }
                    state.record_trace(RoutingTrace {
                        request_id: request_id.clone(),
                        ts_ms: now_ms(),
                        model: requested_model.clone(),
                        endpoint: endpoint.label().to_string(),
                        account: attempt.candidate.account.id.clone(),
                        provider: attempt.candidate.account.provider_id.clone(),
                        status: Some(status),
                        total_tokens,
                        circuit_opened: false,
                    });
                    let _ = state.hook.on_response(&hook_ctx, status).await;
                    let _ = state
                        .hook
                        .on_event(&HookEvent::ResponseFinished {
                            request_id: request_id.clone(),
                            status,
                            total_tokens,
                        })
                        .await;
                    return Ok(json_response(status, &converted));
                }

                let content_type = response
                    .headers()
                    .get("content-type")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string);
                let retry_after = response
                    .headers()
                    .get("retry-after")
                    .and_then(|value| value.to_str().ok())
                    .and_then(|value| value.parse::<u64>().ok());
                let bytes = response.bytes().await.unwrap_or_default();
                if runtime.retry_codes.contains(&status) {
                    let message = extract_error_message(&bytes);
                    let opened = state.breaker.record_failure(&breaker_key, Instant::now());
                    if opened {
                        let _ = state
                            .hook
                            .on_event(&HookEvent::CircuitOpened {
                                account_id: breaker_key.clone(),
                            })
                            .await;
                    }
                    last_status = Some(status);
                    last_error = Some(GatewayError::Upstream { status, message });
                    excluded.insert(attempt.candidate.key());
                    previous_breaker = Some(breaker_key);
                    last_candidate = Some(attempt);
                    let has_fresh = candidates
                        .iter()
                        .any(|candidate| !excluded.contains(&candidate.key()));
                    if !has_fresh && let Some(seconds) = retry_after {
                        let capped = seconds.min(1);
                        if capped > 0 {
                            sleep(Duration::from_secs(capped)).await;
                        }
                    }
                    continue;
                }
                guard.release();
                let _ = state.hook.on_response(&hook_ctx, status).await;
                state.record_trace(RoutingTrace {
                    request_id: request_id.clone(),
                    ts_ms: now_ms(),
                    model: requested_model.clone(),
                    endpoint: endpoint.label().to_string(),
                    account: attempt.candidate.account.id.clone(),
                    provider: attempt.candidate.account.provider_id.clone(),
                    status: Some(status),
                    total_tokens: 0,
                    circuit_opened: false,
                });
                return Ok(raw_response(status, content_type.as_deref(), bytes));
            }
            Err(error) => {
                let opened = state.breaker.record_failure(&breaker_key, Instant::now());
                if opened {
                    let _ = state
                        .hook
                        .on_event(&HookEvent::CircuitOpened {
                            account_id: breaker_key.clone(),
                        })
                        .await;
                }
                last_error = Some(error);
                excluded.insert(attempt.candidate.key());
                previous_breaker = Some(breaker_key);
                last_candidate = Some(attempt);
                continue;
            }
        }
    }

    guard.release();
    let circuit_opened = last_error
        .as_ref()
        .is_some_and(|error| matches!(error, GatewayError::CircuitOpen(_)));
    state.record_trace(RoutingTrace {
        request_id: request_id.clone(),
        ts_ms: now_ms(),
        model: requested_model.clone(),
        endpoint: endpoint.label().to_string(),
        account: last_candidate.as_ref().map_or_else(
            || "none".to_string(),
            |candidate| candidate.candidate.account.id.clone(),
        ),
        provider: last_candidate.as_ref().map_or_else(
            || "".to_string(),
            |candidate| candidate.candidate.account.provider_id.clone(),
        ),
        status: None,
        total_tokens: 0,
        circuit_opened,
    });
    Err(last_error.unwrap_or(GatewayError::NoAccount(requested_model)))
}

struct StreamState {
    upstream: UpstreamBytes,
    parser: SseParser,
    converter: Option<Box<dyn SseConverter>>,
    passthrough: bool,
    usage_protocol: WireProtocol,
    usage: TokenUsage,
    guard: Option<QuotaGuard>,
    hook: Arc<dyn GatewayHook>,
    hook_ctx: HookContext,
    status: u16,
    price_rate: f64,
    finished: bool,
    key_id: Option<String>,
    model: String,
    provider_id: Option<String>,
    persister: Option<UsagePersister>,
    trace_state: Arc<GatewayState>,
}

impl StreamState {
    async fn next_bytes(&mut self) -> Option<Result<Bytes, std::io::Error>> {
        loop {
            match self.upstream.next().await {
                Some(Ok(chunk)) => {
                    if self.passthrough {
                        for event in self.parser.push(&chunk) {
                            if let Some(value) = event.json()
                                && let Some(observed) =
                                    usage_for_protocol(self.usage_protocol, &value)
                            {
                                self.usage.merge(observed);
                            }
                        }
                        return Some(Ok(chunk));
                    }
                    let events = self.parser.push(&chunk);
                    let mut out = Vec::new();
                    for event in &events {
                        if let Some(value) = event.json()
                            && let Some(observed) = usage_for_protocol(self.usage_protocol, &value)
                        {
                            self.usage.merge(observed);
                        }
                        if let Some(converter) = self.converter.as_mut() {
                            let converted = converter.feed(event);
                            out.extend(encode_events(&converted));
                        }
                    }
                    if !out.is_empty() {
                        return Some(Ok(Bytes::from(out)));
                    }
                }
                Some(Err(error)) => {
                    self.settle(false).await;
                    return Some(Err(std::io::Error::other(error.to_string())));
                }
                None => {
                    if self.finished {
                        return None;
                    }
                    self.finished = true;
                    let mut out = Vec::new();
                    if let Some(event) = self.parser.finish() {
                        if self.passthrough {
                            if let Some(value) = event.json()
                                && let Some(observed) =
                                    usage_for_protocol(self.usage_protocol, &value)
                            {
                                self.usage.merge(observed);
                            }
                        } else if let Some(converter) = self.converter.as_mut() {
                            let converted = converter.feed(&event);
                            out.extend(encode_events(&converted));
                        }
                    }
                    if let Some(converter) = self.converter.as_mut() {
                        let converted = converter.finish();
                        out.extend(encode_events(&converted));
                    }
                    self.settle(true).await;
                    if out.is_empty() {
                        return None;
                    }
                    return Some(Ok(Bytes::from(out)));
                }
            }
        }
    }

    async fn settle(&mut self, success: bool) {
        let total_tokens = self.usage.total();
        if let Some(mut guard) = self.guard.take() {
            if success {
                guard.record_usage(self.usage);
                guard.record_cost(self.price_rate * (total_tokens as f64) / 1_000_000.0);
                guard.settle();
            } else {
                guard.release();
            }
        }
        let _ = self.hook.on_response(&self.hook_ctx, self.status).await;
        if success {
            if let Some(persister) = self.persister.as_ref() {
                persister.record(&UsageRecord {
                    ts_ms: now_ms(),
                    provider_id: self.provider_id.clone(),
                    model: Some(self.model.clone()),
                    protocol: Some(format!("{:?}", self.usage_protocol)),
                    caller_key_id: self.key_id.clone(),
                    prompt_tokens: self.usage.prompt_tokens as i64,
                    completion_tokens: self.usage.completion_tokens as i64,
                    cache_read_tokens: 0,
                    cache_write_tokens: 0,
                    total_tokens: total_tokens as i64,
                    cost_usd: self.price_rate * (total_tokens as f64) / 1_000_000.0,
                    status: Some(self.status as i64),
                    stream: true,
                    latency_ms: None,
                });
            }
            self.trace_state.record_trace(RoutingTrace {
                request_id: self.hook_ctx.request_id.clone(),
                ts_ms: now_ms(),
                model: self.model.clone(),
                endpoint: format!("{:?}", self.usage_protocol),
                account: "stream".to_string(),
                provider: self.provider_id.clone().unwrap_or_default(),
                status: Some(self.status),
                total_tokens,
                circuit_opened: false,
            });
        }
        let _ = self
            .hook
            .on_event(&HookEvent::ResponseFinished {
                request_id: self.hook_ctx.request_id.clone(),
                status: self.status,
                total_tokens,
            })
            .await;
    }
}

/// Encode one event as SSE bytes (helper for tests and plugins).
pub fn sse_bytes(event: Option<&str>, data: &str) -> Bytes {
    encode_event(event, data)
}

/// A single SSE event helper used by tests.
pub fn sse_data_event(data: &str) -> SseEvent {
    SseEvent {
        event: None,
        data: data.to_string(),
        id: None,
    }
}

/// Serve the gateway on `listener` until `shutdown` resolves, with connect
/// info enabled so loopback/LAN policy can inspect the peer address.
pub async fn serve_with_shutdown(
    state: Arc<GatewayState>,
    listener: tokio::net::TcpListener,
    shutdown: impl std::future::Future<Output = ()> + Send + 'static,
) -> Result<(), GatewayError> {
    let app = build_router(state);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown)
    .await
    .map_err(|error| GatewayError::Config(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_protocol_order_matches_go_routing() {
        assert_eq!(
            ClientEndpoint::Gemini.protocol_order(),
            vec![
                WireProtocol::OpenAiChat,
                WireProtocol::GeminiGenerateContent,
                WireProtocol::AnthropicMessages
            ]
        );
        assert_eq!(
            ClientEndpoint::GeminiStream.protocol_order(),
            vec![
                WireProtocol::GeminiGenerateContent,
                WireProtocol::OpenAiChat,
                WireProtocol::AnthropicMessages
            ]
        );
    }

    #[test]
    fn retry_codes_parse_lists_and_ranges() {
        assert_eq!(
            parse_retry_codes(Some("429, 500-502")),
            vec![429, 500, 501, 502]
        );
        assert_eq!(
            parse_retry_codes(Some("")),
            vec![408, 429, 500, 502, 503, 504]
        );
        assert_eq!(parse_retry_codes(None), vec![408, 429, 500, 502, 503, 504]);
    }

    #[test]
    fn bare_model_strips_known_provider_prefixes() {
        let account = Account {
            id: "acme".to_string(),
            provider_id: "acme".to_string(),
            provider_name: "Acme".to_string(),
            protocol: WireProtocol::OpenAiChat,
            base_url: "http://127.0.0.1/v1".to_string(),
            key: String::new(),
            priority: 0,
            weight: 1,
            models: Vec::new(),
        };
        let ids = vec!["acme".to_string(), "other".to_string()];
        assert_eq!(bare_model("acme/gpt-4o", &account, &ids), "gpt-4o");
        assert_eq!(bare_model("other/claude", &account, &ids), "claude");
        assert_eq!(bare_model("gpt-4o", &account, &ids), "gpt-4o");
        assert_eq!(bare_model("unknown/model", &account, &ids), "unknown/model");
    }

    #[test]
    fn models_and_moka_caches_follow_config_and_invalidate() {
        let dir = tempfile::tempdir().expect("tempdir");
        let providers_path = dir.path().join(PROVIDERS_FILE);
        std::fs::write(dir.path().join(SETTINGS_FILE), "{}\n").expect("settings");
        std::fs::write(dir.path().join(CALLER_KEYS_FILE), "[]\n").expect("keys");
        let providers_json = json!({
            "providers": [
                {
                    "id": "p1",
                    "name": "p1",
                    "chat": "http://127.0.0.1:1/v1",
                    "models": ["shared", "only-p1"],
                    "priceRate": 2.5
                },
                {
                    "id": "p2",
                    "name": "p2",
                    "chat": "http://127.0.0.1:2/v1",
                    "models": ["shared"]
                }
            ]
        });
        std::fs::write(&providers_path, providers_json.to_string()).expect("providers");

        let state = GatewayState::from_config_dir(dir.path()).expect("state");
        let ids: Vec<String> = state
            .models()
            .iter()
            .filter_map(|row| row["id"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            ids,
            vec!["auto/shared", "p1/shared", "p1/only-p1", "p2/shared"]
        );

        assert_eq!(state.price_rate_for("p1", "shared"), 2.5);
        assert_eq!(state.price_rate_for("p2", "shared"), 1.0);
        state.pricing_cache.insert("p1:shared".to_string(), 99.0);
        assert_eq!(state.price_rate_for("p1", "shared"), 99.0);
        let _ = state.candidates_for(ClientEndpoint::Chat, "shared");
        assert!(state.active_cache.get("Chat:shared").is_some());

        state.invalidate_caches();
        assert!(state.active_cache.get("Chat:shared").is_none());
        assert!(state.pricing_cache.get("p1:shared").is_none());
        assert_eq!(state.price_rate_for("p1", "shared"), 2.5);

        // Changing a config file invalidates pricing and active-channel caches.
        let _ = state.candidates_for(ClientEndpoint::Chat, "shared");
        state.pricing_cache.insert("p1:shared".to_string(), 42.0);
        let mut changed = providers_json.to_string();
        changed.push('\n');
        std::fs::write(&providers_path, changed).expect("rewrite providers");
        state.refresh_caches_if_config_changed();
        assert!(state.active_cache.get("Chat:shared").is_none());
        assert!(state.pricing_cache.get("p1:shared").is_none());
        assert_eq!(state.price_rate_for("p1", "shared"), 2.5);
    }

    #[test]
    fn plugin_providers_json_hot_reload_rebuilds_pools_and_authorizer() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(SETTINGS_FILE), "{}\n").expect("settings");
        std::fs::write(dir.path().join(PROVIDERS_FILE), r#"{"providers":[]}"#).expect("providers");
        std::fs::write(dir.path().join(CALLER_KEYS_FILE), "[]\n").expect("keys");
        let state = GatewayState::from_config_dir(dir.path()).expect("state");
        assert!(state.models().is_empty());
        assert!(!state.reload_config().expect("noop reload"));

        std::fs::write(
            dir.path().join("plugin-providers.json"),
            json!([{"id": "plug", "chat": "http://127.0.0.1:9/v1", "models": ["pm"]}]).to_string(),
        )
        .expect("plugin providers");
        assert!(state.reload_config().expect("reload"));
        let ids: Vec<String> = state
            .models()
            .iter()
            .filter_map(|row| row["id"].as_str().map(str::to_string))
            .collect();
        assert!(ids.contains(&"plug/pm".to_string()), "ids={ids:?}");
        assert!(!state.candidates_for(ClientEndpoint::Chat, "pm").is_empty());
        assert!(!state.reload_config().expect("second reload"));

        std::fs::write(
            dir.path().join(CALLER_KEYS_FILE),
            r#"[{"id":"k1","lan":false,"name":"K","secret":"s1"}]"#,
        )
        .expect("keys2");
        assert!(state.reload_config().expect("reload keys"));
        let ctx = state
            .authorize_presented(Some("s1"), true)
            .expect("new key accepted after reload");
        assert_eq!(ctx.key_id.as_deref(), Some("k1"));
    }

    #[test]
    fn routing_trace_buffer_is_bounded_and_redacted() {
        let mut buffer = RoutingTraceBuffer::default();
        assert!(buffer.is_empty());
        for index in 0..250u32 {
            buffer.record(RoutingTrace {
                request_id: format!("req-{index}"),
                ts_ms: 1_700_000_000_000 + index as i64,
                model: "gpt-4o".to_string(),
                endpoint: "chat".to_string(),
                account: "provider#key".to_string(),
                provider: "provider".to_string(),
                status: Some(200),
                total_tokens: 10,
                circuit_opened: index == 249,
            });
        }
        let recent = buffer.recent();
        assert_eq!(recent.len(), RoutingTraceBuffer::MAX);
        assert_eq!(recent.len(), 200);
        // Newest first, and the oldest entries dropped.
        assert_eq!(recent[0].request_id, "req-249");
        assert!(recent.iter().all(|trace| trace.request_id != "req-0"));
        let state = GatewayState::from_parts(
            Settings::default(),
            ProvidersConfig::default(),
            Vec::new(),
            BreakerConfig::default(),
        );
        state.record_trace(RoutingTrace {
            request_id: "req-x".to_string(),
            ts_ms: 1,
            model: "m".to_string(),
            endpoint: "chat".to_string(),
            account: "a".to_string(),
            provider: "p".to_string(),
            status: Some(200),
            total_tokens: 1,
            circuit_opened: false,
        });
        assert_eq!(state.recent_traces().len(), 1);
        // A trace never carries a request body or key material.
        let trace = state.recent_traces().remove(0);
        assert!(!format!("{trace:?}").contains("body"));
    }
}
