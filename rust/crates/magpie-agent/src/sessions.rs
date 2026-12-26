//! Session scanning and detail reading for isolated agent session folders.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::termsafe_lite::sanitize_line;

/// One session file summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionSummary {
    /// Stable id (file stem).
    pub id: String,
    /// Agent or group folder name.
    pub agent: String,
    /// Path relative to the scanned root.
    pub path: String,
    /// First user message preview (sanitized).
    pub preview: String,
    /// File size in bytes.
    pub size_bytes: u64,
    /// Last modified time in Unix milliseconds.
    pub modified_ms: i64,
    /// Number of parsed lines.
    pub lines: usize,
}

/// One message row in a session detail view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMessage {
    /// `user`, `assistant`, `tool` or `other`.
    pub role: String,
    /// Text content (sanitized, truncated).
    pub text: String,
}

/// Session detail with messages and bounded counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionDetail {
    /// Session id.
    pub id: String,
    /// Relative path.
    pub path: String,
    /// Parsed messages in order.
    pub messages: Vec<SessionMessage>,
    /// Total lines in the file.
    pub total_lines: usize,
    /// Whether the message list was truncated by `max_messages`.
    pub truncated: bool,
}

fn modified_ms(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn parse_line(value: &Value) -> Option<SessionMessage> {
    let role = if let Some(role) = value.get("role").and_then(Value::as_str) {
        role.to_string()
    } else {
        let kind = value.get("type").and_then(Value::as_str)?;
        match kind {
            "user" | "human" => "user".to_string(),
            "assistant" => "assistant".to_string(),
            "summary" | "system" => "system".to_string(),
            _ => "other".to_string(),
        }
    };
    let text = extract_text(value);
    if text.trim().is_empty() {
        return None;
    }
    let bounded: String = sanitize_line(&text).chars().take(400).collect();
    Some(SessionMessage {
        role,
        text: bounded,
    })
}

fn extract_text(value: &Value) -> String {
    if let Some(text) = value.get("text").and_then(Value::as_str) {
        return text.to_string();
    }
    if let Some(text) = value.get("content").and_then(Value::as_str) {
        return text.to_string();
    }
    if let Some(message) = value.get("message") {
        return extract_text(message);
    }
    if let Some(content) = value.get("content").and_then(Value::as_array) {
        let mut parts = Vec::new();
        for item in content {
            if let Some(text) = item.get("text").and_then(Value::as_str) {
                parts.push(text.to_string());
            }
        }
        return parts.join(" ");
    }
    if let Some(content) = value.get("content").and_then(Value::as_str) {
        return content.to_string();
    }
    String::new()
}

/// Scan `root` recursively for `.jsonl` and `.json` session files.
pub fn scan_sessions(root: &Path, agent_filter: Option<&str>, query: &str) -> Vec<SessionSummary> {
    let mut files = Vec::new();
    collect_files(root, root, 0, &mut files);
    let needle = query.to_lowercase();
    let mut out = Vec::new();
    for path in files {
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_none_or(|ext| !matches!(ext, "jsonl" | "json"))
        {
            continue;
        }
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".bak") || name == "manifest.json")
        {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if metadata.len() > 16 * 1024 * 1024 {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let relative = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let agent = relative.split('/').next().unwrap_or("sessions").to_string();
        if let Some(filter) = agent_filter
            && !filter.is_empty()
            && !agent.to_lowercase().contains(&filter.to_lowercase())
        {
            continue;
        }
        let mut lines = 0usize;
        let mut preview = String::new();
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            lines += 1;
            if preview.is_empty()
                && let Ok(value) = serde_json::from_str::<Value>(line)
                && let Some(message) = parse_line(&value)
                && message.role == "user"
            {
                preview = message.text;
            }
        }
        if preview.is_empty()
            && let Ok(value) = serde_json::from_str::<Value>(&text)
            && let Some(message) = parse_line(&value)
        {
            preview = message.text;
        }
        if preview.is_empty() {
            preview = "(no user messages)".to_string();
        }
        let preview: String = preview.chars().take(120).collect();
        let haystack = format!("{relative} {preview}").to_lowercase();
        if !needle.is_empty() && !haystack.contains(&needle) {
            continue;
        }
        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("session")
            .to_string();
        out.push(SessionSummary {
            id,
            agent,
            path: relative,
            preview,
            size_bytes: metadata.len(),
            modified_ms: modified_ms(&metadata),
            lines,
        });
    }
    out.sort_by(|a, b| b.modified_ms.cmp(&a.modified_ms).then(a.path.cmp(&b.path)));
    out
}

fn collect_files(_root: &Path, dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            collect_files(_root, &path, depth + 1, out);
        } else if file_type.is_file() {
            out.push(path);
        }
    }
}

/// Read up to `max_messages` messages from a session file inside `root`.
/// Paths that escape the root are rejected.
pub fn read_session(
    root: &Path,
    relative_path: &str,
    max_messages: usize,
) -> Result<SessionDetail, String> {
    if relative_path.contains("..") || relative_path.starts_with('/') {
        return Err("invalid session path".to_string());
    }
    let path = root.join(relative_path);
    let canonical_root = root.canonicalize().map_err(|error| error.to_string())?;
    let canonical = path.canonicalize().map_err(|error| error.to_string())?;
    if !canonical.starts_with(&canonical_root) {
        return Err("session path escapes the sessions root".to_string());
    }
    let metadata = std::fs::metadata(&canonical).map_err(|error| error.to_string())?;
    if metadata.len() > 16 * 1024 * 1024 {
        return Err("session file too large".to_string());
    }
    let text = std::fs::read_to_string(&canonical).map_err(|error| error.to_string())?;
    let mut messages = Vec::new();
    let mut total_lines = 0usize;
    let mut truncated = false;
    if canonical
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext == "json")
        && let Ok(value) = serde_json::from_str::<Value>(&text)
    {
        total_lines = 1;
        if let Some(message) = parse_line(&value) {
            messages.push(message);
        }
    } else {
        for line in text.lines() {
            if line.trim().is_empty() {
                continue;
            }
            total_lines += 1;
            if messages.len() >= max_messages {
                truncated = true;
                continue;
            }
            if let Ok(value) = serde_json::from_str::<Value>(line)
                && let Some(message) = parse_line(&value)
            {
                messages.push(message);
            }
        }
    }
    let id = canonical
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("session")
        .to_string();
    Ok(SessionDetail {
        id,
        path: relative_path.to_string(),
        messages,
        total_lines,
        truncated,
    })
}

/// Current time helper used in tests.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        let sessions = dir.path().join("sessions/claude-code");
        std::fs::create_dir_all(&sessions).expect("mkdir");
        std::fs::write(
            sessions.join("abc123.jsonl"),
            "{\"role\":\"user\",\"content\":\"hello \\u001b[31mworld\"}\n{\"role\":\"assistant\",\"content\":[{\"type\":\"text\",\"text\":\"hi there\"}]}\n",
        )
        .expect("write");
        std::fs::create_dir_all(dir.path().join("sessions/codex")).expect("mkdir");
        std::fs::write(
            dir.path().join("sessions/codex/codex-1.jsonl"),
            "{\"type\":\"user\",\"message\":{\"content\":\"fix the bug\"}}\n{\"type\":\"assistant\",\"message\":{\"content\":\"done\"}}\n",
        )
        .expect("write");
        dir
    }

    #[test]
    fn scans_and_filters_sessions() {
        let dir = fixture();
        let root = dir.path().join("sessions");
        let all = scan_sessions(&root, None, "");
        assert_eq!(all.len(), 2);
        let claude = scan_sessions(&root, Some("claude"), "");
        assert_eq!(claude.len(), 1);
        assert_eq!(claude[0].id, "abc123");
        assert!(claude[0].preview.contains("hello world"));
        assert!(!claude[0].preview.contains('\u{1b}'));
        assert_eq!(claude[0].lines, 2);
        let searched = scan_sessions(&root, None, "bug");
        assert_eq!(searched.len(), 1);
        assert_eq!(searched[0].agent, "codex");
    }

    #[test]
    fn reads_detail_with_limit_and_rejects_traversal() {
        let dir = fixture();
        let root = dir.path().join("sessions");
        let detail = read_session(&root, "claude-code/abc123.jsonl", 1).expect("detail");
        assert_eq!(detail.messages.len(), 1);
        assert!(detail.truncated);
        assert_eq!(detail.messages[0].role, "user");
        assert_eq!(detail.messages[0].text, "hello world");
        assert!(read_session(&root, "../outside.jsonl", 10).is_err());
        assert!(read_session(&root, "/etc/passwd", 10).is_err());
    }
}
