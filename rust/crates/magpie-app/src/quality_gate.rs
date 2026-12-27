//! Local quality gate: formatting, clippy and workspace tests.
//!
//! Aggregates the three mandatory pre-commit checks so acceptance runs can
//! call one function instead of re-implementing command handling.

use std::path::{Path, PathBuf};
use std::process::Command;

/// One executed gate command and its outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateStep {
    /// Stable step name (`fmt`, `clippy`, `tests`).
    pub name: &'static str,
    /// Human-readable command line.
    pub command: String,
    /// Whether the command exited successfully.
    pub passed: bool,
    /// Exit code when the process started.
    pub exit_code: Option<i32>,
    /// Last few lines of stdout/stderr, bounded for reports.
    pub summary: String,
}

/// Aggregated local gate result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateReport {
    /// Cargo workspace directory actually executed in.
    pub workspace: PathBuf,
    /// Every gate step in execution order.
    pub steps: Vec<GateStep>,
}

impl GateReport {
    /// Whether every gate step passed.
    pub fn passed(&self) -> bool {
        self.steps.iter().all(|step| step.passed)
    }

    /// Failed steps, if any.
    pub fn failures(&self) -> impl Iterator<Item = &GateStep> {
        self.steps.iter().filter(|step| !step.passed)
    }
}

fn locate_cargo_workspace(workspace: &Path) -> PathBuf {
    if workspace.join("Cargo.toml").is_file() {
        return workspace.to_path_buf();
    }
    let nested = workspace.join("rust");
    if nested.join("Cargo.toml").is_file() {
        return nested;
    }
    workspace.to_path_buf()
}

fn tail_summary(stdout: &[u8], stderr: &[u8]) -> String {
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(stdout),
        String::from_utf8_lossy(stderr)
    );
    let lines: Vec<&str> = combined
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let start = lines.len().saturating_sub(8);
    let joined = lines[start..].join(" | ");
    if joined.chars().count() > 500 {
        format!("{}…", joined.chars().take(500).collect::<String>())
    } else {
        joined
    }
}

fn run_step(name: &'static str, args: &[&str], workspace: &Path) -> GateStep {
    let command = format!("cargo {}", args.join(" "));
    match Command::new("cargo")
        .args(args)
        .current_dir(workspace)
        .output()
    {
        Ok(output) => GateStep {
            name,
            command,
            passed: output.status.success(),
            exit_code: output.status.code(),
            summary: tail_summary(&output.stdout, &output.stderr),
        },
        Err(error) => GateStep {
            name,
            command,
            passed: false,
            exit_code: None,
            summary: format!("failed to spawn cargo: {error}"),
        },
    }
}

/// Run `cargo fmt --all --check`, workspace clippy with `-D warnings`, and
/// `cargo test --workspace --locked` in `workspace`.
///
/// `workspace` may be either the repository root (containing `rust/`) or the
/// cargo workspace directory itself.
pub fn run_local_gate(workspace: &Path) -> GateReport {
    let cargo_dir = locate_cargo_workspace(workspace);
    let steps = vec![
        run_step("fmt", &["fmt", "--all", "--check"], &cargo_dir),
        run_step(
            "clippy",
            &[
                "clippy",
                "--workspace",
                "--all-targets",
                "--locked",
                "--",
                "-D",
                "warnings",
            ],
            &cargo_dir,
        ),
        run_step("tests", &["test", "--workspace", "--locked"], &cargo_dir),
    ];
    GateReport {
        workspace: cargo_dir,
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locates_nested_rust_workspace_and_direct_manifest() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(locate_cargo_workspace(dir.path()), dir.path());
        let rust_dir = dir.path().join("rust");
        std::fs::create_dir_all(&rust_dir).expect("mkdir");
        std::fs::write(rust_dir.join("Cargo.toml"), "[workspace]\n").expect("write");
        assert_eq!(locate_cargo_workspace(dir.path()), rust_dir);
        assert_eq!(locate_cargo_workspace(&rust_dir), rust_dir);
    }

    #[test]
    fn report_passed_requires_every_step() {
        let report = GateReport {
            workspace: PathBuf::from("/tmp/rust"),
            steps: vec![
                GateStep {
                    name: "fmt",
                    command: "cargo fmt --all --check".to_string(),
                    passed: true,
                    exit_code: Some(0),
                    summary: String::new(),
                },
                GateStep {
                    name: "tests",
                    command: "cargo test --workspace --locked".to_string(),
                    passed: false,
                    exit_code: Some(101),
                    summary: "failed".to_string(),
                },
            ],
        };
        assert!(!report.passed());
        assert_eq!(report.failures().count(), 1);
    }
}
