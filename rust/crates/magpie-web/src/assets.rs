//! Embedded upstream GUI assets and landing/browser-extension pages.
//!
//! Only the three entry files (`index.html`, `app.css`, `app.js`, ~2 MiB
//! total) are embedded so the binary stays under the size gate; the remaining
//! per-widget JS/SVG files are served from disk when present in a packaging
//! layout and are otherwise 404.

use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;

/// Entry assets embedded from the upstream bundle.
#[derive(RustEmbed)]
#[folder = "../../../internal/gui/assets/"]
#[include = "index.html"]
#[include = "app.css"]
#[include = "app.js"]
pub struct WebAssets;

const CSP_STATIC: &str = "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'";

fn serve_embedded(name: &str) -> Response {
    if name.contains("..") || name.starts_with('/') || name.contains('\\') {
        return (StatusCode::BAD_REQUEST, "invalid asset path").into_response();
    }
    let Some(asset) = WebAssets::get(name) else {
        return (StatusCode::NOT_FOUND, "asset not found").into_response();
    };
    let content_type = match name.rsplit_once('.').map(|(_, ext)| ext) {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "application/javascript; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_SECURITY_POLICY, CSP_STATIC),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        asset.data.into_owned(),
    )
        .into_response()
}

/// `GET /` — embedded index document.
pub async fn index() -> Response {
    serve_embedded("index.html")
}

/// `GET /assets/{*path}` — embedded CSS/JS entry files.
pub async fn asset(Path(path): Path<String>) -> Response {
    serve_embedded(&path)
}

const SIGNIN_HTML: &str = r#"<!doctype html>
<html lang="zh">
<head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>MagpieRS · Sign in</title>
<style>body{font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;margin:0;min-height:100vh;display:grid;place-items:center;background:#0f1216;color:#e8edf2}main{width:min(420px,90vw);padding:28px;border-radius:14px;background:#171b22;border:1px solid #2a313c}h1{font-size:18px;margin:0 0 6px}p{color:#93a1b1;font-size:13px;line-height:1.5}code{background:#0f1216;padding:2px 6px;border-radius:6px}input{display:block;margin:10px 0;padding:9px 11px;width:100%;box-sizing:border-box;border-radius:8px;border:1px solid #2a313c;background:#0f1216;color:#e8edf2}button{padding:9px 14px;border-radius:8px;border:0;background:#4b8bf5;color:white;font-weight:600}small{display:block;margin-top:10px;color:#6c7a89}</style></head>
<body><main><h1>MagpieRS 本地网关</h1>
<p>设置页与 Web UI 仅监听本机回环地址。请在请求头携带 <code>x-magpie-key</code>（位于隔离配置目录的 <code>web.key</code>）访问 <code>/api/settings</code>。</p>
<form method="get" action="/"><input name="key" placeholder="x-magpie-key" autocomplete="off"><button type="submit">打开 Web UI</button></form>
<small>Loopback only · no external requests · CSP sandboxed pages</small></main></body></html>"#;

const CSP_LANDING: &str = "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

/// `GET /signin` — static landing page with strict CSP.
pub async fn signin_page() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/html; charset=utf-8"),
            (header::CONTENT_SECURITY_POLICY, CSP_LANDING),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_FRAME_OPTIONS, "DENY"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        SIGNIN_HTML,
    )
        .into_response()
}

/// `GET /api/browserext/ping` — local protocol skeleton for the browser extension.
pub async fn browserext_ping() -> Response {
    axum::Json(serde_json::json!({
        "protocol": "magpie-rs-browserext/1",
        "name": "MagpieRS",
        "endpoints": ["/api/settings", "/api/providers", "/api/groups", "/api/plugins", "/api/usage", "/api/artifacts"],
        "local_only": true
    }))
    .into_response()
}
