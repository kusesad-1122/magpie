//! `magpie-rs` — Phase 0 CLI and baseline verification entry point.
//!
//! Subcommands cover repository state verification, the safe `.gitignore`
//! baseline, secret scanning, Go package inventory, design-token extraction
//! and parity-matrix generation. Gateway, plugin host and UI lifecycle
//! commands land in later phases.

mod lifecycle;
mod parity;
mod phase1;
mod phase2;
mod phase3;
mod phase4;
mod quality_gate;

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
    /// Interactive terminal UI (Phase 4).
    Tui {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Gateway host shown in the overview.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        /// Gateway port shown in the overview.
        #[arg(long, default_value_t = 13425)]
        port: u16,
        /// Treat the gateway as running (disables the offline badge).
        #[arg(long, default_value_t = false)]
        running: bool,
    },
    /// Embedded Web UI and REST API (Phase 4).
    Web {
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Listen address, e.g. 127.0.0.1:13426.
        #[arg(long, default_value = "127.0.0.1:13426")]
        listen: String,
    },
    /// macOS lifecycle utilities (Phase 4): autostart plist, awake, backup, dry-run update/uninstall.
    Lifecycle {
        #[command(subcommand)]
        command: LifecycleCommand,
    },
    /// Configuration sync over WebDAV / S3 / GitHub (Phase 4).
    Sync {
        /// Sync subcommand.
        #[command(subcommand)]
        command: SyncCommand,
        /// Backend to use: webdav, s3 or github.
        #[arg(long, default_value = "webdav")]
        backend: String,
        /// Plan only; never write remote or local files.
        #[arg(long, default_value_t = false)]
        dry_run: bool,
        /// Isolated config directory (or set MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
    },
    /// Run format, clippy and workspace tests as one local quality gate.
    LocalGate {
        /// Repository root or cargo workspace directory.
        #[arg(long, default_value = ".")]
        workspace: PathBuf,
    },
    /// Validate a packaged bundle, its checksums and isolated memory metrics.
    VerifyPackage {
        /// Distribution directory containing MagpieRS.app and SHA256SUMS.
        #[arg(long)]
        dist: PathBuf,
        /// Expected bundle short version.
        #[arg(long, default_value = "0.1.0")]
        version: String,
        /// Expected executable architecture label.
        #[arg(long, default_value = "x86_64")]
        arch: String,
        /// Optional JSON output from the isolated memory probe.
        #[arg(long)]
        metrics: Option<PathBuf>,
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
enum LifecycleCommand {
    /// Build and `plutil -lint` a launchd plist in a temporary directory (never LaunchAgents).
    Autostart {
        /// Output directory (default: a new temporary directory).
        #[arg(long)]
        out_dir: Option<PathBuf>,
        /// Isolated config directory preserved in the plist.
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Program binary path written into ProgramArguments.
        #[arg(long, default_value = "magpie-rs")]
        program: String,
    },
    /// Hold the system awake with `caffeinate -i -w <pid>` for the given duration in seconds.
    Awake {
        /// Duration in seconds (capped at 60 for CLI invocations).
        #[arg(long, default_value_t = 5)]
        seconds: u64,
    },
    /// Snapshot config files into a backup directory with SHA-256 manifest.
    Backup {
        /// Isolated config directory (or MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Destination backup directory.
        #[arg(long)]
        out: PathBuf,
    },
    /// Verify a backup directory's SHA-256 manifest.
    VerifyBackup {
        /// Backup directory containing MANIFEST.json.
        #[arg(long)]
        dir: PathBuf,
    },
    /// Compare an isolated config directory against a backup manifest.
    ConfigDiff {
        /// Isolated config directory (or MAGPIE_CONFIG_DIR).
        #[arg(long)]
        config_dir: Option<PathBuf>,
        /// Backup directory.
        #[arg(long)]
        dir: PathBuf,
    },
    /// Atomically swap a directory with a staged directory (rolls back on failure).
    SteadySwap {
        /// Current isolated config directory.
        #[arg(long)]
        current: PathBuf,
        /// Staged replacement directory.
        #[arg(long)]
        staged: PathBuf,
        /// Sandbox root confining both paths (default: parent of current).
        #[arg(long)]
        sandbox: Option<PathBuf>,
        /// Validate only; do not perform the swap.
        #[arg(long, default_value_t = false)]
        dry_run: bool,
    },
    /// Atomically write a file and read it back with concurrent-safe helpers.
    AtomicWrite {
        /// Target file path inside the isolated directory.
        #[arg(long)]
        path: PathBuf,
        /// Content to write.
        #[arg(long)]
        content: String,
    },
    /// Validate update artifact contracts and print the dry-run plan (never downloads).
    Update {
        /// Target version string.
        #[arg(long)]
        version: String,
        /// Artifact spec NAME=SHA256 (repeatable).
        #[arg(long = "artifact")]
        artifacts: Vec<String>,
    },
    /// Print the uninstall dry-run plan (never deletes anything).
    Uninstall,
    /// Parse and validate a magpie:// URL scheme link.
    Url {
        /// magpie:// URL to parse.
        url: String,
    },
}

#[derive(Debug, Subcommand)]
enum SyncCommand {
    /// Compare local and remote manifest state.
    Status,
    /// Show the same comparison with explicit file names.
    Diff,
    /// Push local changes to the remote (local wins).
    Push,
    /// Pull remote changes to the local directory (remote wins).
    Pull,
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
            println!(
                "phase: 5 (release candidate; iced tiny-skia, dual plugin host, TUI, web API, sync)"
            );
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
        Commands::Tui {
            config_dir,
            host,
            port,
            running,
        } => phase4::cmd_tui(config_dir.as_deref(), port, &host, running),
        Commands::Web { config_dir, listen } => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(phase4::cmd_web(config_dir.as_deref(), &listen))
        }
        Commands::Sync {
            command,
            backend,
            dry_run,
            config_dir,
        } => {
            let target = phase4::SyncTarget::parse(&backend).ok_or_else(|| {
                format!("unknown sync backend: {backend} (use webdav, s3 or github)")
            })?;
            let sync_command = match command {
                SyncCommand::Status => phase4::SyncCommand::Status,
                SyncCommand::Diff => phase4::SyncCommand::Diff,
                SyncCommand::Push => phase4::SyncCommand::Push,
                SyncCommand::Pull => phase4::SyncCommand::Pull,
            };
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()?;
            runtime.block_on(phase4::cmd_sync(
                config_dir.as_deref(),
                sync_command,
                dry_run,
                target,
            ))
        }
        Commands::Lifecycle { command } => run_lifecycle(command),
        Commands::LocalGate { workspace } => {
            let report = quality_gate::run_local_gate(&workspace);
            println!("workspace: {}", report.workspace.display());
            for step in &report.steps {
                println!(
                    "{} {}: {}",
                    if step.passed { "PASS" } else { "FAIL" },
                    step.name,
                    step.command
                );
                if !step.passed {
                    println!("  {}", step.summary);
                }
            }
            println!("failures: {}", report.failures().count());
            if report.passed() {
                Ok(ExitCode::SUCCESS)
            } else {
                Ok(ExitCode::from(1))
            }
        }
        Commands::VerifyPackage {
            dist,
            version,
            arch,
            metrics,
        } => cmd_verify_package(&dist, &version, &arch, metrics.as_deref()),
    }
}

fn run_lifecycle(command: LifecycleCommand) -> AppResult<ExitCode> {
    use lifecycle::{
        backup_config, build_update_plan, lint_plist, parse_switch_link, prepare_autostart_plist,
        uninstall_plan, verify_backup,
    };
    match command {
        LifecycleCommand::Autostart {
            out_dir,
            config_dir,
            program,
        } => {
            let dir = match out_dir {
                Some(dir) => dir,
                None => {
                    let dir = std::env::temp_dir()
                        .join(format!("magpie-autostart-{}", std::process::id()));
                    std::fs::create_dir_all(&dir)?;
                    dir
                }
            };
            let isolated = phase4::normalize_config_dir(config_dir.as_deref())?;
            let plist = prepare_autostart_plist(
                &dir,
                &program,
                &[
                    "tray".to_string(),
                    "--port".to_string(),
                    "13425".to_string(),
                ],
                &isolated,
            )?;
            lint_plist(&plist)?;
            println!(
                "plist: {} (validated with plutil -lint; LaunchAgents untouched)",
                plist.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::Awake { seconds } => {
            let seconds = seconds.min(60);
            let mut guard = lifecycle::AwakeGuard::hold("magpie-rs-cli-awake")?;
            let was_alive = guard.hold_for(std::time::Duration::from_secs(seconds))?;
            guard.release()?;
            println!("caffeinate held={was_alive} and released cleanly");
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::Backup { config_dir, out } => {
            let dir = phase4::normalize_config_dir(config_dir.as_deref())?;
            let manifest = backup_config(&dir, &out)?;
            println!(
                "backed up {} files to {}",
                manifest.files.len(),
                manifest.directory
            );
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::VerifyBackup { dir } => {
            let manifest = verify_backup(&dir)?;
            println!(
                "backup verified: {} files, checksums OK",
                manifest.files.len()
            );
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::ConfigDiff { config_dir, dir } => {
            let isolated = phase4::normalize_config_dir(config_dir.as_deref())?;
            let diffs = lifecycle::config_diff_against_backup(&isolated, &dir)?;
            println!("files differing from backup: {}", diffs.len());
            for name in diffs {
                println!("  diff: {name}");
            }
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::SteadySwap {
            current,
            staged,
            sandbox,
            dry_run,
        } => {
            let sandbox_root = sandbox.unwrap_or_else(|| {
                current
                    .parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| current.clone())
            });
            let report =
                lifecycle::rehearse_steady_swap(&sandbox_root, &current, &staged, dry_run)?;
            println!(
                "steady-swap dry_run={} from={} to={} rolled_back={}",
                report.dry_run, report.from, report.to, report.rolled_back
            );
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::AtomicWrite { path, content } => {
            let default_real = magpie_core::config_dir();
            if path.starts_with(&default_real) {
                return Err("atomic write refuses the real config directory".into());
            }
            lifecycle::atomic_file_swap(&path, content.as_bytes())?;
            let read = lifecycle::read_atomic(&path)?;
            println!("atomic write/read verified ({} bytes)", read.len());
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::Update { version, artifacts } => {
            let pairs: Vec<(String, String)> = artifacts
                .iter()
                .map(|spec| {
                    spec.split_once('=')
                        .map(|(k, v)| (k.to_string(), v.to_string()))
                        .unwrap_or_else(|| (spec.clone(), String::new()))
                })
                .collect();
            let plan = build_update_plan(true, &version, &pairs)?;
            println!(
                "update dry-run for version {}: {} artifacts (no network, no install)",
                plan.target_version,
                plan.artifacts.len()
            );
            for action in &plan.actions {
                println!("  plan: {action}");
            }
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::Uninstall => {
            for step in uninstall_plan() {
                println!(
                    "- [{}] {}",
                    if step.destructive {
                        "dry-run destructive"
                    } else {
                        "dry-run"
                    },
                    step.action
                );
            }
            println!("uninstall is dry-run only; /Applications/magpie.app is never touched");
            Ok(ExitCode::SUCCESS)
        }
        LifecycleCommand::Url { url } => {
            let link = parse_switch_link(&url)?;
            println!(
                "scheme={} host={} path={} query={}",
                link.scheme, link.host, link.path, link.query
            );
            Ok(ExitCode::SUCCESS)
        }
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

fn parse_mem_mib(sample: &serde_json::Value) -> Option<f64> {
    if let Some(text) = sample.get("top_mem").and_then(serde_json::Value::as_str) {
        let trimmed = text.trim();
        if let Some(value) = trimmed.strip_suffix('M')
            && let Ok(parsed) = value.parse::<f64>()
        {
            return Some(parsed);
        }
        if let Some(value) = trimmed.strip_suffix('K')
            && let Ok(parsed) = value.parse::<f64>()
        {
            return Some(parsed / 1024.0);
        }
    }
    sample.get("ps_rss_mib").and_then(serde_json::Value::as_f64)
}

fn max_sample_mem_mib(samples: &serde_json::Value) -> f64 {
    samples
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(parse_mem_mib)
                .fold(0.0_f64, f64::max)
        })
        .unwrap_or(0.0)
}

fn cmd_verify_package(
    dist: &Path,
    version: &str,
    arch: &str,
    metrics: Option<&Path>,
) -> AppResult<ExitCode> {
    let mut fixture = magpie_core::PackageFixture::new(dist, version, arch);
    if let Some(path) = metrics {
        let raw = fs::read_to_string(path)?;
        let value: serde_json::Value = serde_json::from_str(&raw)?;
        fixture.tray_mem_mib = value.get("tray").map(max_sample_mem_mib).unwrap_or(0.0);
        fixture.gui_mem_mib = value.get("gui").map(max_sample_mem_mib).unwrap_or(0.0).max(
            value
                .get("modal_tour")
                .map(max_sample_mem_mib)
                .unwrap_or(0.0),
        );
        fixture.web_mem_mib = value.get("web").and_then(parse_mem_mib).unwrap_or(0.0);
        let vram_delta = ["gui_vram_delta", "modal_vram_delta"]
            .iter()
            .filter_map(|key| value.get(*key).and_then(serde_json::Value::as_i64))
            .filter(|delta| *delta > 0)
            .max()
            .unwrap_or(0);
        fixture.vram_delta_bytes = vram_delta;
        let mut webkit_children = 0usize;
        for key in ["tray", "gui", "modal_tour"] {
            if let Some(rows) = value.get(key).and_then(serde_json::Value::as_array) {
                for row in rows {
                    let children = row
                        .get("webkit_children")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0) as usize;
                    webkit_children = webkit_children.max(children);
                }
            }
        }
        if let Some(web) = value.get("web") {
            let children = web
                .get("webkit_children")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0) as usize;
            webkit_children = webkit_children.max(children);
        }
        fixture.observed_webkit_children = webkit_children;
        fixture.ports_free = value
            .get("ports_free_after")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
    }
    let report = magpie_core::verify_package_and_memory(&fixture);
    for check in &report.checks {
        println!(
            "{} {}: {}",
            if check.passed { "PASS" } else { "FAIL" },
            check.name,
            check.detail
        );
    }
    println!("binary_bytes: {}", report.binary_bytes);
    if report.ok() {
        Ok(ExitCode::SUCCESS)
    } else {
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
