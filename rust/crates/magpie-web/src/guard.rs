//! Request guard: loopback Host allow-list, cross-site Origin rejection and
//! local API authentication (`x-magpie-key`, Bearer local key or caller key).

use std::collections::BTreeMap;

use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde_json::json;

use crate::WebState;

/// Extract the host name without its port from a `Host`/authority string.
pub fn host_only(authority: &str) -> &str {
    let trimmed = authority.trim();
    if let Some(rest) = trimmed.strip_prefix('[')
        && let Some(end) = rest.find(']')
    {
        return &trimmed[..end + 2];
    }
    match trimmed.rsplit_once(':') {
        Some((host, port)) if port.chars().all(|ch| ch.is_ascii_digit()) => host,
        _ => trimmed,
    }
}

/// Whether `authority` is an accepted loopback host.
pub fn host_allowed(state: &WebState, authority: &str) -> bool {
    let host = host_only(authority).to_ascii_lowercase();
    let default_hosts = ["127.0.0.1", "localhost", "[::1]", "::1"];
    default_hosts.contains(&host.as_str())
        || state.allowed_hosts.iter().any(|allowed| allowed == &host)
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, axum::Json(json!({ "error": message }))).into_response()
}

/// Constant-time string comparison for the local API key.
fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (left, right) in a.iter().zip(b) {
        diff |= left ^ right;
    }
    diff == 0
}

fn presented_key(headers: &axum::http::HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get("x-magpie-key")
        .and_then(|value| value.to_str().ok())
    {
        return Some(value.to_string());
    }
    let auth = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let token = auth
        .strip_prefix("Bearer ")
        .or_else(|| auth.strip_prefix("bearer "))?;
    Some(token.trim().to_string())
}

/// Validate API credentials: the local key or an enabled caller key.
pub fn authorized(headers: &axum::http::HeaderMap, state: &WebState) -> bool {
    let Some(presented) = presented_key(headers) else {
        return false;
    };
    if constant_time_eq(&presented, &state.local_key)
        || (!state.admin_key.is_empty() && constant_time_eq(&presented, &state.admin_key))
    {
        return true;
    }
    let Ok(keys) =
        magpie_core::load_caller_keys(&state.config_dir.join(magpie_core::CALLER_KEYS_FILE))
    else {
        return false;
    };
    keys.iter()
        .any(|key| !key.is_disabled() && key.matches_secret(&presented))
}

/// Middleware applied to every route.
pub async fn guard(State(state): State<WebState>, request: Request, next: Next) -> Response {
    let headers = request.headers().clone();
    let Some(host) = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
    else {
        return error_response(StatusCode::BAD_REQUEST, "missing Host header");
    };
    if !host_allowed(&state, host) {
        return error_response(StatusCode::BAD_REQUEST, "host not allowed");
    }

    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let unsafe_method = !matches!(method, Method::GET | Method::HEAD | Method::OPTIONS);

    if unsafe_method {
        if let Some(origin) = headers
            .get(header::ORIGIN)
            .and_then(|value| value.to_str().ok())
        {
            if origin == "null" {
                return error_response(StatusCode::FORBIDDEN, "cross-origin request rejected");
            }
            let authority = origin
                .split_once("://")
                .map(|(_, rest)| rest)
                .unwrap_or(origin);
            if !authority.eq_ignore_ascii_case(host) {
                return error_response(StatusCode::FORBIDDEN, "cross-origin request rejected");
            }
        } else if headers
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.eq_ignore_ascii_case("cross-site"))
        {
            return error_response(StatusCode::FORBIDDEN, "cross-site request rejected");
        }
    }

    if path.starts_with("/api/") && !authorized(&headers, &state) {
        return error_response(StatusCode::UNAUTHORIZED, "missing or invalid API key");
    }

    let mut response = next.run(request).await;
    let out_headers = response.headers_mut();
    out_headers
        .entry(header::X_CONTENT_TYPE_OPTIONS)
        .or_insert_with(|| header::HeaderValue::from_static("nosniff"));
    out_headers
        .entry(header::REFERRER_POLICY)
        .or_insert_with(|| header::HeaderValue::from_static("no-referrer"));
    response
}

/// Map of JSON field errors used by 422 responses.
pub type FieldErrors = BTreeMap<String, String>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_parsing_handles_ports_and_ipv6() {
        assert_eq!(host_only("127.0.0.1:13426"), "127.0.0.1");
        assert_eq!(host_only("localhost"), "localhost");
        assert_eq!(host_only("[::1]:13426"), "[::1]");
        assert_eq!(host_only("evil.example:80"), "evil.example");
    }

    #[test]
    fn constant_time_compare_matches() {
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "abcd"));
    }
}
