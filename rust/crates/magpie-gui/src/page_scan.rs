//! Headless scan of upstream mock reference pages.
//!
//! The Phase 7 reference capture keeps a copy of the upstream web assets plus
//! a synthetic fetch mock in a temporary directory. This helper loads every
//! `*.html` page in such a directory with headless Chrome and collects
//! JavaScript console errors (uncaught exceptions, unhandled rejections and
//! console errors) so the reference set can be gated on zero page errors.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// JavaScript errors observed while loading one mock reference page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageErrorReport {
    /// Page file path that was loaded.
    pub path: PathBuf,
    /// Console / runtime error messages, newest last.
    pub errors: Vec<String>,
}

impl PageErrorReport {
    /// Whether the page produced no JavaScript error.
    pub fn is_clean(&self) -> bool {
        self.errors.is_empty()
    }
}

const CHROME_CANDIDATES: [&str; 2] = [
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
];

fn chrome_binary() -> Option<PathBuf> {
    CHROME_CANDIDATES
        .iter()
        .map(PathBuf::from)
        .find(|candidate| candidate.exists())
}

fn is_error_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.contains("uncaught")
        || lower.contains("unhandled")
        || lower.contains("typeerror")
        || lower.contains("referenceerror")
        || lower.contains("syntaxerror")
        || (lower.contains("console") && lower.contains("error"))
}

/// Load every `*.html` page under `dir` in headless Chrome and report the
/// JavaScript console errors of each page.
///
/// Pages are loaded from `file://` with a bounded virtual-time budget; the
/// scan is skipped (returning an empty list) when no HTML page exists in the
/// directory or no Chromium binary is installed on this machine.
pub fn scan_mock_pages(dir: &Path) -> Vec<PageErrorReport> {
    let mut pages: Vec<PathBuf> = fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.is_file()
                        && path
                            .extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| ext.eq_ignore_ascii_case("html"))
                })
                .collect()
        })
        .unwrap_or_default();
    pages.sort();
    if pages.is_empty() {
        return Vec::new();
    }
    let Some(chrome) = chrome_binary() else {
        return pages
            .into_iter()
            .map(|path| PageErrorReport {
                path,
                errors: vec!["headless Chromium not found".to_string()],
            })
            .collect();
    };

    let mut reports = Vec::with_capacity(pages.len());
    for page in pages {
        let url = format!("file://{}", page.to_string_lossy());
        let output = Command::new(&chrome)
            .args([
                "--headless=new",
                "--disable-gpu",
                "--no-sandbox",
                "--allow-file-access-from-files",
                "--enable-logging=stderr",
                "--log-level=0",
                "--virtual-time-budget=4000",
                "--dump-dom",
                &url,
            ])
            .output();
        let mut errors = Vec::new();
        match output {
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                errors.extend(
                    stderr
                        .lines()
                        .filter(|line| is_error_line(line))
                        .map(str::to_string),
                );
            }
            Err(err) => errors.push(format!("failed to launch headless Chromium: {err}")),
        }
        reports.push(PageErrorReport { path: page, errors });
    }
    reports
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_error_report_clean_flag_reflects_errors() {
        let clean = PageErrorReport::default();
        assert!(clean.is_clean());
        let broken = PageErrorReport {
            path: PathBuf::from("gateway.html"),
            errors: vec!["TypeError: p.agents is not iterable".to_string()],
        };
        assert!(!broken.is_clean());
    }

    #[test]
    fn error_line_detection_matches_runtime_failures() {
        assert!(is_error_line(
            "CONSOLE(1): Uncaught TypeError: x is not a function"
        ));
        assert!(is_error_line("ReferenceError: foo is not defined"));
        assert!(!is_error_line(
            "CONSOLE(0): [magpie] gateway: gateway.render"
        ));
    }
}
