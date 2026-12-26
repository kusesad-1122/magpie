//! Embedded Web UI and REST API for MagpieRS (Phase 4).
//!
//! Mirrors `internal/settingsapi`, `internal/usageapi`, `internal/artifact`,
//! `internal/signinpage` and `internal/browserext` without starting any
//! WebKit/WKWebView process: the browser is strictly a client. The router is
//! served on an explicit loopback listener (`magpie-rs web --listen`).
//!
//! Security layers:
//! - loopback Host allow-list (400 otherwise),
//! - cross-site Origin / `Sec-Fetch-Site` rejection on state-changing methods,
//! - local key (`web.key`, 0600) or enabled caller-key Bearer auth for /api/*,
//! - CSP + `no-referrer` + `nosniff` on artifact previews/shares/sign-in page.

pub mod api;
pub mod assets;
pub mod guard;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::middleware;
use axum::routing::{get, post};
use magpie_storage::write_atomic_private;
use sha2::{Digest, Sha256};

/// Upstream static asset directory shipped with the Go app.
pub const UPSTREAM_ASSETS_DIR: &str = "internal/gui/assets";

/// Errors returned by web state setup or serving.
#[derive(Debug, thiserror::Error)]
pub enum WebError {
    /// Filesystem failure while preparing the config directory.
    #[error("io error: {0}")]
    Io(String),
    /// Listener or server failure.
    #[error("serve error: {0}")]
    Serve(String),
}

impl From<std::io::Error> for WebError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

/// Shared state for all handlers.
#[derive(Clone)]
pub struct WebState {
    /// Isolated configuration directory (`MAGPIE_CONFIG_DIR`).
    pub config_dir: PathBuf,
    /// Local API key stored in `<config_dir>/web.key` (mode 0600).
    pub local_key: String,
    /// Optional extra admin key from `MAGPIE_WEB_ADMIN_KEY`.
    pub admin_key: String,
    /// Additional accepted Host hostnames besides loopback defaults.
    pub allowed_hosts: Vec<String>,
    /// In-memory capability tokens for `/share/{token}`.
    pub shares: Arc<Mutex<HashMap<String, String>>>,
}

impl std::fmt::Debug for WebState {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("WebState")
            .field("config_dir", &self.config_dir)
            .field("local_key", &"<redacted>")
            .field("allowed_hosts", &self.allowed_hosts)
            .finish_non_exhaustive()
    }
}

impl WebState {
    /// Load or create the local key for `config_dir`.
    pub fn new(config_dir: impl Into<PathBuf>) -> Result<Self, WebError> {
        let config_dir = config_dir.into();
        std::fs::create_dir_all(&config_dir)?;
        let key_path = config_dir.join("web.key");
        let local_key = match std::fs::read_to_string(&key_path) {
            Ok(text) if text.trim().len() >= 16 => text.trim().to_string(),
            _ => {
                let generated = generate_key();
                write_atomic_private(&key_path, generated.as_bytes())?;
                generated
            }
        };
        let admin_key = std::env::var("MAGPIE_WEB_ADMIN_KEY").unwrap_or_default();
        let mut allowed_hosts = Vec::new();
        if let Ok(extra) = std::env::var("MAGPIE_WEB_ALLOWED_HOSTS") {
            for host in extra.split(',').map(str::trim).filter(|h| !h.is_empty()) {
                allowed_hosts.push(host.to_ascii_lowercase());
            }
        }
        Ok(Self {
            config_dir,
            local_key,
            admin_key,
            allowed_hosts,
            shares: Arc::new(Mutex::new(HashMap::new())),
        })
    }

    /// Build a state with an explicit key (tests and embedded callers).
    pub fn with_key(config_dir: impl Into<PathBuf>, key: impl Into<String>) -> Self {
        Self {
            config_dir: config_dir.into(),
            local_key: key.into(),
            admin_key: String::new(),
            allowed_hosts: Vec::new(),
            shares: Arc::new(Mutex::new(HashMap::new())),
        }
    }
}

fn generate_key() -> String {
    use std::io::Read;
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom")
        && file.read_exact(&mut bytes).is_ok()
    {
        return bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    }
    let mut hasher = Sha256::new();
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
            .to_le_bytes(),
    );
    let digest = hasher.finalize();
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Build the complete router (static pages, share links and `/api/*`).
pub fn build_router(state: WebState) -> Router {
    let api_routes = Router::new()
        .route(
            "/api/settings",
            get(api::get_settings).post(api::post_settings),
        )
        .route(
            "/api/providers",
            get(api::get_providers).post(api::post_providers),
        )
        .route("/api/groups", get(api::get_groups))
        .route("/api/plugins", get(api::get_plugins))
        .route("/api/usage", get(api::get_usage))
        .route("/api/artifacts", get(api::get_artifacts))
        .route("/api/artifacts/content", get(api::get_artifact_content))
        .route("/api/artifacts/export", get(api::get_artifact_export))
        .route("/api/artifacts/link-check", get(api::get_link_check))
        .route("/api/artifacts/share", post(api::post_artifact_share))
        .route("/api/browserext/ping", get(assets::browserext_ping));

    Router::new()
        .route("/", get(assets::index))
        .route("/assets/{*path}", get(assets::asset))
        .route("/signin", get(assets::signin_page))
        .route("/share/{token}", get(api::get_share))
        .route("/healthz", get(|| async { "ok" }))
        .merge(api_routes)
        .layer(middleware::from_fn_with_state(state.clone(), guard::guard))
        .with_state(state)
}

/// Serve the router on an existing listener until the task is cancelled.
pub async fn serve(listener: tokio::net::TcpListener, state: WebState) -> Result<(), WebError> {
    axum::serve(listener, build_router(state))
        .await
        .map_err(|error| WebError::Serve(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::WebAssets;

    #[test]
    fn web_key_is_created_once_with_private_mode() {
        let dir = tempfile::tempdir().expect("tempdir");
        let state = WebState::new(dir.path()).expect("state");
        assert!(state.local_key.len() >= 32);
        let key_path = dir.path().join("web.key");
        let again = WebState::new(dir.path()).expect("again");
        assert_eq!(state.local_key, again.local_key);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&key_path)
                .expect("meta")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }
        assert!(!format!("{state:?}").contains(&state.local_key));
    }

    #[test]
    fn embeds_only_entry_assets() {
        assert!(WebAssets::get("index.html").is_some());
        assert!(WebAssets::get("app.css").is_some());
        assert!(WebAssets::get("app.js").is_some());
        assert!(WebAssets::get("accountdiscovery.js").is_none());
    }
}
