//! Unified asynchronous client for official upstream catalogs.
//!
//! Every remote body is fetched off the UI thread, validated against a
//! strict host allow-list, stored atomically in `$MAGPIE_CONFIG_DIR/cache/`
//! with a TTL and ETag sidecar, and falls back to the last cached copy on
//! network or parse failures. Only loopback HTTP is accepted for tests.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Duration;

use magpie_storage::cache::{
    read_cache_meta, read_fresh_cache, read_stale_cache, touch_cache, write_cache, write_cache_meta,
};
use reqwest::StatusCode;
use reqwest::Url;
use serde::de::DeserializeOwned;
use serde_json::Value;
use thiserror::Error;

/// Hard cap for any downloaded catalog body (24 MiB; official plugin index
/// currently measures ~13 MiB because it embeds inline SVG icons).
pub const MAX_CATALOG_BYTES: usize = 24 * 1024 * 1024;
/// Default freshness window for official catalogs.
pub const DEFAULT_CATALOG_TTL: Duration = Duration::from_secs(6 * 60 * 60);

/// Official plugin market directory sources, in fallback order.
pub const PLUGINS_TAGGED_SOURCES: [&str; 3] = [
    "https://usemagpie.ai/api/plugins/tagged",
    "https://raw.githubusercontent.com/magpie-community/plugins/dist/tagged.json",
    "https://raw.githubusercontent.com/magpie-community/plugins/main/registry.json",
];
/// Official plugin README proxy base (name is percent-encoded).
pub const PLUGIN_README_PROXY: &str = "https://usemagpie.ai/api/plugins/readme?name=";
/// Official plugin README raw base.
pub const PLUGIN_README_RAW: &str =
    "https://raw.githubusercontent.com/magpie-community/plugins/dist/readmes/";
/// Official plugin dist asset base.
pub const PLUGIN_DIST_BASE: &str =
    "https://raw.githubusercontent.com/magpie-community/plugins/dist";
/// Official npm registry and China mirror.
pub const NPM_REGISTRY: &str = "https://registry.npmjs.org";
/// China npm mirror used when `chinaMirror` is enabled.
pub const NPM_CHINA_MIRROR: &str = "https://registry.npmmirror.com";
/// Official npm downloads API.
pub const NPM_DOWNLOADS: &str = "https://api.npmjs.org";
/// Official npm advisory bulk endpoint.
pub const NPM_ADVISORIES: &str = "https://registry.npmjs.org/-/npm/v1/security/advisories/bulk";
/// Official models.dev catalog.
pub const MODELS_DEV_URL: &str = "https://models.dev/api.json";
/// Official partners / provider presets endpoint.
pub const PARTNERS_URL: &str = "https://usemagpie.ai/api/partners";
/// Official icon proxy endpoint (icon name appended as query).
pub const ICON_PROXY_URL: &str = "https://usemagpie.ai/api/icon";

/// Catalog fetch errors (never contains response bodies or secrets).
#[derive(Debug, Error)]
pub enum FetchError {
    /// URL could not be parsed.
    #[error("invalid catalog url")]
    InvalidUrl,
    /// Scheme or host is outside the official allow-list.
    #[error("catalog host is not allow-listed")]
    DisallowedHost,
    /// Non-success HTTP status.
    #[error("catalog http status {0}")]
    Http(u16),
    /// Transport / timeout error.
    #[error("catalog network error: {0}")]
    Network(String),
    /// Response exceeded the configured size limit.
    #[error("catalog body exceeds size limit")]
    TooLarge,
    /// No usable cache and no network response.
    #[error("catalog unavailable and cache is empty")]
    CacheMiss,
    /// JSON parse failure.
    #[error("catalog json error: {0}")]
    Parse(String),
    /// Local cache I/O failure.
    #[error("catalog cache error: {0}")]
    Io(String),
}

/// Validated JSON catalog body plus provenance metadata.
///
/// The raw body is retained so callers can deserialize directly into a
/// compact typed payload without building a multi-megabyte `Value` tree.
#[derive(Debug, Clone)]
pub struct Catalog {
    /// Final URL that produced this body.
    pub url: String,
    /// Cache key derived from the URL.
    pub cache_key: String,
    /// Validated raw JSON bytes.
    pub body: Vec<u8>,
    /// Whether the body came from the on-disk cache.
    pub from_cache: bool,
    /// HTTP status when fetched from the network.
    pub status: Option<u16>,
}

impl Catalog {
    /// Parse the catalog into a typed payload.
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, FetchError> {
        serde_json::from_slice(&self.body).map_err(|error| FetchError::Parse(error.to_string()))
    }

    /// Parse the catalog into a dynamic JSON value (prefer [`Self::json`] for
    /// large catalogs to keep memory bounded).
    pub fn value(&self) -> Result<Value, FetchError> {
        self.json()
    }

    /// Entry list when the payload is an array, or when it wraps one under
    /// `plugins`, `items`, `data`, `servers` or `partners`.
    pub fn entries(&self) -> Vec<Value> {
        let Ok(value) = self.value() else {
            return Vec::new();
        };
        if let Some(array) = value.as_array() {
            return array.clone();
        }
        for key in ["plugins", "items", "data", "servers", "partners"] {
            if let Some(array) = value.get(key).and_then(Value::as_array) {
                return array.clone();
            }
        }
        if let Some(object) = value.as_object() {
            return object.values().cloned().collect();
        }
        Vec::new()
    }

    /// Number of entries exposed by [`Self::entries`].
    pub fn len(&self) -> usize {
        self.entries().len()
    }

    /// Whether the catalog has no entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Raw body size in bytes.
    pub fn bytes(&self) -> usize {
        self.body.len()
    }
}

fn is_valid_json(bytes: &[u8]) -> bool {
    serde_json::from_slice::<serde::de::IgnoredAny>(bytes).is_ok()
}

/// Shared asynchronous catalog client used by the GUI, plugin host and CLI.
#[derive(Debug, Clone)]
pub struct CatalogClient {
    cache_dir: PathBuf,
    ttl: Duration,
    china_mirror: bool,
    max_bytes: usize,
}

impl CatalogClient {
    /// Create a client rooted at `cache_dir`.
    pub fn new(cache_dir: impl Into<PathBuf>, ttl: Duration) -> Self {
        Self {
            cache_dir: cache_dir.into(),
            ttl,
            china_mirror: false,
            max_bytes: MAX_CATALOG_BYTES,
        }
    }

    /// Respect the upstream `chinaMirror` switch for npm endpoints.
    pub fn with_china_mirror(mut self, enabled: bool) -> Self {
        self.china_mirror = enabled;
        self
    }

    /// Cache directory used by this client.
    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    /// Whether the China npm mirror is preferred.
    pub fn china_mirror(&self) -> bool {
        self.china_mirror
    }

    /// Active npm registry base.
    pub fn npm_registry(&self) -> &'static str {
        if self.china_mirror {
            NPM_CHINA_MIRROR
        } else {
            NPM_REGISTRY
        }
    }

    /// Fetch the first available JSON catalog from `urls`.
    pub async fn fetch_json(&self, urls: &[&str]) -> Result<Catalog, FetchError> {
        let mut last = FetchError::InvalidUrl;
        for url in urls {
            match fetch_catalog(url, &self.cache_dir, self.ttl).await {
                Ok(catalog) => return Ok(catalog),
                Err(error) => last = error,
            }
        }
        Err(last)
    }

    /// Fetch raw text (README or market markdown) with cache fallback.
    pub async fn fetch_text(&self, url: &str) -> Result<String, FetchError> {
        let bytes = fetch_bytes(url, &self.cache_dir, self.ttl, self.max_bytes).await?;
        String::from_utf8(bytes).map_err(|error| FetchError::Parse(error.to_string()))
    }
}

/// Derive a safe, stable cache key for a source URL.
pub fn cache_key_for_url(url: &str) -> String {
    let parsed = Url::parse(url).ok();
    let label_source = parsed
        .as_ref()
        .map(|parsed| format!("{}{}", parsed.host_str().unwrap_or("source"), parsed.path()))
        .unwrap_or_else(|| url.to_string());
    let mut label = String::new();
    for ch in label_source.chars() {
        if ch.is_ascii_alphanumeric() {
            label.push(ch);
        } else if !label.ends_with('_') {
            label.push('_');
        }
        if label.len() >= 72 {
            break;
        }
    }
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    format!("{label}-{:016x}", hasher.finish())
}

fn host_allowed(parsed: &Url) -> bool {
    let Some(host) = parsed.host_str() else {
        return false;
    };
    let loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
    if parsed.scheme() == "http" {
        return loopback;
    }
    if parsed.scheme() != "https" {
        return false;
    }
    if loopback {
        return true;
    }
    match host {
        "usemagpie.ai" => parsed.path().starts_with("/api/"),
        "raw.githubusercontent.com" => parsed.path().starts_with("/magpie-community/plugins/"),
        "registry.npmjs.org" | "registry.npmmirror.com" | "api.npmjs.org" => true,
        "models.dev" => parsed.path() == "/api.json",
        _ => false,
    }
}

fn validate_url(url: &str) -> Result<Url, FetchError> {
    let parsed = Url::parse(url).map_err(|_| FetchError::InvalidUrl)?;
    if !host_allowed(&parsed) {
        return Err(FetchError::DisallowedHost);
    }
    Ok(parsed)
}

async fn fetch_remote(
    parsed: &Url,
    etag: Option<&str>,
    max_bytes: usize,
) -> Result<(Vec<u8>, Option<String>, u16), FetchError> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(5))
        .user_agent("MagpieRS/0.1")
        .build()
        .map_err(|error| FetchError::Network(error.to_string()))?;
    let mut request = client.get(parsed.clone());
    if let Some(etag) = etag {
        request = request.header(reqwest::header::IF_NONE_MATCH, etag);
    }
    let mut response = request
        .send()
        .await
        .map_err(|error| FetchError::Network(error.to_string()))?;
    let status = response.status();
    if status == StatusCode::NOT_MODIFIED {
        return Ok((Vec::new(), None, 304));
    }
    if !status.is_success() {
        return Err(FetchError::Http(status.as_u16()));
    }
    if let Some(length) = response.content_length()
        && length as usize > max_bytes
    {
        return Err(FetchError::TooLarge);
    }
    let etag = response
        .headers()
        .get(reqwest::header::ETAG)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|error| FetchError::Network(error.to_string()))?
    {
        if body.len().saturating_add(chunk.len()) > max_bytes {
            return Err(FetchError::TooLarge);
        }
        body.extend_from_slice(&chunk);
    }
    Ok((body, etag, status.as_u16()))
}

/// Fetch a JSON catalog with TTL/ETag disk caching and offline fallback.
///
/// Network errors, non-2xx responses and invalid JSON all fall back to the
/// last cached copy when one exists.
pub async fn fetch_catalog(
    url: &str,
    cache_dir: &Path,
    ttl: Duration,
) -> Result<Catalog, FetchError> {
    let parsed = validate_url(url)?;
    let cache_key = cache_key_for_url(url);
    if let Some(bytes) = read_fresh_cache(cache_dir, &cache_key, ttl)
        && is_valid_json(&bytes)
    {
        return Ok(Catalog {
            url: url.to_string(),
            cache_key,
            body: bytes,
            from_cache: true,
            status: None,
        });
    }
    let stale = read_stale_cache(cache_dir, &cache_key);
    let cached_valid = stale.as_ref().is_some_and(|bytes| is_valid_json(bytes));
    let etag = read_cache_meta(cache_dir, &cache_key);
    match fetch_remote(&parsed, etag.as_deref(), MAX_CATALOG_BYTES).await {
        Ok((_, _, 304)) => {
            let bytes = stale.ok_or(FetchError::CacheMiss)?;
            if !is_valid_json(&bytes) {
                return Err(FetchError::Parse("invalid cached json".to_string()));
            }
            let _ = touch_cache(cache_dir, &cache_key);
            Ok(Catalog {
                url: url.to_string(),
                cache_key,
                body: bytes,
                from_cache: true,
                status: Some(304),
            })
        }
        Ok((body, etag, status)) => {
            if is_valid_json(&body) {
                let _ = write_cache(cache_dir, &cache_key, &body);
                if let Some(etag) = etag {
                    let _ = write_cache_meta(cache_dir, &cache_key, &etag);
                }
                return Ok(Catalog {
                    url: url.to_string(),
                    cache_key,
                    body,
                    from_cache: false,
                    status: Some(status),
                });
            }
            if let Some(bytes) = stale.filter(|_| cached_valid) {
                return Ok(Catalog {
                    url: url.to_string(),
                    cache_key,
                    body: bytes,
                    from_cache: true,
                    status: Some(status),
                });
            }
            Err(FetchError::Parse("invalid remote json".to_string()))
        }
        Err(network_error) => {
            if let Some(bytes) = stale.filter(|_| cached_valid) {
                return Ok(Catalog {
                    url: url.to_string(),
                    cache_key,
                    body: bytes,
                    from_cache: true,
                    status: None,
                });
            }
            Err(network_error)
        }
    }
}

/// Fetch raw bytes with the same allow-list, cache and offline fallback rules.
pub async fn fetch_bytes(
    url: &str,
    cache_dir: &Path,
    ttl: Duration,
    max_bytes: usize,
) -> Result<Vec<u8>, FetchError> {
    let parsed = validate_url(url)?;
    let cache_key = cache_key_for_url(url);
    if let Some(bytes) = read_fresh_cache(cache_dir, &cache_key, ttl) {
        return Ok(bytes);
    }
    let stale = read_stale_cache(cache_dir, &cache_key);
    let etag = read_cache_meta(cache_dir, &cache_key);
    match fetch_remote(&parsed, etag.as_deref(), max_bytes).await {
        Ok((_, _, 304)) => {
            let bytes = stale.ok_or(FetchError::CacheMiss)?;
            let _ = touch_cache(cache_dir, &cache_key);
            Ok(bytes)
        }
        Ok((body, etag, _)) => {
            write_cache(cache_dir, &cache_key, &body)
                .map_err(|error| FetchError::Io(error.to_string()))?;
            if let Some(etag) = etag {
                let _ = write_cache_meta(cache_dir, &cache_key, &etag);
            }
            Ok(body)
        }
        Err(network_error) => stale.ok_or(network_error),
    }
}

/// Build an npm registry metadata URL for a (possibly scoped) package.
pub fn npm_package_url(registry: &str, package: &str) -> String {
    let encoded = package.replace('/', "%2F");
    format!("{}/{}", registry.trim_end_matches('/'), encoded)
}

/// Fetch npm security advisories (bulk POST endpoint) with TTL cache and
/// offline fallback. `packages` carries package names with their versions.
pub async fn fetch_npm_advisories(
    packages: &[(String, Vec<String>)],
    cache_dir: &Path,
    ttl: Duration,
) -> Result<Value, FetchError> {
    let key_source = packages
        .iter()
        .map(|(name, versions)| format!("{name}@{}", versions.join(",")))
        .collect::<Vec<_>>()
        .join("|");
    let cache_key = cache_key_for_url(&format!("npm-advisories:{key_source}"));
    if let Some(bytes) = read_fresh_cache(cache_dir, &cache_key, ttl)
        && let Ok(value) = serde_json::from_slice::<Value>(&bytes)
    {
        return Ok(value);
    }
    let stale = read_stale_cache(cache_dir, &cache_key);
    let cached = stale
        .as_ref()
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok());
    let mut body = serde_json::Map::new();
    for (name, versions) in packages {
        body.insert(
            name.clone(),
            Value::Array(versions.iter().cloned().map(Value::String).collect()),
        );
    }
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(5))
        .user_agent("MagpieRS/0.1")
        .build()
        .map_err(|error| FetchError::Network(error.to_string()))?;
    let response = client
        .post(NPM_ADVISORIES)
        .json(&Value::Object(body))
        .send()
        .await;
    match response {
        Ok(response) if response.status().is_success() => {
            let bytes = response
                .bytes()
                .await
                .map_err(|error| FetchError::Network(error.to_string()))?;
            if bytes.len() > 4 * 1024 * 1024 {
                return Err(FetchError::TooLarge);
            }
            match serde_json::from_slice::<Value>(&bytes) {
                Ok(value) => {
                    let _ = write_cache(cache_dir, &cache_key, &bytes);
                    Ok(value)
                }
                Err(_) => cached.ok_or(FetchError::Parse("invalid advisories json".to_string())),
            }
        }
        Ok(response) => cached.ok_or(FetchError::Http(response.status().as_u16())),
        Err(error) => cached.ok_or_else(|| FetchError::Network(error.to_string())),
    }
}

/// Route an arbitrary https image URL through the official usemagpie.ai
/// icon proxy (usemagpie.ai URLs are used directly, matching upstream).
pub fn icon_proxy_url(source: &str) -> String {
    let trimmed = source.trim();
    if trimmed.starts_with("https://usemagpie.ai/") {
        return trimmed.to_string();
    }
    let mut encoded = String::new();
    for byte in trimmed.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("{ICON_PROXY_URL}?url={encoded}")
}

/// Lazily fetch a remote icon through the official proxy, capped at 512 KiB,
/// cached under `cache_dir` and validated as SVG/PNG/JPEG/WebP/GIF bytes.
pub async fn fetch_icon(
    source: &str,
    cache_dir: &Path,
    ttl: Duration,
) -> Result<Vec<u8>, FetchError> {
    if !source.trim().starts_with("https://") {
        return Err(FetchError::DisallowedHost);
    }
    let proxy = icon_proxy_url(source);
    let bytes = fetch_bytes(&proxy, cache_dir, ttl, 512 * 1024).await?;
    let looks_like_image = bytes.starts_with(b"<svg")
        || bytes.starts_with(b"<?xml")
        || bytes.starts_with(&[0x89, b'P', b'N', b'G'])
        || bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"GIF8")
        || (bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP");
    if !looks_like_image {
        return Err(FetchError::Parse("icon is not an image".to_string()));
    }
    Ok(bytes)
}

/// Build official plugin README source URLs for `name`.
pub fn plugin_readme_urls(name: &str) -> Vec<String> {
    let mut encoded = String::new();
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    vec![
        format!("{PLUGIN_README_PROXY}{encoded}"),
        format!("{PLUGIN_README_RAW}{encoded}.md"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock_server(body: &'static str, status: &'static str) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let mut buffer = [0u8; 2048];
                let _ = socket.read(&mut buffer).await;
                let response = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(response.as_bytes()).await;
                let _ = socket.shutdown().await;
            }
        });
        format!("http://{addr}/catalog.json")
    }

    #[tokio::test]
    async fn fetch_catalog_parses_and_caches_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = mock_server(
            r#"{"plugins":[{"name":"alpha"},{"name":"beta"}]}"#,
            "200 OK",
        )
        .await;
        let catalog = fetch_catalog(&url, dir.path(), Duration::from_secs(60))
            .await
            .expect("fetch");
        assert_eq!(catalog.len(), 2);
        assert!(!catalog.from_cache);
        assert!(catalog.json::<Value>().is_ok());
        let cached = read_fresh_cache(
            dir.path(),
            &cache_key_for_url(&url),
            Duration::from_secs(60),
        );
        assert!(cached.is_some());
        let again = fetch_catalog(&url, dir.path(), Duration::from_secs(60))
            .await
            .expect("cached");
        assert!(again.from_cache);
    }

    #[tokio::test]
    async fn fetch_catalog_falls_back_to_stale_cache_on_network_error() {
        let dir = tempfile::tempdir().expect("tempdir");
        let url = mock_server(r#"[{"name":"cached"}]"#, "200 OK").await;
        let first = fetch_catalog(&url, dir.path(), Duration::from_secs(60))
            .await
            .expect("fetch");
        assert_eq!(first.len(), 1);
        let offline_url = "http://127.0.0.1:1/catalog.json";
        // Seed the cache under the offline URL's key to exercise fallback.
        let key = cache_key_for_url(offline_url);
        write_cache(dir.path(), &key, br#"[{"name":"offline"}]"#).expect("seed");
        let fallback = fetch_catalog(offline_url, dir.path(), Duration::from_secs(0))
            .await
            .expect("fallback");
        assert!(fallback.from_cache);
        assert_eq!(fallback.len(), 1);
    }

    #[tokio::test]
    async fn rejects_non_allowlisted_hosts() {
        let dir = tempfile::tempdir().expect("tempdir");
        let error = fetch_catalog(
            "https://example.com/data.json",
            dir.path(),
            Duration::from_secs(1),
        )
        .await
        .expect_err("must reject");
        assert!(matches!(error, FetchError::DisallowedHost));
    }

    #[test]
    fn official_urls_are_allow_listed() {
        for url in PLUGINS_TAGGED_SOURCES {
            assert!(validate_url(url).is_ok(), "{url}");
        }
        for url in [MODELS_DEV_URL, PARTNERS_URL, NPM_REGISTRY, NPM_CHINA_MIRROR] {
            assert!(validate_url(url).is_ok(), "{url}");
        }
        let readme = plugin_readme_urls("some plugin/x");
        assert!(validate_url(&readme[0]).is_ok());
        assert!(validate_url(&readme[1]).is_ok());
    }
}
