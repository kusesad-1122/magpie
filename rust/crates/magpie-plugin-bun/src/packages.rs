//! Plugin package management (list/add/remove/update) confined to
//! <config_dir>/plugins.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::discovery::BunRuntime;
use crate::error::BunError;

/// Subdirectory of the isolated config directory holding plugin packages.
pub const PLUGINS_DIR: &str = "plugins";

/// Installed plugin package metadata read from node_modules/<name>/package.json.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginPackage {
    /// npm package name.
    pub name: String,
    /// Installed version.
    pub version: String,
    /// Package directory.
    pub path: PathBuf,
    /// package.json main entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,
    /// package.json magpie metadata block.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub magpie: Option<Value>,
}

impl PluginPackage {
    /// Whether this package is an actual Magpie plugin (not a support dependency).
    pub fn is_plugin(&self) -> bool {
        self.name != "playwright-core"
    }

    /// Resolve the gateway hook module declared by package.json magpie.hooks.
    pub fn gateway_path(&self) -> Option<PathBuf> {
        let hooks = self.magpie.as_ref()?.get("hooks")?;
        match hooks {
            Value::String(path) => Some(self.path.join(path)),
            Value::Object(map) => map
                .get("gateway")
                .or_else(|| map.get("entry"))
                .or_else(|| map.get("path"))
                .and_then(Value::as_str)
                .map(|path| self.path.join(path)),
            _ => None,
        }
    }
}

/// Resolve <config_dir>/plugins.
pub fn plugins_dir(config_dir: &Path) -> PathBuf {
    config_dir.join(PLUGINS_DIR)
}

/// List installed packages under <config_dir>/plugins/node_modules.
pub fn list_installed(config_dir: &Path) -> Result<Vec<PluginPackage>, BunError> {
    let root = plugins_dir(config_dir).join("node_modules");
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&root) else {
        return Ok(out);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if name.starts_with('@') {
            if let Ok(children) = std::fs::read_dir(&path) {
                for child in children.flatten() {
                    if child.path().is_dir()
                        && let Some(package) = read_package(&child.path())
                    {
                        out.push(package);
                    }
                }
            }
        } else if let Some(package) = read_package(&path) {
            out.push(package);
        }
    }
    out.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(out)
}

fn read_package(dir: &Path) -> Option<PluginPackage> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let name = value.get("name")?.as_str()?.to_string();
    let version = value
        .get("version")
        .and_then(Value::as_str)
        .unwrap_or("0.0.0")
        .to_string();
    let main = value
        .get("main")
        .and_then(Value::as_str)
        .map(str::to_string);
    let magpie = value.get("magpie").cloned();
    Some(PluginPackage {
        name,
        version,
        path: dir.to_path_buf(),
        main,
        magpie,
    })
}

/// Runs bun add/remove/update strictly inside <config_dir>/plugins.
#[derive(Debug, Clone)]
pub struct PackageManager {
    config_dir: PathBuf,
    bun: PathBuf,
}

impl PackageManager {
    /// Build a manager using an explicit bun executable path.
    pub fn new(config_dir: impl Into<PathBuf>, bun: impl Into<PathBuf>) -> Self {
        Self {
            config_dir: config_dir.into(),
            bun: bun.into(),
        }
    }

    /// Build a manager from a discovered Bun runtime.
    pub fn from_runtime(config_dir: impl Into<PathBuf>, runtime: &BunRuntime) -> Self {
        Self::new(config_dir, runtime.path.clone())
    }

    /// Installed packages for this config directory.
    pub fn list(&self) -> Result<Vec<PluginPackage>, BunError> {
        list_installed(&self.config_dir)
    }

    async fn run(&self, args: &[&str]) -> Result<Value, BunError> {
        let dir = plugins_dir(&self.config_dir);
        std::fs::create_dir_all(&dir)?;
        let output = Command::new(&self.bun)
            .args(args)
            .current_dir(&dir)
            .env("MAGPIE_CONFIG_DIR", &self.config_dir)
            .output()
            .await
            .map_err(|error| BunError::Package(format!("spawn {}: {error}", self.bun.display())))?;
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        if !output.status.success() {
            return Err(BunError::Package(format!(
                "bun {} failed with {}: {}",
                args.join(" "),
                output.status,
                stderr.trim()
            )));
        }
        Ok(json!({
            "ok": true,
            "status": output.status.code(),
            "stdout": stdout,
            "stderr": stderr,
            "cwd": dir.display().to_string()
        }))
    }

    /// Install a plugin spec into <config_dir>/plugins with --ignore-scripts.
    pub async fn add(&self, spec: &str) -> Result<Value, BunError> {
        validate_spec(spec)?;
        self.run(&["add", "--ignore-scripts", spec]).await
    }

    /// Remove an installed plugin package.
    pub async fn remove(&self, name: &str) -> Result<Value, BunError> {
        validate_package_name(name)?;
        self.run(&["remove", "--ignore-scripts", name]).await
    }

    /// Update one or all installed plugin packages.
    pub async fn update(&self, name: Option<&str>) -> Result<Value, BunError> {
        match name {
            Some(name) => {
                validate_package_name(name)?;
                self.run(&["update", "--ignore-scripts", name]).await
            }
            None => self.run(&["update", "--ignore-scripts"]).await,
        }
    }
}

fn validate_spec(spec: &str) -> Result<(), BunError> {
    if spec.trim().is_empty() || spec.contains("..") || spec.starts_with('-') {
        return Err(BunError::Package(format!("invalid plugin spec: {spec}")));
    }
    Ok(())
}

fn validate_package_name(name: &str) -> Result<(), BunError> {
    if name.trim().is_empty()
        || name.starts_with('-')
        || name.starts_with('.')
        || name.contains("..")
        || name.contains('\\')
    {
        return Err(BunError::Package(format!("invalid package name: {name}")));
    }
    let stripped = name.strip_prefix('@').unwrap_or(name);
    if stripped.matches('/').count() > 1 || stripped.ends_with('/') {
        return Err(BunError::Package(format!("invalid package name: {name}")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_escape_specs_and_names() {
        assert!(validate_spec("../evil").is_err());
        assert!(validate_spec("-rf").is_err());
        assert!(validate_spec("").is_err());
        assert!(validate_package_name("../evil").is_err());
        assert!(validate_package_name(".hidden").is_err());
        assert!(validate_package_name("@scope/name").is_ok());
        assert!(validate_package_name("plain-plugin").is_ok());
    }
}
