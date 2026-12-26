//! `magpie-rs` — Phase 0 CLI and baseline verification entry point.
//!
//! Subcommands cover repository state verification, the safe `.gitignore`
//! baseline, secret scanning, Go package inventory, design-token extraction
//! and parity-matrix generation. Gateway, plugin host and UI lifecycle
//! commands land in later phases.

mod parity;
mod phase1;
mod phase2;
mod phase3;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use clap::{Parser, Subcommand};

use magpie_core::{
    CONFIG_DIR_ENV, config_dir, default_rules, list_go_packages, scan_secrets, verify_repo_state,
};
use magpie_gui::design_tokens::render_markdown;
use magpie_gui::{DesktopMode, RENDERER_BACKEND, extract_design_tokens};
use magpie_storage::{write_atomic, write_safe_gitignore};

type AppResult<T> = Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, Parser)]
#[command(
    name = "magpie-rs",
    version,
    about = "MagpieRS CLI: baseline verification and lifecycle coordinator"
)]
struct Cli {
    /// Isolated config directory for the default menu-bar launch.
    #[arg(long)]
    config_dir: Option<PathBuf>,
    /// Gateway listen host for the default menu-bar launch.
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// Isolated gateway port for the default menu-bar launch.
    #[arg(long, default_value_t = 13425)]
    port: u16,
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Print version, renderer backend and config directory resolution.
    Version,
    /// Inspect the git repository branch, HEAD commit and remotes.
    VerifyRepo {
        /// Repository directory.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Fail unless the current branch equals this name.
        #[arg(long)]
        expect_branch: Option<String>,
        /// Fail unless HEAD equals this full commit SHA.
        #[arg(long)]
        expect_head: Option<String>,
    },
    /// Write the managed security block into the repository .gitignore.
    Gitignore {
        /// Repository directory containing .gitignore.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Extra patterns appended to the managed block.
        #[arg(long = "extra")]
        extra: Vec<String>,
    },
    /// Scan tracked (or selected) files for credentials and sensitive names.
    SecretScan {
        /// Repository root used for git ls-files and relative paths.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// Restrict scanning to these files or directories (relative to root).
        #[arg(long = "path")]
        paths: Vec<PathBuf>,
    },
    /// List Go packages under a source tree.
    Inventory {
        /// Directory to walk (must be inside a Go module).
        #[arg(long, default_value = "internal")]
        root: PathBuf,
        /// Emit JSON instead of tab-separated lines.
        #[arg(long)]
        json: bool,
    },
    /// Extract design tokens from internal/gui/assets.
    DesignTokens {
        /// Upstream frontend assets directory.
        #[arg(long, default_value = "internal/gui/assets")]
        assets: PathBuf,
        /// Emit the full token snapshot as JSON.
        #[arg(long)]
        json: bool,
        /// Write the Markdown report to this path.
        #[arg(long)]
        markdown: Option<PathBuf>,
    },
    /// Generate PARITY_MATRIX.md from the Go package inventory.
    ParityMatrix {
        /// Repository root containing internal/.
        #[arg(long, default_value = ".")]
        repo: PathBuf,
        /// Write Markdown to this path instead of stdout.
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Run the local gateway data plane (Phase 1).
    Serve {
        /// Listen host.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Listen port (13425 is reserved for MagpieRS acceptance runs).
        #[arg(long, default_value_t = 13425)]
        port: u16,
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Log level label.
        #[arg(long, default_value = "info")]
        log_level: String,
    },
    /// Show configuration summary and whether the gateway answers.
    Status {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Gateway host to probe.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Gateway port to probe.
        #[arg(long, default_value_t = 13425)]
        port: u16,
        /// Emit JSON.
        #[arg(long)]
        json: bool,
    },
    /// List model ids from active providers.
    Models {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Emit JSON.
        #[arg(long)]
        json: bool,
    },
    /// Validate or diff configuration directories.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Inspect caller keys (secrets are always masked).
    CallerKey {
        #[command(subcommand)]
        command: CallerKeyCommand,
    },
    /// Manage plugin packages and inspect the plugin host (Phase 2).
    Plugins {
        #[command(subcommand)]
        command: PluginsCommand,
    },
    /// Open the native iced window with the menu-bar daemon running (Phase 3).
    Gui {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Gateway listen host.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Isolated gateway port (13425 reserved for acceptance).
        #[arg(long, default_value_t = 13425)]
        port: u16,
    },
    /// Start as a menu-bar-only daemon with no windows (Phase 3).
    Tray {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Gateway listen host.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Isolated gateway port (13425 reserved for acceptance).
        #[arg(long, default_value_t = 13425)]
        port: u16,
    },
}

#[derive(Debug, Subcommand)]
enum PluginsCommand {
    /// List installed plugin packages and dynamic plugin providers.
    List {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Emit JSON.
        #[arg(long)]
        json: bool,
    },
    /// Install a plugin package into <config_dir>/plugins.
    Install {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// npm spec, git spec or local tarball path.
        spec: String,
    },
    /// Remove an installed plugin package.
    Remove {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Installed package name.
        name: String,
    },
    /// Show Bun discovery, installed plugins and host policy status.
    Status {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Emit JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Debug, Subcommand)]
enum ConfigCommand {
    /// Load every known config file and report parse errors.
    Validate {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
    },
    /// Show a masked structural diff between two config directories.
    Diff {
        /// Left config directory.
        #[arg(long)]
        a: PathBuf,
        /// Right config directory.
        #[arg(long)]
        b: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum CallerKeyCommand {
    /// List caller keys with masked secrets.
    List {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Emit JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        Some(command) => run(command),
        None => phase3::cmd_desktop(
            cli.config_dir.as_deref(),
            &cli.host,
            cli.port,
            DesktopMode::Tray,
        ),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(1)
        }
    }
}

fn run(command: Commands) -> AppResult<ExitCode> {
    match command {
        Commands::Version => {
            println!("magpie-rs {}", env!("CARGO_PKG_VERSION"));
            println!("renderer: {RENDERER_BACKEND}");
            println!("config_dir: {}", config_dir().display());
            println!("config_override_env: {CONFIG_DIR_ENV}");
            println!("phase: 3 (iced tiny-skia native desktop, tray daemon, gateway lifecycle)");
            Ok(ExitCode::SUCCESS)
        }
        Commands::VerifyRepo {
            repo,
            expect_branch,
            expect_head,
        } => cmd_verify_repo(&repo, expect_branch.as_deref(), expect_head.as_deref()),
        Commands::Gitignore { repo, extra } => {
            let extra_refs: Vec<&str> = extra.iter().map(String::as_str).collect();
            write_safe_gitignore(&repo, &extra_refs)?;
            println!("wrote {}", repo.join(".gitignore").display());
            Ok(ExitCode::SUCCESS)
        }
        Commands::SecretScan { root, paths } => cmd_secret_scan(&root, &paths),
        Commands::Inventory { root, json } => {
            let packages = list_go_packages(&root)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&packages)?);
            } else {
                for package in &packages {
                    let non_test = package.files.len() - package.test_files;
                    println!(
                        "{}\t{}\t{}/{}",
                        package.rel_dir, package.import_path, non_test, package.test_files
                    );
                }
                println!("total: {} packages", packages.len());
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::DesignTokens {
            assets,
            json,
            markdown,
        } => {
            let tokens = extract_design_tokens(&assets)?;
            if let Some(out) = &markdown {
                let label = assets.to_string_lossy().replace('\\', "/");
                let report = render_markdown(&tokens, &label);
                write_atomic(out, report.as_bytes())?;
                println!("wrote {}", out.display());
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&tokens)?);
            } else if markdown.is_none() {
                println!("assets_total: {}", tokens.assets.total_files);
                println!("css_files: {}", tokens.assets.css_files);
                println!("js_files: {}", tokens.assets.js_files);
                println!("svg_files: {}", tokens.assets.svg_files);
                println!("other_files: {}", tokens.assets.other_files);
                println!("light_variables: {}", tokens.light.variables.len());
                println!("dark_variables: {}", tokens.dark.variables.len());
                println!("radii: {}", tokens.radii.len());
                println!("shadows: {}", tokens.shadows.len());
                println!("font_sizes: {}", tokens.font_sizes.len());
                println!(
                    "spacing: gap={} padding={} margin={}",
                    tokens.spacing.gap.len(),
                    tokens.spacing.padding.len(),
                    tokens.spacing.margin.len()
                );
                println!("color_literals: {}", tokens.color_literals.len());
                println!("media_queries: {}", tokens.media_queries.len());
                println!("icons: {}", tokens.icons.len());
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::ParityMatrix { repo, out } => {
            let markdown = parity::render(&repo)?;
            if let Some(out) = &out {
                write_atomic(out, markdown.as_bytes())?;
                println!("wrote {}", out.display());
            } else {
                print!("{markdown}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Serve {
            host,
            port,
            config_dir,
            log_level,
        } => phase1::cmd_serve(&host, port, config_dir.as_deref(), &log_level),
        Commands::Status {
            config_dir,
            host,
            port,
            json,
        } => phase1::cmd_status(config_dir.as_deref(), &host, port, json),
        Commands::Models { config_dir, json } => phase1::cmd_models(config_dir.as_deref(), json),
        Commands::Config { command } => match command {
            ConfigCommand::Validate { config_dir } => {
                phase1::cmd_config_validate(config_dir.as_deref())
            }
            ConfigCommand::Diff { a, b } => phase1::cmd_config_diff(&a, &b),
        },
        Commands::CallerKey { command } => match command {
            CallerKeyCommand::List { config_dir, json } => {
                phase1::cmd_caller_key_list(config_dir.as_deref(), json)
            }
        },
        Commands::Plugins { command } => match command {
            PluginsCommand::List { config_dir, json } => {
                phase2::cmd_plugins_list(config_dir.as_deref(), json)
            }
            PluginsCommand::Install { config_dir, spec } => {
                phase2::cmd_plugins_install(config_dir.as_deref(), &spec)
            }
            PluginsCommand::Remove { config_dir, name } => {
                phase2::cmd_plugins_remove(config_dir.as_deref(), &name)
            }
            PluginsCommand::Status { config_dir, json } => {
                phase2::cmd_plugins_status(config_dir.as_deref(), json)
            }
        },
        Commands::Gui {
            config_dir,
            host,
            port,
        } => phase3::cmd_desktop(config_dir.as_deref(), &host, port, DesktopMode::Gui),
        Commands::Tray {
            config_dir,
            host,
            port,
        } => phase3::cmd_desktop(config_dir.as_deref(), &host, port, DesktopMode::Tray),
    }
}

fn cmd_verify_repo(
    repo: &Path,
    expect_branch: Option<&str>,
    expect_head: Option<&str>,
) -> AppResult<ExitCode> {
    let state = verify_repo_state(repo)?;
    let branch = state.branch.as_deref().unwrap_or("(detached)");
    println!("branch: {branch}");
    println!("head: {}", state.head);
    for remote in &state.remotes {
        println!("remote: {} {}", remote.name, remote.url);
    }
    let mut ok = true;
    if let Some(expected) = expect_branch
        && state.branch.as_deref() != Some(expected)
    {
        eprintln!("branch mismatch: expected {expected}, got {branch}");
        ok = false;
    }
    if let Some(expected) = expect_head
        && state.head != expected
    {
        eprintln!("head mismatch: expected {expected}, got {}", state.head);
        ok = false;
    }
    Ok(if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    })
}

fn collect_recursive(path: &Path, out: &mut Vec<PathBuf>) {
    if path.is_file() {
        out.push(path.to_path_buf());
        return;
    }
    if !path.is_dir() {
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if name == ".git" || name == "target" || name == "node_modules" {
                continue;
            }
            collect_recursive(&entry.path(), out);
        } else if file_type.is_file() {
            out.push(entry.path());
        }
    }
}

fn tracked_files(root: &Path) -> AppResult<Vec<PathBuf>> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["ls-files", "-z"])
        .output()?;
    if !output.status.success() {
        return Err(format!(
            "git ls-files failed in {}: {}",
            root.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    let mut files: Vec<PathBuf> = output
        .stdout
        .split(|&byte| byte == 0)
        .filter(|chunk| !chunk.is_empty())
        .map(|chunk| root.join(String::from_utf8_lossy(chunk).as_ref()))
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

fn is_sensitive_relative_path(rel: &str) -> bool {
    let normalized = rel.replace('\\', "/").to_ascii_lowercase();
    let name = normalized.rsplit('/').next().unwrap_or(&normalized);
    let components: Vec<&str> = normalized.split('/').collect();

    if components
        .iter()
        .any(|component| matches!(*component, "gemini-signatures" | "backups" | "auto-backups"))
    {
        return true;
    }
    if name == ".env" || name.starts_with(".env.") {
        return true;
    }
    for base in [
        "logins.json",
        "caller-keys.json",
        "plugin-auth.json",
        "mcp-signins.json",
        "self-secret",
    ] {
        if name == base || name.starts_with(&format!("{base}.")) {
            return true;
        }
    }
    if name.starts_with("cookies")
        && (name.ends_with(".json") || name.ends_with(".txt") || name.ends_with(".cookies"))
    {
        return true;
    }
    if name.ends_with(".cookies")
        || name.ends_with(".token")
        || name.ends_with(".pem")
        || name.ends_with(".p12")
        || name.ends_with(".pfx")
        || name.ends_with(".key")
        || name == "id_rsa"
        || name.starts_with("id_rsa.")
        || name == "id_ed25519"
        || name.starts_with("id_ed25519.")
    {
        return true;
    }
    if name.ends_with(".bak") || name.contains(".bak-") {
        return true;
    }
    false
}

fn cmd_secret_scan(root: &Path, paths: &[PathBuf]) -> AppResult<ExitCode> {
    let files: Vec<PathBuf> = if paths.is_empty() {
        tracked_files(root)?
    } else {
        let mut collected = Vec::new();
        for path in paths {
            let resolved = if path.is_absolute() {
                path.clone()
            } else {
                root.join(path)
            };
            collect_recursive(&resolved, &mut collected);
        }
        let mut unique: BTreeSet<PathBuf> = BTreeSet::new();
        unique.extend(collected);
        unique.into_iter().collect()
    };

    let mut path_findings = Vec::new();
    for file in &files {
        let rel = file
            .strip_prefix(root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/");
        if is_sensitive_relative_path(&rel) {
            path_findings.push(rel);
        }
    }

    let findings = scan_secrets(&files, default_rules());
    println!("scanned {} files", files.len());
    for finding in &findings {
        let rel = finding
            .path
            .strip_prefix(root)
            .unwrap_or(&finding.path)
            .display();
        println!(
            "{}:{}: {} — {}",
            rel, finding.line, finding.rule_id, finding.description
        );
    }
    for rel in &path_findings {
        println!("{rel}: sensitive-path — forbidden credential/config artifact");
    }

    if findings.is_empty() && path_findings.is_empty() {
        Ok(ExitCode::SUCCESS)
    } else {
        eprintln!(
            "secret scan failed: {} content finding(s), {} sensitive path(s)",
            findings.len(),
            path_findings.len()
        );
        Ok(ExitCode::from(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensitive_paths_are_recognised() {
        for path in [
            "logins.json",
            "rust/tests/fixtures/caller-keys.json",
            "plugin-auth.json.bak",
            "cookies.json",
            "x/y/gemini-signatures/abc.bin",
            "backups/settings.json",
            "tls/cert.pem",
            "state/usage.token",
            "settings.json.bak-20260101",
            ".env.local",
            "id_ed25519",
        ] {
            assert!(
                is_sensitive_relative_path(path),
                "expected sensitive: {path}"
            );
        }
        for path in [
            "rust/crates/magpie-core/src/lib.rs",
            "internal/plugin/host.js",
            "rust/tests/fixtures/settings.sanitized.json",
            "README.md",
        ] {
            assert!(!is_sensitive_relative_path(path), "expected clean: {path}");
        }
    }
}
