//! Credential scanning shared by the CI gate and the local CLI.
//!
//! The rules cover tokens, API keys, private keys, hard-coded cookie/bearer
//! headers and JWTs. Findings never echo the matched secret back, so a CI log
//! cannot leak what it caught.

use std::fs;
use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

/// One secret-detection pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretRule {
    /// Stable rule identifier reported in findings.
    pub id: &'static str,
    /// Human-readable description of what the rule matches.
    pub description: &'static str,
    /// Regular expression evaluated against each line.
    pub pattern: &'static str,
}

/// A single secret match inside a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SecretFinding {
    /// File containing the match.
    pub path: PathBuf,
    /// One-based line number.
    pub line: usize,
    /// Identifier of the rule that matched.
    pub rule_id: String,
    /// Description of the rule that matched.
    pub description: String,
}

const DEFAULT_RULES: &[SecretRule] = &[
    SecretRule {
        id: "github-token",
        description: "GitHub personal access token",
        pattern: r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,})\b",
    },
    SecretRule {
        id: "anthropic-key",
        description: "Anthropic API key",
        pattern: r"\bsk-ant-[A-Za-z0-9_-]{20,}\b",
    },
    SecretRule {
        id: "openai-key",
        description: "OpenAI API key",
        pattern: r"\b(?:sk-(?:proj-|svcacct-)[A-Za-z0-9_-]{20,}|sk-[A-Za-z0-9]{20,})\b",
    },
    SecretRule {
        id: "aws-access-key",
        description: "AWS access key id",
        pattern: r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b",
    },
    SecretRule {
        id: "private-key",
        description: "PEM private key block",
        pattern: r"-----BEGIN (?:[A-Z0-9 ]+ )?PRIVATE KEY-----",
    },
    SecretRule {
        id: "slack-token",
        description: "Slack token",
        pattern: r"\bxox[abprs]-[A-Za-z0-9-]{10,}\b",
    },
    SecretRule {
        id: "google-api-key",
        description: "Google API key",
        pattern: r"\bAIza[0-9A-Za-z_-]{35}\b",
    },
    SecretRule {
        id: "cookie-header",
        description: "Hard-coded Cookie header",
        pattern: r"(?i)\bcookie\s*:\s*[A-Za-z0-9_.-]+=[^;\s]{8,}",
    },
    SecretRule {
        id: "bearer-token",
        description: "Hard-coded Bearer token",
        pattern: r"(?i)\bauthorization\s*:\s*bearer\s+[A-Za-z0-9._~+/-]{20,}",
    },
    SecretRule {
        id: "jwt",
        description: "JSON Web Token",
        pattern: r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b",
    },
];

/// Return the built-in secret-scanning rules.
pub fn default_rules() -> &'static [SecretRule] {
    DEFAULT_RULES
}

static COMPILED_RULES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    DEFAULT_RULES
        .iter()
        .filter_map(|rule| Regex::new(rule.pattern).ok())
        .collect()
});

/// Scan `files` against `rules` and return every match.
///
/// Binary files (containing a NUL byte in the first 8 KiB) and unreadable
/// files are skipped. Findings are sorted by path, line and rule id so CI
/// output is deterministic. Rules whose pattern fails to compile are ignored.
pub fn scan_secrets(files: &[PathBuf], rules: &[SecretRule]) -> Vec<SecretFinding> {
    let compiled: Vec<(&SecretRule, Regex)> = rules
        .iter()
        .filter_map(|rule| Regex::new(rule.pattern).ok().map(|regex| (rule, regex)))
        .collect();

    let mut findings = Vec::new();
    for file in files {
        let Ok(bytes) = fs::read(file) else {
            continue;
        };
        if bytes.iter().take(8192).any(|&byte| byte == 0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        for (index, line) in text.lines().enumerate() {
            for (rule, regex) in &compiled {
                if regex.is_match(line) {
                    findings.push(SecretFinding {
                        path: file.clone(),
                        line: index + 1,
                        rule_id: rule.id.to_string(),
                        description: rule.description.to_string(),
                    });
                }
            }
        }
    }
    findings.sort_by(|a, b| {
        a.path
            .cmp(&b.path)
            .then(a.line.cmp(&b.line))
            .then(a.rule_id.cmp(&b.rule_id))
    });
    findings
}

/// Number of built-in rules whose pattern compiles.
///
/// Exposed for the workspace self-check so a typo in a rule fails CI.
pub fn compiled_default_rule_count() -> usize {
    COMPILED_RULES.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &std::path::Path, content: &str) {
        fs::write(path, content).expect("write fixture");
    }

    #[test]
    fn all_builtin_rules_compile() {
        assert_eq!(compiled_default_rule_count(), default_rules().len());
    }

    #[test]
    fn detects_tokens_private_keys_and_headers() {
        let dir = tempfile::tempdir().expect("tempdir");
        let token_path = dir.path().join("token.txt");
        let token = format!("ghp_{}", "A".repeat(36));
        write(&token_path, &format!("first line\n{token}\n"));

        let key_path = dir.path().join("key.txt");
        write(
            &key_path,
            &format!("{}\n", concat!("-----BEGIN ", "OPENSSH PRIVATE KEY-----")),
        );

        let cookie_path = dir.path().join("cookie.txt");
        write(
            &cookie_path,
            &format!("Cookie: sessionid={}\n", "s".repeat(24)),
        );

        let clean_path = dir.path().join("clean.txt");
        write(&clean_path, "nothing sensitive here\n");

        let findings = scan_secrets(
            &[
                token_path.clone(),
                key_path.clone(),
                cookie_path.clone(),
                clean_path,
            ],
            default_rules(),
        );

        assert!(findings.iter().any(|finding| finding.path == token_path
            && finding.rule_id == "github-token"
            && finding.line == 2));
        assert!(findings.iter().any(|finding| finding.path == key_path
            && finding.rule_id == "private-key"
            && finding.line == 1));
        assert!(findings.iter().any(|finding| finding.path == cookie_path
            && finding.rule_id == "cookie-header"
            && finding.line == 1));
        assert!(
            !findings
                .iter()
                .any(|finding| finding.path.ends_with("clean.txt"))
        );
    }

    #[test]
    fn binary_and_missing_files_are_skipped() {
        let dir = tempfile::tempdir().expect("tempdir");
        let binary_path = dir.path().join("blob.bin");
        fs::write(&binary_path, [0u8, 1, 2, 3]).expect("write binary");
        let missing_path = dir.path().join("missing.txt");
        let findings = scan_secrets(&[binary_path, missing_path], default_rules());
        assert!(findings.is_empty());
    }
}
