//! JSON API handlers: settings, providers, groups, plugins, usage, artifacts.

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use magpie_agent::artifacts::{
    ArtifactError, is_safe_artifact_path, list_artifacts, read_artifact, sanitize_export_name,
};
use magpie_core::{
    PROVIDERS_FILE, SETTINGS_FILE, Settings, load_providers, mask_secret, save_providers,
};
use magpie_storage::{Database, write_atomic_private};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::WebState;

type FieldErrors = BTreeMap<String, String>;

fn json_response(status: StatusCode, value: Value) -> Response {
    (status, axum::Json(value)).into_response()
}

fn error_json(status: StatusCode, message: &str) -> Response {
    json_response(status, json!({ "error": message }))
}

fn field_errors(errors: FieldErrors) -> Response {
    json_response(
        StatusCode::UNPROCESSABLE_ENTITY,
        json!({ "errors": errors }),
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// `GET /api/settings` — raw settings document (unknown fields and secrets intact).
pub async fn get_settings(State(state): State<WebState>) -> Response {
    let path = state.config_dir.join(SETTINGS_FILE);
    match std::fs::read_to_string(&path) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(value) if value.is_object() => json_response(StatusCode::OK, value),
            Ok(_) => error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "settings.json is not an object",
            ),
            Err(error) => error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("settings.json is not valid JSON: {error}"),
            ),
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            json_response(StatusCode::OK, json!({}))
        }
        Err(error) => error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("failed to read settings.json: {error}"),
        ),
    }
}

/// Validate only the fields present in a settings patch.
fn validate_settings(patch: &Map<String, Value>) -> FieldErrors {
    let mut errors = FieldErrors::new();
    if let Some(port) = patch.get("port") {
        match port.as_i64() {
            Some(value) if (1024..=65535).contains(&value) => {
                if value == i64::from(magpie_core::DEFAULT_GATEWAY_PORT) {
                    errors.insert(
                        "port".to_string(),
                        format!("port {value} is reserved for the installed app; use the isolated port 13425"),
                    );
                }
            }
            _ => {
                errors.insert(
                    "port".to_string(),
                    "port must be an integer between 1024 and 65535".to_string(),
                );
            }
        }
    }
    if let Some(host) = patch.get("host")
        && !host.as_str().is_some_and(valid_host)
    {
        errors.insert(
            "host".to_string(),
            "host must be an IP address, localhost or a plain hostname".to_string(),
        );
    }
    if let Some(lan) = patch.get("lan")
        && !lan.is_boolean()
    {
        errors.insert("lan".to_string(), "lan must be a boolean".to_string());
    }
    if let Some(theme) = patch.get("theme")
        && !theme
            .as_str()
            .is_some_and(|value| matches!(value, "light" | "dark" | "system"))
    {
        errors.insert(
            "theme".to_string(),
            "theme must be light, dark or system".to_string(),
        );
    }
    if let Some(lang) = patch.get("lang")
        && !lang.as_str().is_some_and(|value| {
            matches!(
                value,
                "system" | "zh" | "en" | "ja" | "ko" | "fr" | "de" | "es" | "pt"
            )
        })
    {
        errors.insert(
            "lang".to_string(),
            "lang must be system, zh, en, ja, ko, fr, de, es or pt".to_string(),
        );
    }
    if let Some(size) = patch.get("textSize").or_else(|| patch.get("text_size"))
        && !size
            .as_i64()
            .is_some_and(|value| (50..=200).contains(&value))
    {
        errors.insert(
            "textSize".to_string(),
            "textSize must be an integer between 50 and 200".to_string(),
        );
    }
    if let Some(tray) = patch.get("tray")
        && !tray
            .as_str()
            .is_some_and(|value| matches!(value, "panel" | "window"))
    {
        errors.insert(
            "tray".to_string(),
            "tray must be panel or window".to_string(),
        );
    }
    if let Some(contrast) = patch.get("contrast")
        && !contrast
            .as_str()
            .is_some_and(|value| matches!(value, "normal" | "high" | "increased"))
    {
        errors.insert(
            "contrast".to_string(),
            "contrast must be normal, high or increased".to_string(),
        );
    }
    if let Some(accent) = patch.get("accent")
        && let Some(text) = accent.as_str()
        && !text.is_empty()
        && !(text.len() == 7
            && text.starts_with('#')
            && text[1..].chars().all(|ch| ch.is_ascii_hexdigit()))
    {
        errors.insert(
            "accent".to_string(),
            "accent must be empty or a #RRGGBB hex color".to_string(),
        );
    }
    if let Some(retry) = patch.get("retryCount")
        && !retry
            .as_i64()
            .is_some_and(|value| (0..=20).contains(&value))
    {
        errors.insert(
            "retryCount".to_string(),
            "retryCount must be an integer between 0 and 20".to_string(),
        );
    }
    for flag in [
        "redact",
        "redactPersonal",
        "maskingOff",
        "noBird",
        "dock",
        "dockNever",
        "dockWindow",
    ] {
        if let Some(value) = patch.get(flag)
            && !value.is_boolean()
        {
            errors.insert(flag.to_string(), format!("{flag} must be a boolean"));
        }
    }
    if let Some(words) = patch.get("redactWords")
        && !words
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string))
    {
        errors.insert(
            "redactWords".to_string(),
            "redactWords must be an array of strings".to_string(),
        );
    }
    if let Some(rules) = patch.get("redactRules")
        && !rules.as_array().is_some_and(|items| {
            items.iter().all(|item| {
                item.as_object().is_some_and(|object| {
                    !object.contains_key("pattern")
                        || object.get("pattern").is_some_and(Value::is_string)
                })
            })
        })
    {
        errors.insert(
            "redactRules".to_string(),
            "redactRules must be an array of rule objects".to_string(),
        );
    }
    errors
}

fn valid_host(value: &str) -> bool {
    if value.is_empty() || value.len() > 253 {
        return false;
    }
    if value.parse::<std::net::IpAddr>().is_ok() {
        return true;
    }
    value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.'))
}

/// `POST /api/settings` — merge a partial patch losslessly, validate and
/// write atomically. Field-level validation errors return 422.
pub async fn post_settings(
    State(state): State<WebState>,
    axum::Json(patch): axum::Json<Value>,
) -> Response {
    let Some(patch_object) = patch.as_object() else {
        return error_json(StatusCode::BAD_REQUEST, "body must be a JSON object");
    };
    let path = state.config_dir.join(SETTINGS_FILE);
    let mut document: Map<String, Value> = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|value| value.as_object().cloned())
            .unwrap_or_default(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(error) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("failed to read settings.json: {error}"),
            );
        }
    };
    for (key, value) in patch_object {
        document.insert(key.clone(), value.clone());
    }
    let errors = validate_settings(patch_object);
    if !errors.is_empty() {
        return field_errors(errors);
    }
    let merged = Value::Object(document.clone());
    if let Err(error) = serde_json::from_value::<Settings>(merged.clone()) {
        let mut errors = FieldErrors::new();
        errors.insert("settings".to_string(), error.to_string());
        return field_errors(errors);
    }
    let Ok(mut bytes) = serde_json::to_vec_pretty(&merged) else {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            "failed to encode settings",
        );
    };
    bytes.push(b'\n');
    if let Some(parent) = path.parent()
        && let Err(error) = std::fs::create_dir_all(parent)
    {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("failed to create config directory: {error}"),
        );
    }
    if let Err(error) = write_atomic_private(&path, &bytes) {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("failed to save settings.json: {error}"),
        );
    }
    json_response(StatusCode::OK, merged)
}

// ---------------------------------------------------------------------------
// Providers / groups / plugins
// ---------------------------------------------------------------------------

/// `GET /api/providers` — redacted provider listing (keys are masked).
pub async fn get_providers(State(state): State<WebState>) -> Response {
    let path = state.config_dir.join(PROVIDERS_FILE);
    let config = match load_providers(&path) {
        Ok(config) => config,
        Err(error) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("failed to read providers.json: {error}"),
            );
        }
    };
    let providers: Vec<Value> = config
        .providers
        .iter()
        .flatten()
        .map(|provider| {
            let mut protocols = Vec::new();
            if provider.chat.is_some() {
                protocols.push("chat");
            }
            if provider.responses.is_some() {
                protocols.push("responses");
            }
            if provider.anthropic.is_some() {
                protocols.push("anthropic");
            }
            if provider.gemini.is_some() {
                protocols.push("gemini");
            }
            json!({
                "id": provider.id,
                "name": provider.display_name.clone().or_else(|| provider.name.clone()).or_else(|| provider.id.clone()),
                "active": !provider.is_off() && !provider.hidden.unwrap_or(false),
                "models": provider.model_ids(),
                "protocols": protocols,
                "has_key": !provider.api_key().is_empty(),
                "key_masked": mask_secret(provider.api_key()),
                "chat_base": provider.chat_base(),
                "anthropic_base": provider.anthropic_base(),
                "gemini_base": provider.gemini_base(),
                "responses_base": provider.responses_base(),
            })
        })
        .collect();
    json_response(
        StatusCode::OK,
        json!({
            "providers": providers,
            "groups": config.groups.as_ref().map_or(0, Vec::len),
            "searches": config.searches.as_ref().map_or(0, Vec::len),
        }),
    )
}

fn split_models(value: Option<&Value>) -> Option<Vec<String>> {
    let value = value?;
    if let Some(text) = value.as_str() {
        return Some(
            text.split([',', '\n'])
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_string)
                .collect(),
        );
    }
    value.as_array().map(|items| {
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(str::to_string)
            .collect()
    })
}

fn validate_identifier(id: &str, noun: &str, errors: &mut FieldErrors) {
    if id.is_empty() || id.len() > 128 || id.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        errors.insert(
            format!("{noun}.id"),
            format!("{noun} id must be nonempty, control-free and without whitespace"),
        );
    }
}

/// `POST /api/providers` — add or update one provider, preserving unrelated
/// fields and any stored secret not explicitly replaced.
pub async fn post_providers(
    State(state): State<WebState>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    let Some(object) = body.as_object() else {
        return error_json(StatusCode::BAD_REQUEST, "body must be a JSON object");
    };
    let path = state.config_dir.join(PROVIDERS_FILE);
    let mut document = match load_providers(&path) {
        Ok(document) => document,
        Err(error) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("failed to read providers.json: {error}"),
            );
        }
    };
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let base_url = object
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let key = object
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let models = split_models(object.get("models")).unwrap_or_default();
    let editing = object
        .get("editing")
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut errors = FieldErrors::new();
    validate_identifier(&id, "provider", &mut errors);
    if !base_url.is_empty()
        && !(base_url.starts_with("http://") || base_url.starts_with("https://"))
    {
        errors.insert(
            "base_url".to_string(),
            "base_url must start with http:// or https://".to_string(),
        );
    }
    let existing = document.providers.as_ref().and_then(|providers| {
        providers
            .iter()
            .find(|p| p.id.as_deref() == Some(id.as_str()))
    });
    let creating = existing.is_none();
    if creating && base_url.is_empty() && !editing {
        errors.insert(
            "base_url".to_string(),
            "a new provider needs a chat base URL".to_string(),
        );
    }
    if !errors.is_empty() {
        return field_errors(errors);
    }

    if creating {
        let entries = document.providers.get_or_insert_with(Vec::new);
        entries.push(magpie_core::Provider {
            id: Some(id.clone()),
            name: Some(if name.is_empty() {
                id.clone()
            } else {
                name.clone()
            }),
            display_name: (!name.is_empty()).then(|| name.clone()),
            chat: (!base_url.is_empty()).then(|| base_url.clone()),
            models: Some(models),
            key: (!key.is_empty()).then(|| key.clone()),
            off: Some(false),
            ..magpie_core::Provider::default()
        });
    } else if let Some(entries) = document.providers.as_mut()
        && let Some(provider) = entries
            .iter_mut()
            .find(|p| p.id.as_deref() == Some(id.as_str()))
    {
        if !name.is_empty() {
            provider.name = Some(name.clone());
            if provider.display_name.is_some() {
                provider.display_name = Some(name.clone());
            }
        }
        if object.contains_key("models") {
            provider.models = Some(models);
        }
        if !base_url.is_empty() {
            provider.chat = Some(base_url.clone());
        }
        if !key.is_empty() {
            provider.key = Some(key.clone());
        }
    }
    if let Err(error) = save_providers(&path, &document) {
        return error_json(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("failed to save providers.json: {error}"),
        );
    }
    let status = if creating {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    json_response(
        status,
        json!({ "id": id, "created": creating, "saved": true }),
    )
}

/// `GET /api/groups` — routing group documents.
pub async fn get_groups(State(state): State<WebState>) -> Response {
    let path = state.config_dir.join(PROVIDERS_FILE);
    let config = match load_providers(&path) {
        Ok(config) => config,
        Err(error) => {
            return error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                &format!("failed to read providers.json: {error}"),
            );
        }
    };
    let groups: Vec<Value> = config
        .groups
        .iter()
        .flatten()
        .filter_map(|group| serde_json::to_value(group).ok())
        .collect();
    json_response(StatusCode::OK, json!({ "groups": groups }))
}

/// `GET /api/plugins` — plugins.json plus installed package directories.
pub async fn get_plugins(State(state): State<WebState>) -> Response {
    let path = state.config_dir.join(magpie_core::PLUGINS_FILE);
    let config: Value = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(Value::Null),
        Err(_) => Value::Null,
    };
    let mut installed = Vec::new();
    if let Ok(entries) = std::fs::read_dir(state.config_dir.join("plugins")) {
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && !name.starts_with('.')
            {
                installed.push(name.to_string());
            }
        }
    }
    installed.sort();
    json_response(
        StatusCode::OK,
        json!({
            "plugins": config.get("plugins").cloned().unwrap_or_else(|| json!([])),
            "installed": installed,
            "status": "read-only listing",
        }),
    )
}

// ---------------------------------------------------------------------------
// Usage
// ---------------------------------------------------------------------------

fn range_cutoff(range: &str, now: i64) -> i64 {
    match range {
        "24h" => now - 24 * 3600 * 1000,
        "7d" => now - 7 * 24 * 3600 * 1000,
        "30d" => now - 30 * 24 * 3600 * 1000,
        _ => 0,
    }
}

fn csv_cell(value: &str) -> String {
    // Neutralize spreadsheet formula prefixes before quoting.
    let safe = if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_string()
    };
    if safe.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", safe.replace('"', "\"\""))
    } else {
        safe
    }
}

/// `GET /api/usage?range=24h|7d|30d|all&format=json|csv` — SQLite aggregation.
pub async fn get_usage(
    State(state): State<WebState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let range = query
        .get("range")
        .cloned()
        .unwrap_or_else(|| "all".to_string());
    if !matches!(range.as_str(), "24h" | "7d" | "30d" | "all") {
        return error_json(StatusCode::BAD_REQUEST, "range must be 24h, 7d, 30d or all");
    }
    let format = query
        .get("format")
        .cloned()
        .unwrap_or_else(|| "json".to_string());
    if !matches!(format.as_str(), "json" | "csv") {
        return error_json(StatusCode::BAD_REQUEST, "format must be json or csv");
    }
    let db_path = state.config_dir.join("usage.db");
    if !db_path.exists() {
        if format == "csv" {
            return (
                [
                    (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
                    (header::CONTENT_DISPOSITION, "attachment; filename=\"usage.csv\""),
                ],
                "ts_ms,provider_id,model,protocol,caller_key_id,prompt_tokens,completion_tokens,total_tokens,cost_usd,status,stream,latency_ms\n",
            )
                .into_response();
        }
        return json_response(
            StatusCode::OK,
            json!({
                "range": range,
                "overview": {"requests": 0, "prompt_tokens": 0, "completion_tokens": 0, "cached_tokens": 0, "total_tokens": 0, "cost_usd": 0.0, "avg_latency_ms": 0.0, "errors": 0},
                "series": [],
                "models": [],
                "sessions": [],
                "recent": [],
                "artifacts": {"docs": 0, "bytes": 0}
            }),
        );
    }
    let Ok(db) = Database::open(&db_path) else {
        return error_json(StatusCode::INTERNAL_SERVER_ERROR, "failed to open usage.db");
    };
    let cutoff = range_cutoff(&range, now_ms());
    if format == "csv" {
        return usage_csv(&db, cutoff);
    }
    let conn = db.conn();
    let overview = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(prompt_tokens),0), COALESCE(SUM(completion_tokens),0),
                    COALESCE(SUM(cache_read_tokens),0), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0),
                    COALESCE(AVG(latency_ms),0), COALESCE(SUM(CASE WHEN status >= 400 THEN 1 ELSE 0 END),0)
             FROM usage_records WHERE ts_ms >= ?1",
            [cutoff],
            |row| {
                Ok(json!({
                    "requests": row.get::<_, i64>(0)?,
                    "prompt_tokens": row.get::<_, i64>(1)?,
                    "completion_tokens": row.get::<_, i64>(2)?,
                    "cached_tokens": row.get::<_, i64>(3)?,
                    "total_tokens": row.get::<_, i64>(4)?,
                    "cost_usd": row.get::<_, f64>(5)?,
                    "avg_latency_ms": row.get::<_, f64>(6)?,
                    "errors": row.get::<_, i64>(7)?,
                }))
            },
        )
        .unwrap_or_else(|_| json!({"requests": 0}));

    let mut series = Vec::new();
    if let Ok(mut statement) = conn.prepare(
        "SELECT date(ts_ms / 1000, 'unixepoch') AS day, COUNT(*), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0)
         FROM usage_records WHERE ts_ms >= ?1 GROUP BY day ORDER BY day LIMIT 400",
    ) && let Ok(rows) = statement.query_map([cutoff], |row| {
        Ok(json!({
            "day": row.get::<_, Option<String>>(0)?.unwrap_or_else(|| "unknown".to_string()),
            "requests": row.get::<_, i64>(1)?,
            "tokens": row.get::<_, i64>(2)?,
            "cost_usd": row.get::<_, f64>(3)?,
        }))
    }) {
        for row in rows.flatten() {
            series.push(row);
        }
    }

    let mut models = Vec::new();
    if let Ok(mut statement) = conn.prepare(
        "SELECT COALESCE(model, 'unknown'), COUNT(*), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0)
         FROM usage_records WHERE ts_ms >= ?1 GROUP BY 1 ORDER BY 3 DESC LIMIT 100",
    ) && let Ok(rows) = statement.query_map([cutoff], |row| {
        Ok(json!({
            "model": row.get::<_, String>(0)?,
            "requests": row.get::<_, i64>(1)?,
            "tokens": row.get::<_, i64>(2)?,
            "cost_usd": row.get::<_, f64>(3)?,
        }))
    }) {
        for row in rows.flatten() {
            models.push(row);
        }
    }

    let mut sessions = Vec::new();
    if let Ok(mut statement) = conn.prepare(
        "SELECT COALESCE(caller_key_id, 'local'), COUNT(*), COALESCE(SUM(total_tokens),0), COALESCE(SUM(cost_usd),0), MAX(ts_ms)
         FROM usage_records WHERE ts_ms >= ?1 GROUP BY 1 ORDER BY 5 DESC LIMIT 100",
    ) && let Ok(rows) = statement.query_map([cutoff], |row| {
        Ok(json!({
            "caller": row.get::<_, String>(0)?,
            "requests": row.get::<_, i64>(1)?,
            "tokens": row.get::<_, i64>(2)?,
            "cost_usd": row.get::<_, f64>(3)?,
            "last_ts_ms": row.get::<_, i64>(4)?,
        }))
    }) {
        for row in rows.flatten() {
            sessions.push(row);
        }
    }

    let mut recent = Vec::new();
    if let Ok(mut statement) = conn.prepare(
        "SELECT ts_ms, provider_id, model, protocol, caller_key_id, prompt_tokens, completion_tokens, cache_read_tokens,
                total_tokens, cost_usd, status, stream, latency_ms
         FROM usage_records WHERE ts_ms >= ?1 ORDER BY ts_ms DESC LIMIT 100",
    ) && let Ok(rows) = statement.query_map([cutoff], |row| {
        Ok(json!({
            "ts_ms": row.get::<_, i64>(0)?,
            "provider_id": row.get::<_, Option<String>>(1)?,
            "model": row.get::<_, Option<String>>(2)?,
            "protocol": row.get::<_, Option<String>>(3)?,
            "caller_key_id": row.get::<_, Option<String>>(4)?,
            "prompt_tokens": row.get::<_, i64>(5)?,
            "completion_tokens": row.get::<_, i64>(6)?,
            "cache_read_tokens": row.get::<_, i64>(7)?,
            "total_tokens": row.get::<_, i64>(8)?,
            "cost_usd": row.get::<_, f64>(9)?,
            "status": row.get::<_, Option<i64>>(10)?,
            "stream": row.get::<_, i64>(11)? != 0,
            "latency_ms": row.get::<_, Option<i64>>(12)?,
        }))
    }) {
        for row in rows.flatten() {
            recent.push(row);
        }
    }

    let (docs, bytes) = db.artifact_totals().unwrap_or((0, 0));
    json_response(
        StatusCode::OK,
        json!({
            "range": range,
            "overview": overview,
            "series": series,
            "models": models,
            "sessions": sessions,
            "recent": recent,
            "artifacts": {"docs": docs, "bytes": bytes},
        }),
    )
}

fn usage_csv(db: &Database, cutoff: i64) -> Response {
    let mut out = String::from(
        "ts_ms,provider_id,model,protocol,caller_key_id,prompt_tokens,completion_tokens,total_tokens,cost_usd,status,stream,latency_ms\n",
    );
    if let Ok(mut statement) = db.conn().prepare(
        "SELECT ts_ms, provider_id, model, protocol, caller_key_id, prompt_tokens, completion_tokens,
                total_tokens, cost_usd, status, stream, latency_ms
         FROM usage_records WHERE ts_ms >= ?1 ORDER BY ts_ms DESC LIMIT 50000",
    ) && let Ok(rows) = statement.query_map([cutoff], |row| {
        let text = |index: usize| row.get::<_, Option<String>>(index).ok().flatten().unwrap_or_default();
        Ok(format!(
            "{},{},{},{},{},{},{},{},{:.6},{},{},{}",
            row.get::<_, i64>(0)?,
            csv_cell(&text(1)),
            csv_cell(&text(2)),
            csv_cell(&text(3)),
            csv_cell(&text(4)),
            row.get::<_, i64>(5)?,
            row.get::<_, i64>(6)?,
            row.get::<_, i64>(7)?,
            row.get::<_, f64>(8)?,
            row.get::<_, Option<i64>>(9)?.map_or_else(String::new, |v| v.to_string()),
            row.get::<_, i64>(10)?,
            row.get::<_, Option<i64>>(11)?.map_or_else(String::new, |v| v.to_string()),
        ))
    }) {
        for line in rows.flatten() {
            out.push_str(&line);
            out.push('\n');
        }
    }
    (
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"magpie-usage.csv\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        out,
    )
        .into_response()
}

// ---------------------------------------------------------------------------
// Artifacts
// ---------------------------------------------------------------------------

const ARTIFACT_CSP: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; sandbox; base-uri 'none'; form-action 'none'";

fn artifact_error(error: ArtifactError) -> Response {
    match error {
        ArtifactError::InvalidPath(message) => error_json(
            StatusCode::BAD_REQUEST,
            &format!("invalid artifact path: {message}"),
        ),
        ArtifactError::NotFound(message) => error_json(
            StatusCode::NOT_FOUND,
            &format!("artifact not found: {message}"),
        ),
        ArtifactError::TooLarge { .. } => {
            error_json(StatusCode::PAYLOAD_TOO_LARGE, "artifact too large")
        }
        ArtifactError::Database(message) | ArtifactError::Io(message) => {
            error_json(StatusCode::INTERNAL_SERVER_ERROR, &message)
        }
    }
}

fn harden_artifact_headers(builder: &mut axum::http::HeaderMap) {
    builder.insert(
        header::CONTENT_SECURITY_POLICY,
        header::HeaderValue::from_static(ARTIFACT_CSP),
    );
    builder.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        header::HeaderValue::from_static("nosniff"),
    );
    builder.insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
    builder.insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    builder.insert(
        header::X_FRAME_OPTIONS,
        header::HeaderValue::from_static("DENY"),
    );
}

/// `GET /api/artifacts` — document listing and totals.
pub async fn get_artifacts(State(state): State<WebState>) -> Response {
    match list_artifacts(&state.config_dir.join("usage.db"), 500) {
        Ok(listing) => json_response(
            StatusCode::OK,
            serde_json::to_value(listing).unwrap_or(json!({})),
        ),
        Err(error) => artifact_error(error),
    }
}

/// `GET /api/artifacts/content?path=/...` — metadata and body with CSP headers.
pub async fn get_artifact_content(
    State(state): State<WebState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(path) = query.get("path") else {
        return error_json(StatusCode::BAD_REQUEST, "missing path query parameter");
    };
    if !is_safe_artifact_path(path) {
        return error_json(StatusCode::BAD_REQUEST, "invalid artifact path");
    }
    match read_artifact(&state.config_dir.join("usage.db"), path) {
        Ok(body) => {
            let value = serde_json::to_value(body).unwrap_or(json!({}));
            let mut response = json_response(StatusCode::OK, value);
            harden_artifact_headers(response.headers_mut());
            response
        }
        Err(error) => artifact_error(error),
    }
}

/// `GET /api/artifacts/export?path=/...` — attachment download.
pub async fn get_artifact_export(
    State(state): State<WebState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let Some(path) = query.get("path") else {
        return error_json(StatusCode::BAD_REQUEST, "missing path query parameter");
    };
    if !is_safe_artifact_path(path) {
        return error_json(StatusCode::BAD_REQUEST, "invalid artifact path");
    }
    match read_artifact(&state.config_dir.join("usage.db"), path) {
        Ok(body) => {
            let file_name = sanitize_export_name(path);
            let mut response = (
                [
                    (header::CONTENT_TYPE, "application/octet-stream".to_string()),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename=\"{file_name}\""),
                    ),
                ],
                body.body,
            )
                .into_response();
            harden_artifact_headers(response.headers_mut());
            response
        }
        Err(error) => artifact_error(error),
    }
}

/// `POST /api/artifacts/share` — mint a local capability token for an artifact.
pub async fn post_artifact_share(
    State(state): State<WebState>,
    axum::Json(body): axum::Json<Value>,
) -> Response {
    let Some(path) = body.get("path").and_then(Value::as_str) else {
        return error_json(StatusCode::BAD_REQUEST, "missing path");
    };
    if !is_safe_artifact_path(path) {
        return error_json(StatusCode::BAD_REQUEST, "invalid artifact path");
    }
    if let Err(error) = read_artifact(&state.config_dir.join("usage.db"), path) {
        return artifact_error(error);
    }
    let mut hasher = Sha256::new();
    hasher.update(state.local_key.as_bytes());
    hasher.update(b"|share|");
    hasher.update(now_ms().to_le_bytes());
    hasher.update(path.as_bytes());
    let digest = hasher.finalize();
    let token: String = digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if let Ok(mut shares) = state.shares.lock() {
        shares.insert(token.clone(), path.to_string());
    }
    json_response(
        StatusCode::OK,
        json!({ "token": token, "url": format!("/share/{token}"), "path": path }),
    )
}

/// `GET /share/{token}` — capability URL serving the artifact as plain text
/// with a sandbox CSP and no third-party references.
pub async fn get_share(
    State(state): State<WebState>,
    AxumPath(token): AxumPath<String>,
) -> Response {
    if token.len() < 16 || !token.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return error_json(StatusCode::NOT_FOUND, "share link not found");
    }
    let path = state
        .shares
        .lock()
        .ok()
        .and_then(|shares| shares.get(&token).cloned());
    let Some(path) = path else {
        return error_json(StatusCode::NOT_FOUND, "share link not found");
    };
    match read_artifact(&state.config_dir.join("usage.db"), &path) {
        Ok(body) => {
            let mut response = (
                [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                body.body,
            )
                .into_response();
            harden_artifact_headers(response.headers_mut());
            response
        }
        Err(error) => artifact_error(error),
    }
}

/// `GET /api/artifacts/link-check?url=...` — local (non-fetching) external
/// link inspection: scheme allow-list, credentials, loopback classification.
pub async fn get_link_check(Query(query): Query<HashMap<String, String>>) -> Response {
    let Some(raw) = query.get("url") else {
        return error_json(StatusCode::BAD_REQUEST, "missing url query parameter");
    };
    let url = raw.trim();
    if url.is_empty()
        || url.len() > 2048
        || url.chars().any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return error_json(StatusCode::BAD_REQUEST, "invalid url");
    }
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => ("".to_string(), url),
    };
    let allowed_scheme = matches!(scheme.as_str(), "http" | "https");
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let has_credentials = authority.contains('@');
    let host_port = authority.rsplit('@').next().unwrap_or(authority);
    let host = if host_port.starts_with('[') {
        host_port
            .split(']')
            .next()
            .map_or("", |value| &value[1..])
            .to_string()
    } else {
        host_port
            .split(':')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let is_loopback = host == "localhost"
        || host == "::1"
        || host
            .parse::<std::net::IpAddr>()
            .map(|addr| match addr {
                std::net::IpAddr::V4(v4) => v4.is_loopback() || v4.is_private(),
                std::net::IpAddr::V6(v6) => v6.is_loopback(),
            })
            .unwrap_or(false);
    let redacted = format!(
        "{}://{}{}",
        scheme,
        host_port,
        if rest.contains('?') {
            "?<redacted>"
        } else {
            ""
        }
    );
    json_response(
        StatusCode::OK,
        json!({
            "url": redacted,
            "scheme": scheme,
            "host": host,
            "allowed_scheme": allowed_scheme,
            "has_credentials": has_credentials,
            "is_loopback_or_private": is_loopback,
            "fetched": false,
            "note": "link check is local-only and never performs outbound requests",
        }),
    )
}

/// Helper for callers: current artifact database path for a config dir.
pub fn artifact_db_path(config_dir: &std::path::Path) -> std::path::PathBuf {
    config_dir.join("usage.db")
}
