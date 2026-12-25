//! Account pool selection (priority layers + weighted round-robin) and the
//! exponential-backoff circuit breaker.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use magpie_core::Provider;

use crate::WireProtocol;

/// One selectable upstream account (a provider key or a named extra key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    /// Stable id (`provider` or `provider#key-name`).
    pub id: String,
    /// Owning provider id.
    pub provider_id: String,
    /// Owning provider display name.
    pub provider_name: String,
    /// Protocol this account serves.
    pub protocol: WireProtocol,
    /// Base URL for that protocol.
    pub base_url: String,
    /// API key (never logged).
    pub key: String,
    /// Lower priority layers are tried first.
    pub priority: u32,
    /// Relative weight inside a priority layer.
    pub weight: u32,
    /// Advertised model ids; empty means any model.
    pub models: Vec<String>,
}

impl Account {
    /// Whether this account can serve `model`.
    ///
    /// A provider's model list matches exact ids; `provider/model` and
    /// `*` wildcards are accepted too.
    pub fn supports_model(&self, model: &str) -> bool {
        if self.models.is_empty() {
            return true;
        }
        self.models.iter().any(|candidate| {
            candidate == "*"
                || candidate == model
                || candidate == &format!("{}/*", self.provider_id)
                || model
                    .strip_prefix(&format!("{}/", self.provider_id))
                    .is_some_and(|bare| candidate == bare)
        })
    }
}

/// Build the accounts for one protocol from the providers document.
pub fn accounts_from_providers(providers: &[Provider], protocol: WireProtocol) -> Vec<Account> {
    let mut accounts = Vec::new();
    for provider in providers {
        if provider.is_off() || provider.hidden.unwrap_or(false) {
            continue;
        }
        let base_url = match protocol {
            WireProtocol::OpenAiChat => provider.chat_base(),
            WireProtocol::OpenAiResponses => provider.responses_base(),
            WireProtocol::AnthropicMessages => provider.anthropic_base(),
            WireProtocol::GeminiGenerateContent => provider.gemini_base(),
        };
        let Some(base_url) = base_url else {
            continue;
        };
        let provider_id = provider.id.clone().unwrap_or_default();
        if provider_id.is_empty() {
            continue;
        }
        let provider_name = provider.name.clone().unwrap_or_else(|| provider_id.clone());
        let models = provider.model_ids();
        let base_weight = provider.key_weight.unwrap_or(1).max(1) as u32;

        let primary_key = provider.api_key().to_string();
        if !primary_key.is_empty() || provider.keys.as_ref().is_none_or(Vec::is_empty) {
            accounts.push(Account {
                id: provider_id.clone(),
                provider_id: provider_id.clone(),
                provider_name: provider_name.clone(),
                protocol,
                base_url: base_url.trim_end_matches('/').to_string(),
                key: primary_key,
                priority: 0,
                weight: base_weight,
                models: models.clone(),
            });
        }

        if let Some(keys) = provider.keys.as_ref() {
            for (index, item) in keys.iter().enumerate() {
                let Some(key) = item.get("key").and_then(Value::as_str) else {
                    continue;
                };
                if key.is_empty() || item.get("off").and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                let name = item
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|name| !name.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("key{}", index + 1));
                let weight = item
                    .get("weight")
                    .and_then(Value::as_i64)
                    .unwrap_or(base_weight as i64)
                    .max(1) as u32;
                accounts.push(Account {
                    id: format!("{provider_id}#{name}"),
                    provider_id: provider_id.clone(),
                    provider_name: provider_name.clone(),
                    protocol,
                    base_url: base_url.trim_end_matches('/').to_string(),
                    key: key.to_string(),
                    priority: 0,
                    weight,
                    models: models.clone(),
                });
            }
        }
    }
    accounts
}

/// Account pool with priority layers and weighted round-robin rotation.
#[derive(Debug, Clone)]
pub struct AccountPool {
    accounts: Vec<Account>,
    counter: Arc<AtomicU64>,
}

impl AccountPool {
    /// Build a pool from accounts.
    pub fn new(accounts: Vec<Account>) -> Self {
        Self {
            accounts,
            counter: Arc::new(AtomicU64::new(0)),
        }
    }

    /// All accounts in insertion order.
    pub fn accounts(&self) -> &[Account] {
        &self.accounts
    }

    /// Whether the pool has no accounts.
    pub fn is_empty(&self) -> bool {
        self.accounts.is_empty()
    }

    /// Candidate accounts for `model` in attempt order.
    ///
    /// Accounts in the lowest priority layer are ordered by a weighted
    /// round-robin ring (each account repeated `weight` times); higher
    /// priority numbers follow in ascending order. Accounts whose id is in
    /// `excluded` are skipped.
    pub fn candidates(&self, model: &str, excluded: &[String]) -> Vec<Account> {
        let mut eligible: Vec<Account> = self
            .accounts
            .iter()
            .filter(|account| !excluded.contains(&account.id) && account.supports_model(model))
            .cloned()
            .collect();
        eligible.sort_by_key(|account| account.priority);
        let Some(first) = eligible.first() else {
            return eligible;
        };
        let layer_priority = first.priority;
        let layer: Vec<Account> = eligible
            .iter()
            .filter(|account| account.priority == layer_priority)
            .cloned()
            .collect();
        let rest: Vec<Account> = eligible
            .into_iter()
            .filter(|account| account.priority != layer_priority)
            .collect();

        let mut ring: Vec<Account> = Vec::new();
        for account in &layer {
            for _ in 0..account.weight.max(1) {
                ring.push(account.clone());
            }
        }
        let start = (self.counter.fetch_add(1, Ordering::Relaxed) as usize) % ring.len();
        let mut ordered: Vec<Account> = Vec::with_capacity(ring.len());
        for offset in 0..ring.len() {
            let account = ring[(start + offset) % ring.len()].clone();
            if !ordered.iter().any(|seen| seen.id == account.id) {
                ordered.push(account);
            }
        }
        ordered.extend(rest);
        ordered
    }
}

/// Circuit breaker configuration.
#[derive(Debug, Clone, Copy)]
pub struct BreakerConfig {
    /// Consecutive failures that open a breaker.
    pub failure_threshold: u32,
    /// First open duration; doubles per extra failure.
    pub base_backoff: Duration,
    /// Maximum open duration.
    pub max_backoff: Duration,
}

impl Default for BreakerConfig {
    fn default() -> Self {
        Self {
            failure_threshold: 3,
            base_backoff: Duration::from_millis(500),
            max_backoff: Duration::from_secs(30),
        }
    }
}

#[derive(Debug, Default)]
struct BreakerState {
    consecutive_failures: u32,
    open_until: Option<Instant>,
    half_open_in_flight: bool,
}

/// Per-account circuit breaker with exponential backoff and a single
/// half-open probe after the open duration elapses.
#[derive(Debug, Clone)]
pub struct CircuitBreaker {
    config: BreakerConfig,
    states: Arc<Mutex<HashMap<String, BreakerState>>>,
}

impl CircuitBreaker {
    /// Create a breaker with the given configuration.
    pub fn new(config: BreakerConfig) -> Self {
        Self {
            config,
            states: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Whether an attempt may be made against `account_id` at `now`.
    ///
    /// Once the open duration elapses, exactly one half-open probe is
    /// allowed; other callers wait for its outcome.
    pub fn allow(&self, account_id: &str, now: Instant) -> bool {
        let Ok(mut states) = self.states.lock() else {
            return true;
        };
        let Some(state) = states.get_mut(account_id) else {
            return true;
        };
        match state.open_until {
            None => true,
            Some(until) if now < until => false,
            Some(_) => {
                if state.half_open_in_flight {
                    false
                } else {
                    state.half_open_in_flight = true;
                    true
                }
            }
        }
    }

    /// Record a successful request; closes the breaker and clears failures.
    pub fn record_success(&self, account_id: &str) {
        if let Ok(mut states) = self.states.lock() {
            states.remove(account_id);
        }
    }

    /// Record a failed request. Returns `true` when this failure opened the
    /// breaker.
    pub fn record_failure(&self, account_id: &str, now: Instant) -> bool {
        let Ok(mut states) = self.states.lock() else {
            return false;
        };
        let state = states.entry(account_id.to_string()).or_default();
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
        state.half_open_in_flight = false;
        if state.consecutive_failures < self.config.failure_threshold {
            return false;
        }
        let exponent = state
            .consecutive_failures
            .saturating_sub(self.config.failure_threshold)
            .min(20);
        let multiplier = 1u32.checked_shl(exponent).unwrap_or(u32::MAX);
        let backoff = self
            .config
            .base_backoff
            .saturating_mul(multiplier)
            .min(self.config.max_backoff);
        state.open_until = Some(now + backoff);
        true
    }

    /// Whether the breaker is currently open at `now`.
    pub fn is_open(&self, account_id: &str, now: Instant) -> bool {
        self.states
            .lock()
            .ok()
            .and_then(|states| states.get(account_id).map(|state| state.open_until))
            .flatten()
            .is_some_and(|until| now < until)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn account(id: &str, priority: u32, weight: u32, models: &[&str]) -> Account {
        Account {
            id: id.to_string(),
            provider_id: id.to_string(),
            provider_name: id.to_string(),
            protocol: WireProtocol::OpenAiChat,
            base_url: "http://127.0.0.1:1/v1".to_string(),
            key: "synthetic".to_string(),
            priority,
            weight,
            models: models.iter().map(|m| (*m).to_string()).collect(),
        }
    }

    #[test]
    fn priority_layers_are_respected() {
        let pool = AccountPool::new(vec![
            account("low", 1, 1, &[]),
            account("high-a", 0, 1, &[]),
            account("high-b", 0, 1, &[]),
        ]);
        let order = pool.candidates("any-model", &[]);
        let ids: Vec<&str> = order.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids.len(), 3);
        assert!(ids[..2].contains(&"high-a") && ids[..2].contains(&"high-b"));
        assert_eq!(ids[2], "low");
    }

    #[test]
    fn weighted_round_robin_rotates_and_skips_excluded() {
        let pool = AccountPool::new(vec![
            account("a", 0, 2, &["model-x"]),
            account("b", 0, 1, &["model-x"]),
        ]);
        let first = pool.candidates("model-x", &[]);
        let second = pool.candidates("model-x", &[]);
        let third = pool.candidates("model-x", &[]);
        let first_ids: Vec<&str> = first.iter().map(|a| a.id.as_str()).collect();
        let second_ids: Vec<&str> = second.iter().map(|a| a.id.as_str()).collect();
        let third_ids: Vec<&str> = third.iter().map(|a| a.id.as_str()).collect();
        // Ring is [a, a, b]; starts at 0, 1, 2 across calls.
        assert_eq!(first_ids, vec!["a", "b"]);
        assert_eq!(second_ids, vec!["a", "b"]);
        assert_eq!(third_ids, vec!["b", "a"]);

        let excluded = vec!["a".to_string()];
        let remaining: Vec<String> = pool
            .candidates("model-x", &excluded)
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(remaining, vec!["b".to_string()]);
    }

    #[test]
    fn model_matching_handles_wildcards_and_prefixes() {
        let provider = account("prov", 0, 1, &["gpt-4o", "claude-*"]);
        assert!(provider.supports_model("gpt-4o"));
        assert!(provider.supports_model("prov/gpt-4o"));
        assert!(!provider.supports_model("other"));
        let wildcard = account("w", 0, 1, &["*"]);
        assert!(wildcard.supports_model("anything"));
        let open = account("open", 0, 1, &[]);
        assert!(open.supports_model("anything"));
    }

    #[test]
    fn breaker_opens_after_threshold_with_exponential_backoff() {
        let breaker = CircuitBreaker::new(BreakerConfig {
            failure_threshold: 2,
            base_backoff: Duration::from_millis(100),
            max_backoff: Duration::from_millis(250),
        });
        let t0 = Instant::now();
        assert!(breaker.allow("acct", t0));
        assert!(!breaker.record_failure("acct", t0));
        assert!(breaker.allow("acct", t0));
        assert!(breaker.record_failure("acct", t0));
        assert!(breaker.is_open("acct", t0 + Duration::from_millis(50)));
        assert!(!breaker.allow("acct", t0 + Duration::from_millis(50)));

        // After the base backoff, one half-open probe is allowed.
        let t1 = t0 + Duration::from_millis(150);
        assert!(breaker.allow("acct", t1));
        assert!(!breaker.allow("acct", t1), "only one half-open probe");
        // Probe fails: backoff doubles (200ms) and stays capped.
        assert!(breaker.record_failure("acct", t1));
        assert!(!breaker.allow("acct", t1 + Duration::from_millis(150)));
        assert!(breaker.allow("acct", t1 + Duration::from_millis(250)));

        // A successful probe closes the breaker.
        breaker.record_success("acct");
        assert!(breaker.allow("acct", t1));
        assert!(!breaker.is_open("acct", t1));
    }

    #[test]
    fn accounts_from_providers_expands_named_keys() {
        let provider: Provider = serde_json::from_value(serde_json::json!({
            "id": "acme",
            "name": "Acme",
            "key": "primary-secret",
            "chat": "http://127.0.0.1:9000/v1/",
            "models": ["m1"],
            "keys": [
                {"name": "second", "key": "second-secret", "weight": 3},
                {"name": "disabled", "key": "off-secret", "off": true}
            ]
        }))
        .expect("provider");
        let accounts = accounts_from_providers(&[provider], WireProtocol::OpenAiChat);
        assert_eq!(accounts.len(), 2);
        assert_eq!(accounts[0].id, "acme");
        assert_eq!(accounts[0].base_url, "http://127.0.0.1:9000/v1");
        assert_eq!(accounts[1].id, "acme#second");
        assert_eq!(accounts[1].weight, 3);
        assert!(accounts_from_providers(&[], WireProtocol::AnthropicMessages).is_empty());
    }
}
