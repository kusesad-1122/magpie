//! Packaged-bundle and isolated-memory acceptance validation.
//!
//! Combines identity, code-signature and checksum verification with the
//! measured tray/GUI/Web memory, VRAM and helper-process ceilings used by
//! Phase 5+ acceptance runs.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Maximum allowed tray `top MEM` footprint in MiB.
pub const MAX_TRAY_MEMORY_MIB: f64 = 15.0;
/// Maximum allowed GUI `top MEM` footprint in MiB.
pub const MAX_GUI_MEMORY_MIB: f64 = 80.0;
/// Maximum allowed Web process `top MEM` footprint in MiB.
pub const MAX_WEB_MEMORY_MIB: f64 = 32.0;
/// Maximum release binary size (30 MiB).
pub const MAX_BINARY_BYTES: u64 = 30 * 1024 * 1024;

/// Inputs and measured observations for one packaged acceptance run.
#[derive(Debug, Clone)]
pub struct PackageFixture {
    /// Distribution directory containing `MagpieRS.app` and `SHA256SUMS`
    /// (or the `.app` bundle itself).
    pub bundle_dir: PathBuf,
    /// Expected `CFBundleShortVersionString`.
    pub expected_version: String,
    /// Expected executable architecture label (for example `x86_64`).
    pub expected_arch: String,
    /// Observed tray process memory in MiB.
    pub tray_mem_mib: f64,
    /// Observed GUI process memory in MiB.
    pub gui_mem_mib: f64,
    /// Observed Web process memory in MiB.
    pub web_mem_mib: f64,
    /// Tray memory ceiling in MiB.
    pub max_tray_mem_mib: f64,
    /// GUI memory ceiling in MiB.
    pub max_gui_mem_mib: f64,
    /// Web memory ceiling in MiB.
    pub max_web_mem_mib: f64,
    /// Observed VRAM delta in bytes (must be zero).
    pub vram_delta_bytes: i64,
    /// Observed WebKit/helper children of the GUI process.
    pub observed_webkit_children: usize,
    /// Whether the isolated acceptance ports were released afterwards.
    pub ports_free: bool,
    /// Binary size ceiling in bytes.
    pub max_binary_bytes: u64,
}

impl PackageFixture {
    /// Create a fixture with Phase 8 acceptance ceilings and zeroed memory
    /// observations (replace observations from the memory probe before use).
    pub fn new(
        bundle_dir: impl Into<PathBuf>,
        expected_version: impl Into<String>,
        expected_arch: impl Into<String>,
    ) -> Self {
        Self {
            bundle_dir: bundle_dir.into(),
            expected_version: expected_version.into(),
            expected_arch: expected_arch.into(),
            tray_mem_mib: 0.0,
            gui_mem_mib: 0.0,
            web_mem_mib: 0.0,
            max_tray_mem_mib: MAX_TRAY_MEMORY_MIB,
            max_gui_mem_mib: MAX_GUI_MEMORY_MIB,
            max_web_mem_mib: MAX_WEB_MEMORY_MIB,
            vram_delta_bytes: 0,
            observed_webkit_children: 0,
            ports_free: true,
            max_binary_bytes: MAX_BINARY_BYTES,
        }
    }
}

/// One validation check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationCheck {
    /// Stable check name.
    pub name: String,
    /// Whether the check passed.
    pub passed: bool,
    /// Human-readable evidence.
    pub detail: String,
}

/// Aggregated packaged-bundle and memory validation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationReport {
    /// Individual checks in execution order.
    pub checks: Vec<ValidationCheck>,
    /// Packaged binary size in bytes, when the bundle was found.
    pub binary_bytes: u64,
}

impl ValidationReport {
    /// Whether every validation check passed.
    pub fn ok(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }

    /// Failed checks, if any.
    pub fn failures(&self) -> impl Iterator<Item = &ValidationCheck> {
        self.checks.iter().filter(|check| !check.passed)
    }
}

fn run_command(program: &str, args: &[&str], cwd: Option<&Path>) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args);
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    let output = command
        .output()
        .map_err(|error| format!("{program}: {error}"))?;
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let trimmed = combined.trim();
    if output.status.success() {
        Ok(trimmed.to_string())
    } else {
        let snippet: String = trimmed.chars().take(240).collect();
        Err(format!("exit {:?}: {snippet}", output.status.code()))
    }
}

fn plist_value(plist: &Path, key: &str) -> Option<String> {
    run_command(
        "/usr/bin/plutil",
        &[
            "-extract",
            key,
            "raw",
            "-o",
            "-",
            plist.to_string_lossy().as_ref(),
        ],
        None,
    )
    .ok()
    .map(|value| value.trim().to_string())
}

fn find_app_bundle(bundle_dir: &Path) -> Option<PathBuf> {
    if bundle_dir.extension().and_then(|ext| ext.to_str()) == Some("app") && bundle_dir.is_dir() {
        return Some(bundle_dir.to_path_buf());
    }
    let entries = fs::read_dir(bundle_dir).ok()?;
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().and_then(|ext| ext.to_str()) == Some("app") && path.is_dir())
}

/// Validate packaged bundle identity, signature and checksums together with
/// isolated tray/GUI/Web memory, VRAM and process thresholds for acceptance
/// runs.
pub fn verify_package_and_memory(fixture: &PackageFixture) -> ValidationReport {
    let mut checks = Vec::new();
    let mut push = |name: &str, passed: bool, detail: String| {
        checks.push(ValidationCheck {
            name: name.to_string(),
            passed,
            detail,
        });
    };

    let app = find_app_bundle(&fixture.bundle_dir);
    let mut binary_bytes = 0u64;
    match &app {
        Some(app_path) => {
            let plist = app_path.join("Contents/Info.plist");
            let binary = app_path.join("Contents/MacOS/magpie-rs");
            let version = plist_value(&plist, "CFBundleShortVersionString");
            let lsui = plist_value(&plist, "LSUIElement");
            let identity_ok = version.as_deref() == Some(fixture.expected_version.as_str())
                && lsui.as_deref() == Some("true");
            push(
                "identity",
                identity_ok,
                format!(
                    "version={} expected={} LSUIElement={}",
                    version.as_deref().unwrap_or("missing"),
                    fixture.expected_version,
                    lsui.as_deref().unwrap_or("missing")
                ),
            );

            let arch_result = run_command(
                "/usr/bin/file",
                &["-b", binary.to_string_lossy().as_ref()],
                None,
            );
            let arch_ok = arch_result
                .as_deref()
                .map(|text| text.contains(&fixture.expected_arch))
                .unwrap_or(false);
            push(
                "architecture",
                arch_ok,
                match arch_result {
                    Ok(text) => format!("expected={} file={}", fixture.expected_arch, text),
                    Err(error) => {
                        format!("expected={} file failed: {error}", fixture.expected_arch)
                    }
                },
            );

            let code_result = run_command(
                "/usr/bin/codesign",
                &[
                    "--verify",
                    "--deep",
                    "--strict",
                    app_path.to_string_lossy().as_ref(),
                ],
                None,
            );
            push(
                "codesign",
                code_result.is_ok(),
                match code_result {
                    Ok(text) if text.is_empty() => {
                        "codesign --verify --deep --strict OK".to_string()
                    }
                    Ok(text) => text,
                    Err(error) => error,
                },
            );

            let checksum_result = run_command(
                "/usr/bin/shasum",
                &["-a", "256", "-c", "SHA256SUMS"],
                Some(&fixture.bundle_dir),
            );
            push(
                "sha256sums",
                checksum_result.is_ok(),
                match checksum_result {
                    Ok(text) => format!(
                        "SHA256SUMS OK ({})",
                        text.lines().take(4).collect::<Vec<_>>().join("; ")
                    ),
                    Err(error) => error,
                },
            );

            match fs::metadata(&binary) {
                Ok(metadata) => {
                    binary_bytes = metadata.len();
                    push(
                        "binary_size",
                        binary_bytes <= fixture.max_binary_bytes,
                        format!(
                            "{} bytes <= {} bytes",
                            binary_bytes, fixture.max_binary_bytes
                        ),
                    );
                }
                Err(error) => push(
                    "binary_size",
                    false,
                    format!("{}: {error}", binary.display()),
                ),
            }
        }
        None => {
            push(
                "bundle",
                false,
                format!(
                    "no .app bundle found under {}",
                    fixture.bundle_dir.display()
                ),
            );
            push("identity", false, "skipped: bundle missing".to_string());
            push("architecture", false, "skipped: bundle missing".to_string());
            push("codesign", false, "skipped: bundle missing".to_string());
            push("sha256sums", false, "skipped: bundle missing".to_string());
            push("binary_size", false, "skipped: bundle missing".to_string());
        }
    }

    push(
        "tray_memory",
        fixture.tray_mem_mib <= fixture.max_tray_mem_mib,
        format!(
            "{:.2} MiB <= {:.2} MiB",
            fixture.tray_mem_mib, fixture.max_tray_mem_mib
        ),
    );
    push(
        "gui_memory",
        fixture.gui_mem_mib <= fixture.max_gui_mem_mib,
        format!(
            "{:.2} MiB <= {:.2} MiB",
            fixture.gui_mem_mib, fixture.max_gui_mem_mib
        ),
    );
    push(
        "web_memory",
        fixture.web_mem_mib <= fixture.max_web_mem_mib,
        format!(
            "{:.2} MiB <= {:.2} MiB",
            fixture.web_mem_mib, fixture.max_web_mem_mib
        ),
    );
    push(
        "vram_delta",
        fixture.vram_delta_bytes == 0,
        format!("{} bytes (must be 0)", fixture.vram_delta_bytes),
    );
    push(
        "webkit_children",
        fixture.observed_webkit_children == 0,
        format!(
            "{} WebKit/helper children (must be 0)",
            fixture.observed_webkit_children
        ),
    );
    push(
        "ports_free",
        fixture.ports_free,
        format!("isolated ports released={}", fixture.ports_free),
    );

    ValidationReport {
        checks,
        binary_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_bundle_fails_validation_and_reports_memory_checks() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut fixture = PackageFixture::new(dir.path(), "0.1.0", "x86_64");
        fixture.tray_mem_mib = 11.0;
        fixture.gui_mem_mib = 40.0;
        fixture.web_mem_mib = 2.0;
        let report = verify_package_and_memory(&fixture);
        assert!(!report.ok());
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.name == "bundle" && !check.passed)
        );
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.name == "tray_memory" && check.passed)
        );
        assert!(
            report
                .checks
                .iter()
                .any(|check| check.name == "gui_memory" && check.passed)
        );
    }

    #[test]
    fn memory_and_vram_limits_are_enforced() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut fixture = PackageFixture::new(dir.path(), "0.1.0", "x86_64");
        fixture.tray_mem_mib = 16.0;
        fixture.gui_mem_mib = 81.0;
        fixture.web_mem_mib = 33.0;
        fixture.vram_delta_bytes = 4096;
        fixture.observed_webkit_children = 1;
        fixture.ports_free = false;
        let report = verify_package_and_memory(&fixture);
        for name in [
            "tray_memory",
            "gui_memory",
            "web_memory",
            "vram_delta",
            "webkit_children",
            "ports_free",
        ] {
            assert!(
                report
                    .checks
                    .iter()
                    .any(|check| check.name == name && !check.passed),
                "expected {name} to fail"
            );
        }
    }
}
