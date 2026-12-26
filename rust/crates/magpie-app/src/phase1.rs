//! Phase 1 CLI commands: `serve`, `status`, `models`, `config validate`,
//! `config diff` and `caller-key list`.
//!
//! Every command resolves its config directory explicitly (flag or
//! `MAGPIE_CONFIG_DIR`); the Phase 1 commands never fall back to the real
//! `~/.config/magpie/` directory.

use std::collections::BTreeSet;
use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use serde_json::Value;

use magpie_core::{
    CALLER_KEYS_FILE, CONFIG_DIR_ENV, GATEWAY_FILE, LIBRARY_FILE, LOGINS_FILE, PLUGINS_FILE,
    PROVIDERS_FILE, SETTINGS_FILE, load_caller_keys, load_gateway_file, load_library, load_logins,
    load_plugins, load_providers, load_settings, mask_secret, resolve_config_dir,
};
use magpie_gateway::GatewayRuntime;

type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

/// Files compared by `config diff` and validated by `config validate`.
const CONFIG_FILES: &[&str] = &[
    SETTINGS_FILE,
    PROVIDERS_FILE,
    PLUGINS_FILE,
    LIBRARY_FILE,
    CALLER_KEYS_FILE,
    LOGINS_FILE,
    GATEWAY_FILE,
];

/// Resolve the config directory for Phase 1 commands.
///
/// Priority: explicit `--config-dir` flag, then `MAGPIE_CONFIG_DIR`. When
/// neither is set the command refuses instead of touching the live
/// `~/.config/magpie/` directory.
pub fn resolve_cli_config_dir(flag: Option<&Path>) -> Result<PathBuf, String> {
    let dir = if let Some(dir) = flag.filter(|dir| !dir.as_os_str().is_empty()) {
        dir.to_path_buf()
    } else if let Some(dir) = std::env::var_os(CONFIG_DIR_ENV).map(PathBuf::from)
        && !dir.as_os_str().is_empty()
    {
        dir
    } else {
        return Err(format!(
            "refusing to use the default ~/.config/magpie; pass --config-dir or set {CONFIG_DIR_ENV} (resolved default: {})",
            resolve_config_dir(None, std::env::var_os("HOME").map(PathBuf::from).as_deref())
                .display()
        ));
    };
    assert_isolated_path(&dir)?;
    Ok(dir)
}

/// Assert that an isolated configuration path does not alias protected live
/// resources (the default config dir, the installed app, LaunchAgents, the
/// real home Claude/Codex folders, or the workspace `.breezell/` directory).
///
/// Returns the canonical path when it exists so callers can compare safely.
pub fn assert_isolated_path(path: &Path) -> Result<PathBuf, String> {
    if path.as_os_str().is_empty() {
        return Err("isolated path must not be empty".to_string());
    }
    let resolved = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut protected = Vec::new();
    if let Some(home) = &home {
        protected.push(home.join(".config/magpie"));
        protected.push(home.join("Library/LaunchAgents"));
        protected.push(home.join(".claude"));
        protected.push(home.join(".codex"));
        protected.push(home.join(".breezell"));
    }
    protected.push(PathBuf::from("/Applications/magpie.app"));
    protected.push(PathBuf::from("/Users/kuse/Projects/magpie-rs/.breezell"));
    for live in protected {
        let live = live.canonicalize().unwrap_or(live);
        if resolved == live || resolved.starts_with(&live) {
            return Err(format!(
                "refusing protected live path: {}",
                resolved.display()
            ));
        }
    }
    Ok(resolved)
}

/// Assert that a cutover/rollback rehearsal target is confined to `sandbox_root`
/// and never touches protected live resources.
pub fn assert_inside_sandbox(sandbox_root: &Path, target: &Path) -> Result<(), String> {
    let sandbox = assert_isolated_path(sandbox_root)?;
    let resolved = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    if !resolved.starts_with(&sandbox) {
        return Err(format!(
            "target {} escapes sandbox {}",
            resolved.display(),
            sandbox.display()
        ));
    }
    Ok(())
}

/// `magpie-rs serve`: run the gateway until SIGINT/SIGTERM.
pub fn cmd_serve(
    host: &str,
    port: u16,
    config_dir: Option<&Path>,
    log_level: &str,
) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let gateway = GatewayRuntime::start(&dir, host, port, "serve").await?;
        let addr = gateway.addr();
        println!("magpie-rs serve listening on http://{addr}");
        println!("config_dir: {}", dir.display());
        println!("log_level: {log_level}");
        println!("providers: {}", gateway.state().provider_ids().len());
        shutdown_signal().await;
        gateway.shutdown().await?;
        println!("magpie-rs serve stopped");
        Ok(ExitCode::SUCCESS)
    })
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        if let Ok(mut signal) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            signal.recv().await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

fn file_exists(dir: &Path, name: &str) -> bool {
    dir.join(name).is_file()
}

/// `magpie-rs status`: summarize config and whether the gateway port answers.
pub fn cmd_status(
    config_dir: Option<&Path>,
    host: &str,
    port: u16,
    json_output: bool,
) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let settings = load_settings(&dir.join(SETTINGS_FILE))?;
    let providers = load_providers(&dir.join(PROVIDERS_FILE))?;
    let keys = load_caller_keys(&dir.join(CALLER_KEYS_FILE))?;
    let plugins = load_plugins(&dir.join(PLUGINS_FILE))?;
    let library = load_library(&dir.join(LIBRARY_FILE))?;
    let gateway = load_gateway_file(&dir.join(GATEWAY_FILE))?;
    let target_addr = gateway
        .addr
        .clone()
        .and_then(|addr| addr.parse::<SocketAddr>().ok())
        .unwrap_or_else(|| {
            format!("{host}:{port}")
                .parse()
                .unwrap_or_else(|_| SocketAddr::from(([127, 0, 0, 1], port)))
        });
    let reachable = TcpStream::connect_timeout(&target_addr, Duration::from_millis(200)).is_ok();
    let summary = serde_json::json!({
        "config_dir": dir.display().to_string(),
        "settings_present": file_exists(&dir, SETTINGS_FILE),
        "settings_known_fields": settings.extra.len() + magpie_core::SETTINGS_FIELD_TAGS.len(),
        "providers": providers.active_providers().count(),
        "caller_keys": keys.len(),
        "plugins": plugins.plugins.as_ref().map_or(0, Vec::len),
        "library_present": library.plugins_offered.is_some() || file_exists(&dir, LIBRARY_FILE),
        "gateway_addr": gateway.addr,
        "gateway_pid": gateway.pid,
        "gateway_reachable": reachable,
        "checked_addr": target_addr.to_string(),
    });
    if json_output {
        println!("{}", serde_json::to_string_pretty(&summary)?);
    } else {
        println!("config_dir: {}", dir.display());
        println!("providers: {}", summary["providers"]);
        println!("caller_keys: {}", summary["caller_keys"]);
        println!("plugins: {}", summary["plugins"]);
        println!("gateway_addr: {}", summary["gateway_addr"]);
        println!("gateway_reachable: {reachable} ({target_addr})");
    }
    Ok(ExitCode::SUCCESS)
}

/// `magpie-rs models`: list model ids from active providers.
pub fn cmd_models(config_dir: Option<&Path>, json_output: bool) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let providers = load_providers(&dir.join(PROVIDERS_FILE))?;
    let mut entries = Vec::new();
    for provider in providers.active_providers() {
        let provider_id = provider.id.clone().unwrap_or_default();
        for model in provider.model_ids() {
            entries.push(serde_json::json!({
                "id": model,
                "owned_by": provider_id,
            }));
        }
    }
    if json_output {
        println!("{}", serde_json::to_string_pretty(&entries)?);
    } else {
        for entry in &entries {
            println!(
                "{}\t{}",
                entry["owned_by"].as_str().unwrap_or(""),
                entry["id"].as_str().unwrap_or("")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `magpie-rs config validate`: load every known config file and report errors.
pub fn cmd_config_validate(config_dir: Option<&Path>) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let mut failed = false;
    for file in CONFIG_FILES {
        let path = dir.join(file);
        if !path.exists() {
            println!("missing (ok) {file}");
            continue;
        }
        let result: Result<(), String> = match *file {
            SETTINGS_FILE => load_settings(&path).map(|_| ()).map_err(|e| e.to_string()),
            PROVIDERS_FILE => load_providers(&path).map(|_| ()).map_err(|e| e.to_string()),
            PLUGINS_FILE => load_plugins(&path).map(|_| ()).map_err(|e| e.to_string()),
            LIBRARY_FILE => load_library(&path).map(|_| ()).map_err(|e| e.to_string()),
            CALLER_KEYS_FILE => load_caller_keys(&path)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            LOGINS_FILE => load_logins(&path).map(|_| ()).map_err(|e| e.to_string()),
            GATEWAY_FILE => load_gateway_file(&path)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            _ => Ok(()),
        };
        match result {
            Ok(()) => println!("ok {file}"),
            Err(error) => {
                failed = true;
                println!("error {file}: {error}");
            }
        }
    }
    Ok(if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    })
}

/// Whether a JSON key should be masked in diff output.
pub fn is_sensitive_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    [
        "secret",
        "token",
        "password",
        "passwd",
        "cookie",
        "authorization",
        "apikey",
        "api_key",
        "auth",
        "profile",
        "credential",
        "private",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
        || lower == "key"
        || lower == "keys"
        || lower == "lankey"
        || lower == "githubtoken"
        || lower == "updatehooktoken"
}

/// Mask a value for diff display: sensitive leaves become masked strings.
fn masked_display(path_sensitive: bool, value: &Value) -> String {
    if path_sensitive {
        return match value {
            Value::String(text) => format!("\"{}\"", mask_secret(text)),
            other => format!("<masked {}>", kind_of(other)),
        };
    }
    let text = value.to_string();
    if text.chars().count() > 120 {
        let truncated: String = text.chars().take(117).collect();
        format!("{truncated}...")
    } else {
        text
    }
}

fn kind_of(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "bool",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}

fn diff_values(
    file: &str,
    path: &str,
    sensitive: bool,
    left: Option<&Value>,
    right: Option<&Value>,
    out: &mut Vec<String>,
) {
    match (left, right) {
        (Some(a), Some(b)) if a == b => {}
        (Some(Value::Object(a)), Some(Value::Object(b))) => {
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            for key in keys {
                let child_path = if path.is_empty() {
                    key.clone()
                } else {
                    format!("{path}.{key}")
                };
                let child_sensitive = sensitive || is_sensitive_key(key);
                diff_values(
                    file,
                    &child_path,
                    child_sensitive,
                    a.get(key),
                    b.get(key),
                    out,
                );
            }
        }
        (Some(Value::Array(a)), Some(Value::Array(b))) => {
            let length = a.len().max(b.len());
            for index in 0..length {
                let child_path = format!("{path}[{index}]");
                diff_values(
                    file,
                    &child_path,
                    sensitive,
                    a.get(index),
                    b.get(index),
                    out,
                );
            }
        }
        (None, Some(b)) => out.push(format!(
            "+ {file}:{path} = {}",
            masked_display(sensitive, b)
        )),
        (Some(a), None) => out.push(format!(
            "- {file}:{path} = {}",
            masked_display(sensitive, a)
        )),
        (Some(a), Some(b)) => out.push(format!(
            "~ {file}:{path}: {} -> {}",
            masked_display(sensitive, a),
            masked_display(sensitive, b)
        )),
        (None, None) => {}
    }
}

fn load_value(path: &Path) -> Result<Option<Value>, String> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// Compute masked structural diff lines between two config directories.
pub fn compute_config_diff(dir_a: &Path, dir_b: &Path) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    for file in CONFIG_FILES {
        let left = load_value(&dir_a.join(file))?;
        let right = load_value(&dir_b.join(file))?;
        // Credential files are masked leaf-by-leaf regardless of key names.
        let file_sensitive = matches!(*file, CALLER_KEYS_FILE | LOGINS_FILE);
        diff_values(
            file,
            "",
            file_sensitive,
            left.as_ref(),
            right.as_ref(),
            &mut lines,
        );
    }
    Ok(lines)
}

/// `magpie-rs config diff --a <dir> --b <dir>`: masked structural diff.
pub fn cmd_config_diff(dir_a: &Path, dir_b: &Path) -> AppResult<ExitCode> {
    let lines = compute_config_diff(dir_a, dir_b)?;
    if lines.is_empty() {
        println!("no differences");
    } else {
        for line in &lines {
            println!("{line}");
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// `magpie-rs caller-key list`: list caller keys with masked secrets.
pub fn cmd_caller_key_list(config_dir: Option<&Path>, json_output: bool) -> AppResult<ExitCode> {
    let dir = resolve_cli_config_dir(config_dir)?;
    let keys = load_caller_keys(&dir.join(CALLER_KEYS_FILE))?;
    if json_output {
        let entries: Vec<Value> = keys
            .iter()
            .map(|key| {
                serde_json::json!({
                    "id": key.id,
                    "name": key.name,
                    "lan": key.lan,
                    "enabled": !key.is_disabled(),
                    "secret": key.masked_secret(),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&entries)?);
    } else {
        for key in &keys {
            println!(
                "{}\t{}\tlan={}\tenabled={}\t{}",
                key.id,
                key.name,
                key.lan,
                !key.is_disabled(),
                key.masked_secret()
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_keys_are_detected() {
        for key in [
            "secret",
            "lanKey",
            "githubToken",
            "updateHookToken",
            "password",
            "apiKey",
            "auth",
            "profile",
            "cookie",
            "key",
            "keys",
        ] {
            assert!(is_sensitive_key(key), "expected sensitive: {key}");
        }
        for key in ["theme", "model", "providers", "name", "id", "lan"] {
            assert!(!is_sensitive_key(key), "expected non-sensitive: {key}");
        }
    }

    #[test]
    fn config_diff_masks_secrets_and_reports_changes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        fs::create_dir_all(&a).expect("a");
        fs::create_dir_all(&b).expect("b");
        fs::write(
            a.join(SETTINGS_FILE),
            r#"{"theme":"light","lanKey":"synthetic-local-secret-0001","githubToken":"synthetic-gh-token-0001","nested":{"value":1}}"#,
        )
        .expect("write a");
        fs::write(
            b.join(SETTINGS_FILE),
            r#"{"theme":"dark","lanKey":"synthetic-local-secret-0002","githubToken":"synthetic-gh-token-0001","nested":{"value":2},"added":true}"#,
        )
        .expect("write b");
        fs::write(
            a.join(CALLER_KEYS_FILE),
            r#"[{"id":"k","name":"K","lan":true,"secret":"synthetic-caller-secret-0001"}]"#,
        )
        .expect("write keys a");
        fs::write(
            b.join(CALLER_KEYS_FILE),
            r#"[{"id":"k","name":"K","lan":true,"secret":"synthetic-caller-secret-0002"}]"#,
        )
        .expect("write keys b");

        let lines = compute_config_diff(&a, &b).expect("diff");
        let joined = lines.join("\n");
        assert!(
            joined.contains("~ settings.json:theme: \"light\" -> \"dark\""),
            "{joined}"
        );
        assert!(joined.contains("+ settings.json:added = true"), "{joined}");
        assert!(
            joined.contains("~ settings.json:nested.value: 1 -> 2"),
            "{joined}"
        );
        assert!(joined.contains("~ settings.json:lanKey"), "{joined}");
        assert!(!joined.contains("synthetic-local-secret-0001"), "{joined}");
        assert!(!joined.contains("synthetic-local-secret-0002"), "{joined}");
        assert!(!joined.contains("synthetic-caller-secret-0001"), "{joined}");
        assert!(!joined.contains("synthetic-caller-secret-0002"), "{joined}");
        // Unchanged secret is not reported at all.
        assert!(!joined.contains("githubToken"), "{joined}");
    }

    #[test]
    fn cli_config_dir_requires_flag_or_env() {
        let explicit =
            resolve_cli_config_dir(Some(Path::new("/tmp/isolated-magpie"))).expect("explicit dir");
        assert_eq!(explicit, PathBuf::from("/tmp/isolated-magpie"));
        // Tests do not mutate process environment: if MAGPIE_CONFIG_DIR is set
        // in the outer environment, the fallback resolves to it; otherwise the
        // command refuses to touch ~/.config/magpie.
        match resolve_cli_config_dir(None) {
            Ok(dir) => assert!(!dir.as_os_str().is_empty()),
            Err(message) => assert!(message.contains("refusing to use the default")),
        }
    }
}
