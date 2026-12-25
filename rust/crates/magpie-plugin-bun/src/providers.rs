//! Dynamic plugin-providers.json loading for gateway hot reload.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::BunError;

/// One provider entry written by plugins into plugin-providers.json.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PluginProviderEntry {
    /// Provider id.
    pub id: String,
    /// Display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// OpenAI-compatible base URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<String>,
    /// Anthropic base URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub anthropic: Option<String>,
    /// Gemini base URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gemini: Option<String>,
    /// Generic base URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Model list (strings or objects with an id/name field).
    #[serde(default)]
    pub models: Value,
    /// API key, when stored by the plugin listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Whether the provider is disabled.
    #[serde(default)]
    pub off: bool,
    /// Additional provider fields preserved for the gateway.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl PluginProviderEntry {
    /// Extract model ids from either a string array or an array of objects.
    pub fn model_ids(&self) -> Vec<String> {
        let mut out = Vec::new();
        match &self.models {
            Value::Array(items) => {
                for item in items {
                    match item {
                        Value::String(text) => out.push(text.clone()),
                        Value::Object(map) => {
                            if let Some(id) = map
                                .get("id")
                                .or_else(|| map.get("name"))
                                .and_then(Value::as_str)
                            {
                                out.push(id.to_string());
                            }
                        }
                        _ => {}
                    }
                }
            }
            Value::Object(map) => out.extend(map.keys().cloned()),
            _ => {}
        }
        out
    }
}

/// Load <config_dir>/plugin-providers.json; accepts an array, {"providers":[...]},
/// or an id-keyed object. Missing file yields an empty list.
pub fn load_plugin_providers(config_dir: &Path) -> Result<Vec<PluginProviderEntry>, BunError> {
    let path = config_dir.join("plugin-providers.json");
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&path)?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|error| BunError::Package(format!("plugin-providers.json: {error}")))?;
    let items: Vec<Value> = match value {
        Value::Array(items) => items,
        Value::Object(mut map) => match map.remove("providers") {
            Some(Value::Array(items)) => items,
            Some(Value::Object(entries)) => entries.into_values().collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for item in items {
        let Ok(entry) = serde_json::from_value::<PluginProviderEntry>(item) else {
            continue;
        };
        if !entry.id.is_empty() && !entry.off {
            out.push(entry);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn loads_array_and_wrapped_forms() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(
            dir.path().join("plugin-providers.json"),
            json!([
                {"id": "p1", "chat": "http://127.0.0.1:1/v1", "models": ["m1", {"id": "m2"}]},
                {"id": "p2", "off": true}
            ])
            .to_string(),
        )
        .expect("write");
        let entries = load_plugin_providers(dir.path()).expect("load");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "p1");
        assert_eq!(entries[0].model_ids(), vec!["m1", "m2"]);

        std::fs::write(
            dir.path().join("plugin-providers.json"),
            json!({"providers": [{"id": "p3", "base": "http://x"}]}).to_string(),
        )
        .expect("write wrapped");
        let entries = load_plugin_providers(dir.path()).expect("load wrapped");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "p3");
        assert_eq!(entries[0].base.as_deref(), Some("http://x"));
    }
}
