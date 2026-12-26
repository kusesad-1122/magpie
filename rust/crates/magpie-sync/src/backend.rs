//! Remote storage backends: WebDAV, S3-compatible (SigV4) and GitHub.
//!
//! Every backend implements [`RemoteStore`]. All requests are signed or
//! authenticated with credentials supplied by the caller; tests run only
//! against local mock HTTP servers on `127.0.0.1:0`.

use std::collections::HashMap;

use futures::future::{BoxFuture, ready};
use reqwest::{Client, Method};
use serde_json::{Value, json};

use crate::sigv4::{EMPTY_SHA256, Signer, escape, hash, sign_headers};

/// Errors returned by sync storage and engine operations.
#[derive(Debug, thiserror::Error)]
pub enum SyncError {
    /// Network transport failure.
    #[error("http error: {0}")]
    Http(String),
    /// Unexpected HTTP status.
    #[error("unexpected status {status}: {message}")]
    Status {
        /// Status code returned by the remote.
        status: u16,
        /// Response body snippet.
        message: String,
    },
    /// Response could not be parsed.
    #[error("decode error: {0}")]
    Decode(String),
    /// Local filesystem failure.
    #[error("io error: {0}")]
    Io(String),
    /// Invalid configuration.
    #[error("config error: {0}")]
    Config(String),
}

impl From<std::io::Error> for SyncError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

fn http(error: reqwest::Error) -> SyncError {
    SyncError::Http(error.to_string())
}

/// Remote key-value store abstraction used by the sync engine.
pub trait RemoteStore: Send + Sync {
    /// Fetch `key`, returning `None` for a missing object.
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>>;
    /// Create or replace `key`.
    fn put<'a>(&'a self, key: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<(), SyncError>>;
    /// List keys directly under `prefix`.
    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, SyncError>>;
}

fn join_segments(parts: &[&str]) -> String {
    parts
        .iter()
        .map(|part| part.trim_matches('/'))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("/")
}

// ---------------------------------------------------------------------------
// WebDAV
// ---------------------------------------------------------------------------

/// WebDAV server backend (`PUT`, `GET`, `MKCOL`, `PROPFIND`).
#[derive(Debug, Clone)]
pub struct WebDavStore {
    client: Client,
    base_url: String,
    root: String,
    username: String,
    password: String,
}

impl WebDavStore {
    /// Create a WebDAV store rooted at `root` under `base_url`.
    pub fn new(
        client: Client,
        base_url: impl Into<String>,
        root: impl Into<String>,
        username: impl Into<String>,
        password: impl Into<String>,
    ) -> Self {
        Self {
            client,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            root: root.into(),
            username: username.into(),
            password: password.into(),
        }
    }

    fn full_path(&self, key: &str) -> String {
        join_segments(&[self.root.trim_matches('/'), key.trim_matches('/')])
    }

    fn url_for(&self, path: &str) -> String {
        if path.is_empty() {
            format!("{}/", self.base_url)
        } else {
            let encoded = escape(path, true);
            format!("{}/{}", self.base_url, encoded)
        }
    }

    fn request(&self, method: Method, url: &str) -> reqwest::RequestBuilder {
        self.client
            .request(method, url)
            .basic_auth(&self.username, Some(&self.password))
    }
}

/// Extract `href` values from a WebDAV multistatus XML document.
pub fn parse_multistatus_hrefs(xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<D:href>").or_else(|| rest.find("<d:href>")) {
        let tag_len = 8;
        let after = &rest[start + tag_len..];
        let Some(end) = after.find("</D:href>").or_else(|| after.find("</d:href>")) else {
            break;
        };
        out.push(after[..end].trim().to_string());
        rest = &after[end + 9..];
    }
    out
}

impl RemoteStore for WebDavStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>> {
        Box::pin(async move {
            let url = self.url_for(&self.full_path(key));
            let response = self.request(Method::GET, &url).send().await.map_err(http)?;
            if response.status().as_u16() == 404 {
                return Ok(None);
            }
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            Ok(Some(response.bytes().await.map_err(http)?.to_vec()))
        })
    }

    fn put<'a>(&'a self, key: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let full = self.full_path(key);
            // Ensure collections exist, ignoring "already exists" responses.
            let parts: Vec<&str> = full.split('/').filter(|part| !part.is_empty()).collect();
            for end in 1..parts.len() {
                let dir = parts[..end].join("/");
                let url = self.url_for(&dir);
                let response = self
                    .request(
                        Method::from_bytes(b"MKCOL")
                            .map_err(|error| SyncError::Config(error.to_string()))?,
                        &url,
                    )
                    .send()
                    .await
                    .map_err(http)?;
                let _ = response.status();
            }
            let url = self.url_for(&full);
            let response = self
                .request(Method::PUT, &url)
                .body(data.to_vec())
                .send()
                .await
                .map_err(http)?;
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            Ok(())
        })
    }

    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, SyncError>> {
        Box::pin(async move {
            let dir = join_segments(&[self.root.trim_matches('/'), prefix.trim_matches('/')]);
            let url = self.url_for(&dir);
            let body = r#"<?xml version="1.0" encoding="utf-8"?><D:propfind xmlns:D="DAV:"><D:prop><D:resourcetype/></D:prop></D:propfind>"#;
            let method = Method::from_bytes(b"PROPFIND")
                .map_err(|error| SyncError::Config(error.to_string()))?;
            let response = self
                .request(method, &url)
                .header("Depth", "1")
                .header("Content-Type", "application/xml")
                .body(body.to_string())
                .send()
                .await
                .map_err(http)?;
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            let xml = response.text().await.map_err(http)?;
            let mut names = Vec::new();
            for href in parse_multistatus_hrefs(&xml) {
                if href.ends_with('/') {
                    continue;
                }
                let decoded = percent_decode(&href);
                let relative = if !dir.is_empty() {
                    decoded
                        .strip_prefix(&format!("/{dir}/"))
                        .or_else(|| decoded.strip_prefix(&format!("{dir}/")))
                        .unwrap_or(&decoded)
                        .to_string()
                } else {
                    decoded.rsplit('/').next().unwrap_or("").to_string()
                };
                let name = relative.trim_start_matches('/');
                if !name.is_empty() && name != dir {
                    names.push(name.to_string());
                }
            }
            names.sort();
            Ok(names)
        })
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hi = (bytes[index + 1] as char).to_digit(16);
            let lo = (bytes[index + 2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (hi, lo) {
                out.push(((hi << 4) | lo) as u8);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

// ---------------------------------------------------------------------------
// S3-compatible storage (SigV4)
// ---------------------------------------------------------------------------

/// S3-compatible object storage using path-style URLs and SigV4.
#[derive(Debug, Clone)]
pub struct S3Store {
    client: Client,
    endpoint: String,
    bucket: String,
    root: String,
    signer: Signer,
}

impl S3Store {
    /// Create an S3 store. `endpoint` is e.g. `https://s3.amazonaws.com` or a
    /// local MinIO address.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        client: Client,
        endpoint: impl Into<String>,
        bucket: impl Into<String>,
        root: impl Into<String>,
        region: impl Into<String>,
        access_key: impl Into<String>,
        secret_key: impl Into<String>,
        session_token: Option<String>,
    ) -> Self {
        Self {
            client,
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            bucket: bucket.into(),
            root: root.into(),
            signer: Signer {
                id: access_key.into(),
                secret: secret_key.into(),
                token: session_token.unwrap_or_default(),
                region: region.into(),
                service: "s3".to_string(),
                few: false,
                twice: false,
            },
        }
    }

    fn object_path(&self, key: &str) -> String {
        let full = join_segments(&[
            &self.bucket,
            self.root.trim_matches('/'),
            key.trim_matches('/'),
        ]);
        format!("/{}", escape(&full, true))
    }

    fn send_signed(
        &self,
        method: &str,
        url: &str,
        extra: &[(String, String)],
        payload: &[u8],
        payload_hash: &str,
    ) -> Result<reqwest::RequestBuilder, SyncError> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0);
        let mut headers = extra.to_vec();
        headers.push(("x-amz-content-sha256".to_string(), payload_hash.to_string()));
        let signed = sign_headers(&self.signer, method, url, &headers, payload_hash, now)
            .map_err(|error| SyncError::Config(error.to_string()))?;
        let mut builder = self.client.request(
            Method::from_bytes(method.as_bytes())
                .map_err(|error| SyncError::Config(error.to_string()))?,
            url,
        );
        for (name, value) in extra {
            if name.eq_ignore_ascii_case("host") || name.eq_ignore_ascii_case("authorization") {
                continue;
            }
            builder = builder.header(name, value);
        }
        builder = builder
            .header("x-amz-date", signed.x_amz_date)
            .header("x-amz-content-sha256", payload_hash)
            .header("authorization", signed.authorization);
        if let Some(token) = signed.x_amz_security_token {
            builder = builder.header("x-amz-security-token", token);
        }
        if !payload.is_empty() {
            builder = builder.body(payload.to_vec());
        }
        Ok(builder)
    }
}

impl RemoteStore for S3Store {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>> {
        Box::pin(async move {
            let url = format!("{}{}", self.endpoint, self.object_path(key));
            let response = self
                .send_signed("GET", &url, &[], &[], EMPTY_SHA256)?
                .send()
                .await
                .map_err(http)?;
            if response.status().as_u16() == 404 {
                return Ok(None);
            }
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            Ok(Some(response.bytes().await.map_err(http)?.to_vec()))
        })
    }

    fn put<'a>(&'a self, key: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let url = format!("{}{}", self.endpoint, self.object_path(key));
            let payload_hash = hash(data);
            let extra = vec![(
                "content-type".to_string(),
                "application/octet-stream".to_string(),
            )];
            let response = self
                .send_signed("PUT", &url, &extra, data, &payload_hash)?
                .send()
                .await
                .map_err(http)?;
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            Ok(())
        })
    }

    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, SyncError>> {
        Box::pin(async move {
            let full_prefix =
                join_segments(&[self.root.trim_matches('/'), prefix.trim_matches('/')]);
            let prefix_query = if full_prefix.is_empty() {
                String::new()
            } else {
                format!("{full_prefix}/")
            };
            let url = format!(
                "{}/{}?list-type=2&prefix={}",
                self.endpoint,
                escape(&self.bucket, true),
                escape(&prefix_query, false)
            );
            let response = self
                .send_signed("GET", &url, &[], &[], EMPTY_SHA256)?
                .send()
                .await
                .map_err(http)?;
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            let xml = response.text().await.map_err(http)?;
            let mut keys = Vec::new();
            let mut rest = xml.as_str();
            while let Some(start) = rest.find("<Key>") {
                let after = &rest[start + 5..];
                let Some(end) = after.find("</Key>") else {
                    break;
                };
                let key = &after[..end];
                let key = key.trim_start_matches('/');
                let key = key
                    .strip_prefix(&format!("{}/", self.bucket))
                    .unwrap_or(key);
                let relative = key
                    .strip_prefix(&prefix_query)
                    .or_else(|| key.strip_prefix(&format!("{}/", self.root.trim_matches('/'))))
                    .unwrap_or(key);
                if !relative.is_empty() && !relative.ends_with('/') {
                    keys.push(relative.to_string());
                }
                rest = &after[end + 6..];
            }
            keys.sort();
            Ok(keys)
        })
    }
}

// ---------------------------------------------------------------------------
// GitHub repository storage
// ---------------------------------------------------------------------------

/// GitHub contents API backend.
#[derive(Debug, Clone)]
pub struct GitHubStore {
    client: Client,
    api_base: String,
    owner: String,
    repo: String,
    branch: String,
    path_prefix: String,
    token: String,
}

impl GitHubStore {
    /// Create a GitHub store for `owner/repo` on `branch` under `path_prefix`.
    pub fn new(
        client: Client,
        api_base: impl Into<String>,
        owner: impl Into<String>,
        repo: impl Into<String>,
        branch: impl Into<String>,
        path_prefix: impl Into<String>,
        token: impl Into<String>,
    ) -> Self {
        Self {
            client,
            api_base: api_base.into().trim_end_matches('/').to_string(),
            owner: owner.into(),
            repo: repo.into(),
            branch: branch.into(),
            path_prefix: path_prefix.into(),
            token: token.into(),
        }
    }

    fn contents_url(&self, path: &str) -> String {
        let full = join_segments(&[self.path_prefix.trim_matches('/'), path.trim_matches('/')]);
        format!(
            "{}/repos/{}/{}/contents/{}",
            self.api_base, self.owner, self.repo, full
        )
    }

    fn auth(&self, builder: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        builder
            .header("authorization", format!("Bearer {}", self.token))
            .header("x-github-api-version", "2022-11-28")
            .header("user-agent", "magpie-rs-sync")
    }
}

impl RemoteStore for GitHubStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>> {
        Box::pin(async move {
            let url = format!("{}?ref={}", self.contents_url(key), self.branch);
            let response = self
                .auth(self.client.get(&url))
                .header("accept", "application/vnd.github.raw+json")
                .send()
                .await
                .map_err(http)?;
            if response.status().as_u16() == 404 {
                return Ok(None);
            }
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            Ok(Some(response.bytes().await.map_err(http)?.to_vec()))
        })
    }

    fn put<'a>(&'a self, key: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<(), SyncError>> {
        Box::pin(async move {
            let url = self.contents_url(key);
            // Look up the existing blob sha; the contents API needs it to update.
            let meta_response = self
                .auth(self.client.get(format!("{url}?ref={}", self.branch)))
                .header("accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(http)?;
            let sha = if meta_response.status().is_success() {
                let value: Value = meta_response.json().await.map_err(http)?;
                value.get("sha").and_then(Value::as_str).map(str::to_string)
            } else if meta_response.status().as_u16() == 404 {
                None
            } else {
                let status = meta_response.status().as_u16();
                let message = meta_response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            };
            let mut body = json!({
                "message": format!("sync: update {key}"),
                "content": base64_encode(data),
                "branch": self.branch,
            });
            if let Some(sha) = sha {
                body["sha"] = Value::String(sha);
            }
            let response = self
                .auth(self.client.put(&url))
                .header("accept", "application/vnd.github+json")
                .json(&body)
                .send()
                .await
                .map_err(http)?;
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            Ok(())
        })
    }

    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, SyncError>> {
        Box::pin(async move {
            let url = format!("{}?ref={}", self.contents_url(prefix), self.branch);
            let response = self
                .auth(self.client.get(&url))
                .header("accept", "application/vnd.github+json")
                .send()
                .await
                .map_err(http)?;
            if response.status().as_u16() == 404 {
                return Ok(Vec::new());
            }
            if !response.status().is_success() {
                let status = response.status().as_u16();
                let message = response.text().await.unwrap_or_default();
                return Err(SyncError::Status { status, message });
            }
            let value: Value = response.json().await.map_err(http)?;
            let mut names = Vec::new();
            if let Some(items) = value.as_array() {
                for item in items {
                    let kind = item.get("type").and_then(Value::as_str).unwrap_or("file");
                    if kind == "file"
                        && let Some(name) = item.get("name").and_then(Value::as_str)
                    {
                        names.push(name.to_string());
                    }
                }
            }
            names.sort();
            Ok(names)
        })
    }
}

/// Standard base64 encoder used by the GitHub contents API.
pub fn base64_encode(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(ALPHABET[((triple >> 18) & 0x3f) as usize] as char);
        out.push(ALPHABET[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(ALPHABET[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(ALPHABET[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Decode standard base64 (used by tests and metadata readers).
pub fn base64_decode(input: &str) -> Result<Vec<u8>, SyncError> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err(SyncError::Decode("invalid base64 length".to_string()));
    }
    let value = |byte: u8| -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::with_capacity(clean.len() / 4 * 3);
    for quad in clean.chunks(4) {
        let a = value(quad[0]).ok_or_else(|| SyncError::Decode("bad base64 char".to_string()))?;
        let b = value(quad[1]).ok_or_else(|| SyncError::Decode("bad base64 char".to_string()))?;
        let c = if quad[2] == b'=' {
            0
        } else {
            value(quad[2]).ok_or_else(|| SyncError::Decode("bad base64 char".to_string()))?
        };
        let d = if quad[3] == b'=' {
            0
        } else {
            value(quad[3]).ok_or_else(|| SyncError::Decode("bad base64 char".to_string()))?
        };
        out.push((a << 2) | (b >> 4));
        if quad[2] != b'=' {
            out.push((b << 4) | (c >> 2));
        }
        if quad[3] != b'=' {
            out.push((c << 6) | d);
        }
    }
    Ok(out)
}

/// A tiny in-memory store useful for dry-run reports and tests.
#[derive(Debug, Default, Clone)]
pub struct MemoryStore {
    objects: std::sync::Arc<std::sync::Mutex<HashMap<String, Vec<u8>>>>,
}

impl MemoryStore {
    /// Insert an object directly (test helper).
    pub fn insert(&self, key: impl Into<String>, value: impl Into<Vec<u8>>) {
        if let Ok(mut guard) = self.objects.lock() {
            guard.insert(key.into(), value.into());
        }
    }

    /// Snapshot all stored objects (test helper).
    pub fn snapshot(&self) -> HashMap<String, Vec<u8>> {
        self.objects
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl RemoteStore for MemoryStore {
    fn get<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<Option<Vec<u8>>, SyncError>> {
        let found = self
            .objects
            .lock()
            .ok()
            .and_then(|guard| guard.get(key).cloned());
        Box::pin(ready(Ok(found)))
    }

    fn put<'a>(&'a self, key: &'a str, data: &'a [u8]) -> BoxFuture<'a, Result<(), SyncError>> {
        if let Ok(mut guard) = self.objects.lock() {
            guard.insert(key.to_string(), data.to_vec());
        }
        Box::pin(ready(Ok(())))
    }

    fn list<'a>(&'a self, prefix: &'a str) -> BoxFuture<'a, Result<Vec<String>, SyncError>> {
        let mut keys = self
            .objects
            .lock()
            .map(|guard| {
                guard
                    .keys()
                    .filter(|key| key.starts_with(prefix))
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        keys.sort();
        Box::pin(ready(Ok(keys)))
    }
}
