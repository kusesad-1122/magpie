//! Quota reservation ledger and RAII settlement guards.
//!
//! Every gateway request reserves an estimated token budget before talking to
//! an upstream. The returned [`QuotaGuard`] settles the real usage on success
//! and, when dropped without settling (client disconnect, timeout, task
//! cancellation), automatically releases the reservation and the in-flight
//! concurrency slot.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use magpie_core::GatewayError;

use crate::usage::TokenUsage;

/// Snapshot of one caller key's quota state.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LedgerSnapshot {
    /// Settled tokens used in the current window.
    pub used_tokens: u64,
    /// Tokens currently reserved by in-flight requests.
    pub reserved_tokens: u64,
    /// In-flight request count (concurrency slot usage).
    pub in_flight: u64,
    /// Settled request count.
    pub requests: u64,
    /// Prompt tokens settled.
    pub prompt_tokens: u64,
    /// Completion tokens settled.
    pub completion_tokens: u64,
    /// Estimated cost in USD settled.
    pub cost_usd: f64,
}

#[derive(Debug, Default, Clone)]
struct KeyState {
    used_tokens: u64,
    reserved_tokens: u64,
    in_flight: u64,
    requests: u64,
    prompt_tokens: u64,
    completion_tokens: u64,
    cost_usd: f64,
}

/// Shared token ledger keyed by caller key id (or `"local"`).
#[derive(Debug, Clone)]
pub struct Ledger {
    inner: Arc<Mutex<HashMap<String, KeyState>>>,
    limit_tokens: Option<u64>,
}

impl Ledger {
    /// Create a ledger with an optional per-key token limit.
    pub fn new(limit_tokens: Option<u64>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
            limit_tokens,
        }
    }

    /// Reserve `tokens` for `key_id`, returning a guard that settles or
    /// releases on drop.
    pub fn reserve(&self, key_id: &str, tokens: u64) -> Result<QuotaGuard, GatewayError> {
        let mut guard = self
            .inner
            .lock()
            .map_err(|_| GatewayError::QuotaExceeded("ledger lock poisoned".to_string()))?;
        let state = guard.entry(key_id.to_string()).or_default();
        if let Some(limit) = self.limit_tokens
            && state.used_tokens + state.reserved_tokens + tokens > limit
        {
            return Err(GatewayError::QuotaExceeded(format!(
                "key {key_id} would exceed its token limit"
            )));
        }
        state.reserved_tokens += tokens;
        state.in_flight += 1;
        drop(guard);
        Ok(QuotaGuard {
            ledger: self.clone(),
            key_id: key_id.to_string(),
            reserved: tokens,
            settled: false,
            usage: TokenUsage::default(),
            cost_usd: 0.0,
        })
    }

    /// Snapshot of one key's state.
    pub fn snapshot(&self, key_id: &str) -> LedgerSnapshot {
        let Ok(guard) = self.inner.lock() else {
            return LedgerSnapshot::default();
        };
        let state = guard.get(key_id).cloned().unwrap_or_default();
        LedgerSnapshot {
            used_tokens: state.used_tokens,
            reserved_tokens: state.reserved_tokens,
            in_flight: state.in_flight,
            requests: state.requests,
            prompt_tokens: state.prompt_tokens,
            completion_tokens: state.completion_tokens,
            cost_usd: state.cost_usd,
        }
    }

    /// Total in-flight requests across all keys.
    pub fn total_in_flight(&self) -> u64 {
        self.inner
            .lock()
            .map(|guard| guard.values().map(|state| state.in_flight).sum())
            .unwrap_or(0)
    }

    /// Aggregate snapshot across all keys.
    pub fn total_snapshot(&self) -> LedgerSnapshot {
        let Ok(guard) = self.inner.lock() else {
            return LedgerSnapshot::default();
        };
        let mut total = LedgerSnapshot::default();
        for state in guard.values() {
            total.used_tokens += state.used_tokens;
            total.reserved_tokens += state.reserved_tokens;
            total.in_flight += state.in_flight;
            total.requests += state.requests;
            total.prompt_tokens += state.prompt_tokens;
            total.completion_tokens += state.completion_tokens;
            total.cost_usd += state.cost_usd;
        }
        total
    }

    fn release(&self, key_id: &str, reserved: u64) {
        if let Ok(mut guard) = self.inner.lock() {
            let state = guard.entry(key_id.to_string()).or_default();
            state.reserved_tokens = state.reserved_tokens.saturating_sub(reserved);
            state.in_flight = state.in_flight.saturating_sub(1);
        }
    }

    fn settle(&self, key_id: &str, reserved: u64, usage: TokenUsage, cost_usd: f64) {
        if let Ok(mut guard) = self.inner.lock() {
            let state = guard.entry(key_id.to_string()).or_default();
            state.reserved_tokens = state.reserved_tokens.saturating_sub(reserved);
            state.in_flight = state.in_flight.saturating_sub(1);
            state.used_tokens += usage.total();
            state.requests += 1;
            state.prompt_tokens += usage.prompt_tokens;
            state.completion_tokens += usage.completion_tokens;
            state.cost_usd += cost_usd;
        }
    }
}

/// RAII guard for one reserved request.
#[derive(Debug)]
pub struct QuotaGuard {
    ledger: Ledger,
    key_id: String,
    reserved: u64,
    settled: bool,
    usage: TokenUsage,
    cost_usd: f64,
}

impl QuotaGuard {
    /// Record token usage observed while the request ran.
    pub fn record_usage(&mut self, usage: TokenUsage) {
        self.usage.merge(usage);
    }

    /// Record the estimated cost of the request.
    pub fn record_cost(&mut self, cost_usd: f64) {
        self.cost_usd = cost_usd;
    }

    /// Settle real usage and release the reservation and concurrency slot.
    pub fn settle(mut self) {
        self.ledger
            .settle(&self.key_id, self.reserved, self.usage, self.cost_usd);
        self.settled = true;
    }

    /// Release the reservation without charging usage.
    pub fn release(mut self) {
        self.ledger.release(&self.key_id, self.reserved);
        self.settled = true;
    }
}

impl Drop for QuotaGuard {
    fn drop(&mut self) {
        if !self.settled {
            self.ledger.release(&self.key_id, self.reserved);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_guard_releases_reservation_and_slot() {
        let ledger = Ledger::new(None);
        let guard = ledger.reserve("key-a", 500).expect("reserve");
        assert_eq!(ledger.snapshot("key-a").reserved_tokens, 500);
        assert_eq!(ledger.snapshot("key-a").in_flight, 1);
        drop(guard);
        let snapshot = ledger.snapshot("key-a");
        assert_eq!(snapshot.reserved_tokens, 0);
        assert_eq!(snapshot.in_flight, 0);
        assert_eq!(snapshot.used_tokens, 0);
        assert_eq!(snapshot.requests, 0);
    }

    #[test]
    fn settle_records_actual_usage_and_clears_reservation() {
        let ledger = Ledger::new(None);
        let mut guard = ledger.reserve("key-b", 1000).expect("reserve");
        guard.record_usage(TokenUsage {
            prompt_tokens: 100,
            completion_tokens: 50,
            total_tokens: 150,
            ..TokenUsage::default()
        });
        guard.record_cost(0.25);
        guard.settle();
        let snapshot = ledger.snapshot("key-b");
        assert_eq!(snapshot.reserved_tokens, 0);
        assert_eq!(snapshot.in_flight, 0);
        assert_eq!(snapshot.used_tokens, 150);
        assert_eq!(snapshot.prompt_tokens, 100);
        assert_eq!(snapshot.completion_tokens, 50);
        assert_eq!(snapshot.requests, 1);
        assert!((snapshot.cost_usd - 0.25).abs() < 1e-12);
    }

    #[test]
    fn token_limit_rejects_over_reservation() {
        let ledger = Ledger::new(Some(1000));
        let first = ledger.reserve("key-c", 600).expect("first");
        let error = ledger.reserve("key-c", 500).expect_err("limit");
        assert!(matches!(error, GatewayError::QuotaExceeded(_)));
        drop(first);
        let second = ledger.reserve("key-c", 500).expect("after release");
        second.release();
        assert_eq!(ledger.total_in_flight(), 0);
    }

    #[test]
    fn total_snapshot_aggregates_keys() {
        let ledger = Ledger::new(None);
        let mut a = ledger.reserve("a", 10).expect("a");
        let b = ledger.reserve("b", 20).expect("b");
        a.record_usage(TokenUsage {
            prompt_tokens: 5,
            completion_tokens: 5,
            total_tokens: 10,
            ..TokenUsage::default()
        });
        a.settle();
        b.release();
        let total = ledger.total_snapshot();
        assert_eq!(total.requests, 1);
        assert_eq!(total.used_tokens, 10);
        assert_eq!(total.in_flight, 0);
    }
}
