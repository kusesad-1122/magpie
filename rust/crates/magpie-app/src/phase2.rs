//! Phase 2 CLI commands: plugins list/install/remove/status.
//!
//! Every command resolves the config directory explicitly (--config-dir or
//! MAGPIE_CONFIG_DIR) and refuses to touch the real ~/.config/magpie.

use std::path::Path;
use std::process::ExitCode;

use serde_json::{Value, json};

use magpie_core::load_plugins;
use magpie_plugin_bun::{
    BunRuntime, HostConfig, PackageManager, PluginHostManager, list_installed,
    load_plugin_providers, plugins_dir,
};

use crate::phase1::resolve_cli_config_dir;

type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Summary of installed plugin packages and dynamic plugin providers.
pub fn plugins_summary(dir: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let packages = list_installed(dir)?;
    let providers = load_plugin_providers(dir)?;
    let plugins_json = load_plugins(&dir.join(magpie_core::PLUGINS_FILE))?;
    let configured = plugins_json.plugins.as_ref().map_or(0, Vec::len);
    Ok(json!({
        "config_dir": dir.display().to_string(),
        "plugins_dir": plugins_dir(dir).display().to_string(),
        "installed_count": packages.len(),
        "installed": packages,
        "configured_count": configured,
        "providers": providers,
        "providers_count": providers.len(),
    }))
}

/// Runtime and host status summary without starting a host process.
pub fn host_status_summary(dir: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    let runtime = BunRuntime::discover()?;
    let summary = plugins_summary(dir)?;
    let manager = PluginHostManager::new(HostConfig::new(dir));
    let metrics = manager.metrics();
    let fallback_path = dir.join("plugin-host").join("js-fallback.json");
    let fallbacks: Value = std::fs::read_to_string(&fallback_path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({}));
    Ok(json!({
        "config_dir": dir.display().to_string(),
        "bun": runtime.map(|rt| json!({
            "path": rt.path.display().to_string(),
            "source": format!("{:?}", rt.source),
            "version": rt.version,
        })),
        "plugins": summary,
        "host": metrics,
        "js_fallbacks": fallbacks,
        "idle_timeout_secs": magpie_plugin_bun::IDLE_TIMEOUT_DEFAULT_SECS,
        "rss_recycle_threshold_bytes": magpie_plugin_bun::RSS_RECYCLE_THRESHOLD_BYTES,
    }))
}

/// magpie-rs plugins list
pub fn cmd_plugins_list(config_dir: Option<&Path>, json_output: bool) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let summary = plugins_summary(&dir)?;
    if json_output {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!(
            "config_dir: {}",
            summary["config_dir"].as_str().unwrap_or_default()
        );
        println!(
            "plugins_dir: {}",
            summary["plugins_dir"].as_str().unwrap_or_default()
        );
        println!("installed: {}", summary["installed_count"]);
        if let Some(items) = summary["installed"].as_array() {
            for item in items {
                println!(
                    "  {} {} {}",
                    item["name"].as_str().unwrap_or_default(),
                    item["version"].as_str().unwrap_or_default(),
                    item["path"].as_str().unwrap_or_default()
                );
            }
        }
        println!("plugin_providers: {}", summary["providers_count"]);
    }
    Ok(ExitCode::SUCCESS)
}

/// magpie-rs plugins install <spec>
pub fn cmd_plugins_install(config_dir: Option<&Path>, spec: &str) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let runtime = BunRuntime::require()?;
    let manager = PackageManager::from_runtime(&dir, &runtime);
    let runtime_handle = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime_handle.block_on(manager.add(spec))?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(ExitCode::SUCCESS)
}

/// magpie-rs plugins remove <name>
pub fn cmd_plugins_remove(config_dir: Option<&Path>, name: &str) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let runtime = BunRuntime::require()?;
    let manager = PackageManager::from_runtime(&dir, &runtime);
    let runtime_handle = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime_handle.block_on(manager.remove(name))?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(ExitCode::SUCCESS)
}

/// magpie-rs plugins status
pub fn cmd_plugins_status(config_dir: Option<&Path>, json_output: bool) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let status = host_status_summary(&dir)?;
    if json_output {
        println!("{}", serde_json::to_string_pretty(&status)?);
    } else {
        println!("config_dir: {}", dir.display());
        match status.get("bun") {
            Some(Value::Object(bun)) => println!(
                "bun: {} ({})",
                bun["path"].as_str().unwrap_or_default(),
                bun["source"].as_str().unwrap_or_default()
            ),
            _ => println!("bun: not found (set MAGPIE_BUN_BIN)"),
        }
        println!(
            "installed_plugins: {}",
            status["plugins"]["installed_count"]
        );
        println!("plugin_providers: {}", status["plugins"]["providers_count"]);
        println!("host_running: {}", status["host"]["running"]);
        println!(
            "idle_timeout_secs: {} / rss_recycle_threshold_bytes: {}",
            status["idle_timeout_secs"], status["rss_recycle_threshold_bytes"]
        );
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_reports_installed_packages_and_providers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let package = dir
            .path()
            .join("plugins")
            .join("node_modules")
            .join("demo-plugin");
        std::fs::create_dir_all(&package).expect("mkdir");
        std::fs::write(
            package.join("package.json"),
            json!({"name": "demo-plugin", "version": "1.2.3", "main": "index.mjs"}).to_string(),
        )
        .expect("package");
        std::fs::write(
            dir.path().join("plugin-providers.json"),
            json!([{"id": "plug", "chat": "http://127.0.0.1:9/v1", "models": ["pm"]}]).to_string(),
        )
        .expect("providers");
        let summary = plugins_summary(dir.path()).expect("summary");
        assert_eq!(summary["installed_count"], 1);
        assert_eq!(summary["installed"][0]["name"], "demo-plugin");
        assert_eq!(summary["installed"][0]["version"], "1.2.3");
        assert_eq!(summary["providers_count"], 1);
        assert_eq!(summary["providers"][0]["id"], "plug");
    }

    #[test]
    fn status_summary_includes_policy_defaults() {
        let dir = tempfile::tempdir().expect("tempdir");
        let status = host_status_summary(dir.path()).expect("status");
        assert_eq!(status["idle_timeout_secs"], 300);
        assert_eq!(status["rss_recycle_threshold_bytes"], 268435456);
        assert_eq!(status["host"]["running"], false);
    }

    #[test]
    fn plugins_commands_require_explicit_config_dir() {
        if std::env::var_os("MAGPIE_CONFIG_DIR").is_none() {
            assert!(resolve_cli_config_dir(None).is_err());
        }
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            resolve_cli_config_dir(Some(dir.path())).expect("explicit"),
            dir.path().to_path_buf()
        );
    }
}
