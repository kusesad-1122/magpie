//! Caller authentication, LAN gating and hot-path caching.
//!
//! Mirrors the gateway's caller-key checks: loopback callers are allowed by
//! default, `localKey` requires the local secret or an enabled caller key,
//! LAN callers require `lan` sharing plus a caller key marked `lan`, and
//! disabled keys are refused. Decisions are cached in a `moka` cache keyed by
//! a SHA-256 digest of the presented secret (never the raw secret).

use std::sync::Arc;
use std::time::Duration;

use moka::sync::Cache;
use sha2::{Digest, Sha256};

use magpie_core::{CallerKey, GatewayError, Settings};

/// Authenticated caller identity for one request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthContext {
    /// Caller key id, or `"local"` for the local secret.
    pub key_id: Option<String>,
    /// Caller key display name.
    pub key_name: Option<String>,
    /// Whether the request arrived on loopback.
    pub is_local: bool,
    /// Whether the caller may administer the gateway.
    pub is_admin: bool,
}

/// Authentication policy derived from settings and `caller-keys.json`.
#[derive(Debug, Clone)]
pub struct AuthPolicy {
    /// Settings `localKey`: loopback callers must present a key.
    pub local_key: bool,
    /// Settings `lan`: share the gateway on the local network.
    pub lan: bool,
    /// Settings `lanKey`: the local secret written into wired agents.
    pub local_key_secret: Option<String>,
    /// Enabled caller keys.
    pub keys: Vec<CallerKey>,
}

impl AuthPolicy {
    /// Build a policy from loaded settings and caller keys.
    pub fn from_settings(settings: &Settings, keys: Vec<CallerKey>) -> Self {
        Self {
            local_key: settings.local_key.unwrap_or(false),
            lan: settings.lan.unwrap_or(false),
            local_key_secret: settings.lan_key.clone().filter(|secret| !secret.is_empty()),
            keys,
        }
    }

    /// Authorize one request. `presented` is the bearer secret extracted from
    /// headers or query parameters; `is_local` says whether the peer is on
    /// loopback.
    pub fn authorize(
        &self,
        presented: Option<&str>,
        is_local: bool,
    ) -> Result<AuthContext, GatewayError> {
        if let Some(key) =
            presented.and_then(|secret| self.keys.iter().find(|key| key.matches_secret(secret)))
        {
            if key.is_disabled() {
                return Err(GatewayError::Unauthorized(
                    "caller key is disabled".to_string(),
                ));
            }
            if !is_local && !(self.lan && key.lan) {
                return Err(GatewayError::Forbidden(
                    "caller key is not allowed from the local network".to_string(),
                ));
            }
            return Ok(AuthContext {
                key_id: Some(key.id.clone()),
                key_name: Some(key.name.clone()),
                is_local,
                is_admin: key.is_admin(),
            });
        }

        if is_local {
            if self.local_key {
                if let (Some(expected), Some(presented)) = (&self.local_key_secret, presented)
                    && constant_time_eq(expected.as_bytes(), presented.as_bytes())
                {
                    return Ok(AuthContext {
                        key_id: Some("local".to_string()),
                        key_name: Some("local".to_string()),
                        is_local: true,
                        is_admin: true,
                    });
                }
                return Err(GatewayError::Unauthorized(
                    "a local caller key is required".to_string(),
                ));
            }
            return Ok(AuthContext {
                key_id: None,
                key_name: None,
                is_local: true,
                is_admin: true,
            });
        }

        if !self.lan {
            return Err(GatewayError::Forbidden(
                "LAN sharing is disabled".to_string(),
            ));
        }
        Err(GatewayError::Unauthorized(
            "a caller key is required".to_string(),
        ))
    }
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for (a, b) in left.iter().zip(right.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

fn cache_key(presented: Option<&str>, is_local: bool) -> String {
    let mut hasher = Sha256::new();
    hasher.update(if is_local {
        &b"local:"[..]
    } else {
        &b"remote:"[..]
    });
    if let Some(secret) = presented {
        hasher.update(secret.as_bytes());
    }
    let digest = hasher.finalize();
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{byte:02x}");
    }
    out
}

#[derive(Debug, Clone)]
enum AuthDecision {
    Allow(AuthContext),
    Deny { status: u16, message: String },
}

impl AuthDecision {
    fn into_result(self) -> Result<AuthContext, GatewayError> {
        match self {
            AuthDecision::Allow(ctx) => Ok(ctx),
            AuthDecision::Deny { status, message } => match status {
                401 => Err(GatewayError::Unauthorized(message)),
                403 => Err(GatewayError::Forbidden(message)),
                _ => Err(GatewayError::Unauthorized(message)),
            },
        }
    }
}

/// Cached authorizer for the hot request path.
#[derive(Debug, Clone)]
pub struct Authorizer {
    policy: Arc<AuthPolicy>,
    cache: Cache<String, AuthDecision>,
}

impl Authorizer {
    /// Build an authorizer with a 30-second, 1024-entry decision cache.
    pub fn new(policy: AuthPolicy) -> Self {
        let cache = Cache::builder()
            .max_capacity(1024)
            .time_to_live(Duration::from_secs(30))
            .build();
        Self {
            policy: Arc::new(policy),
            cache,
        }
    }

    /// Authorize one request, consulting the cache first.
    pub fn authorize(
        &self,
        presented: Option<&str>,
        is_local: bool,
    ) -> Result<AuthContext, GatewayError> {
        let key = cache_key(presented, is_local);
        if let Some(decision) = self.cache.get(&key) {
            return decision.into_result();
        }
        let result = self.policy.authorize(presented, is_local);
        let decision = match &result {
            Ok(ctx) => AuthDecision::Allow(ctx.clone()),
            Err(error) => AuthDecision::Deny {
                status: error.status_code(),
                message: error.to_string(),
            },
        };
        self.cache.insert(key, decision);
        result
    }

    /// Drop every cached decision (call after editing `caller-keys.json`).
    pub fn invalidate(&self) {
        self.cache.invalidate_all();
    }

    /// Borrow the underlying policy.
    pub fn policy(&self) -> &AuthPolicy {
        &self.policy
    }
}

/// Extract a presented secret from request headers or a `key` query value.
pub fn extract_secret(
    authorization: Option<&str>,
    x_api_key: Option<&str>,
    x_goog_api_key: Option<&str>,
    query_key: Option<&str>,
) -> Option<String> {
    if let Some(value) = authorization {
        let trimmed = value.trim();
        if let Some(token) = trimmed
            .strip_prefix("Bearer ")
            .or_else(|| trimmed.strip_prefix("bearer "))
        {
            let token = token.trim();
            if !token.is_empty() {
                return Some(token.to_string());
            }
        } else if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    x_api_key
        .or(x_goog_api_key)
        .or(query_key)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: &str, secret: &str, lan: bool) -> CallerKey {
        CallerKey {
            id: id.to_string(),
            lan,
            name: id.to_string(),
            secret: secret.to_string(),
            extra: Default::default(),
        }
    }

    fn policy(local_key: bool, lan: bool, keys: Vec<CallerKey>) -> AuthPolicy {
        AuthPolicy {
            local_key,
            lan,
            local_key_secret: Some("local-secret-value".to_string()),
            keys,
        }
    }

    #[test]
    fn loopback_allowed_without_key_by_default() {
        let policy = policy(false, false, vec![]);
        let ctx = policy.authorize(None, true).expect("local");
        assert!(ctx.is_local);
        assert!(ctx.key_id.is_none());
        assert!(ctx.is_admin);
    }

    #[test]
    fn local_key_setting_requires_secret_on_loopback() {
        let policy = policy(true, false, vec![]);
        assert!(matches!(
            policy.authorize(None, true),
            Err(GatewayError::Unauthorized(_))
        ));
        assert!(matches!(
            policy.authorize(Some("wrong"), true),
            Err(GatewayError::Unauthorized(_))
        ));
        let ctx = policy
            .authorize(Some("local-secret-value"), true)
            .expect("local secret");
        assert_eq!(ctx.key_id.as_deref(), Some("local"));
    }

    #[test]
    fn lan_requires_sharing_and_lan_key() {
        let keys = vec![
            key("lan-key", "lan-secret-value", true),
            key("local-only", "local-only-secret", false),
        ];
        let disabled = policy(false, false, keys.clone());
        assert!(matches!(
            disabled.authorize(Some("lan-secret-value"), false),
            Err(GatewayError::Forbidden(_))
        ));

        let shared = policy(false, true, keys);
        let ctx = shared
            .authorize(Some("lan-secret-value"), false)
            .expect("lan key");
        assert_eq!(ctx.key_id.as_deref(), Some("lan-key"));
        assert!(!ctx.is_local);
        assert!(matches!(
            shared.authorize(Some("local-only-secret"), false),
            Err(GatewayError::Forbidden(_))
        ));
        assert!(matches!(
            shared.authorize(Some("missing"), false),
            Err(GatewayError::Unauthorized(_))
        ));
    }

    #[test]
    fn disabled_keys_are_refused() {
        let mut disabled = key("off-key", "disabled-secret", true);
        disabled
            .extra
            .insert("off".to_string(), serde_json::Value::Bool(true));
        let policy = policy(false, true, vec![disabled]);
        assert!(matches!(
            policy.authorize(Some("disabled-secret"), true),
            Err(GatewayError::Unauthorized(_))
        ));
    }

    #[test]
    fn authorizer_caches_decisions_and_invalidates() {
        let authorizer = Authorizer::new(policy(false, false, vec![]));
        assert!(authorizer.authorize(None, true).is_ok());
        assert!(authorizer.authorize(None, false).is_err());
        authorizer.invalidate();
        assert!(authorizer.authorize(Some("anything"), false).is_err());
    }

    #[test]
    fn extract_secret_supports_all_header_styles() {
        assert_eq!(
            extract_secret(Some("Bearer abc"), None, None, None).as_deref(),
            Some("abc")
        );
        assert_eq!(
            extract_secret(None, Some("x-key"), None, None).as_deref(),
            Some("x-key")
        );
        assert_eq!(
            extract_secret(None, None, Some("goog"), None).as_deref(),
            Some("goog")
        );
        assert_eq!(
            extract_secret(None, None, None, Some("query")).as_deref(),
            Some("query")
        );
        assert!(extract_secret(None, None, None, None).is_none());
    }
}
