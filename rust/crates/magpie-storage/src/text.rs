//! UTF-8 text file reading for acceptance instructions, prompt files and CLI workflows.
//!
//! Kept in `magpie-storage` so Phase 5 acceptance tooling and other CLI
//! commands share one explicit-path reader instead of duplicating `fs::read_to_string`.
//! No path restriction is imposed here: callers that need isolated-workspace
//! confinement use `resolve_cli_config_dir` or `ensure_isolated_root`.

use std::path::Path;

/// Read a UTF-8 instruction or prompt file from an explicit path.
pub fn read_text_file(path: &Path) -> Result<String, std::io::Error> {
    std::fs::read_to_string(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_utf8_prompt_and_rejects_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("phase5_prompt.md");
        std::fs::write(&path, "# Phase 5\n验收任务书\n").expect("write");
        assert_eq!(
            read_text_file(&path).expect("read"),
            "# Phase 5\n验收任务书\n"
        );
        assert!(read_text_file(&dir.path().join("missing.md")).is_err());
    }
}
