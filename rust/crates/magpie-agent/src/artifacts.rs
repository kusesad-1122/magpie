//! Artifact catalogue backed by the SQLite `docs`/`totals` tables
//! (`internal/artifact/db.go`) with path-traversal guards and bounded export.

use std::path::{Path, PathBuf};

use magpie_storage::Database;
use serde::{Deserialize, Serialize};

/// Artifact errors.
#[derive(Debug, thiserror::Error)]
pub enum ArtifactError {
    /// Invalid or unsafe artifact path.
    #[error("invalid artifact path: {0}")]
    InvalidPath(String),
    /// Database failure.
    #[error("database error: {0}")]
    Database(String),
    /// Artifact not found.
    #[error("artifact not found: {0}")]
    NotFound(String),
    /// Export exceeded the size limit.
    #[error("artifact too large to export ({size} bytes > {limit})")]
    TooLarge {
        /// Artifact size.
        size: usize,
        /// Maximum allowed.
        limit: usize,
    },
    /// File write failed.
    #[error("io error: {0}")]
    Io(String),
}

/// Artifact document metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactMeta {
    /// Document path (starts with `/`).
    pub path: String,
    /// Collection path (everything before the last `/`).
    pub coll: String,
    /// Body length in bytes.
    pub bytes: usize,
    /// Version counter.
    pub version: i64,
    /// Last update time (Unix ms).
    pub updated: i64,
}

/// Listing plus rollup totals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactListing {
    /// Total documents from `totals`.
    pub total_docs: i64,
    /// Total body bytes from `totals`.
    pub total_bytes: i64,
    /// Documents (bounded to `limit`).
    pub docs: Vec<ArtifactMeta>,
}

/// Artifact body metadata plus content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArtifactBody {
    /// Document metadata.
    pub meta: ArtifactMeta,
    /// Document body.
    pub body: String,
}

/// Validate an artifact path: absolute, no traversal, no control characters.
pub fn is_safe_artifact_path(path: &str) -> bool {
    if path.is_empty() || path.len() > 512 || !path.starts_with('/') {
        return false;
    }
    if path.contains("..") || path.contains('\\') || path.contains('\0') {
        return false;
    }
    if path.chars().any(|ch| ch.is_control()) {
        return false;
    }
    // Disallow empty or dot-only segments.
    path.split('/')
        .skip(1)
        .all(|segment| !segment.is_empty() && segment != "." && !segment.contains(':'))
}

fn open_existing(db_path: &Path) -> Result<Option<Database>, ArtifactError> {
    if !db_path.exists() {
        return Ok(None);
    }
    Database::open(db_path)
        .map(Some)
        .map_err(|error| ArtifactError::Database(error.to_string()))
}

/// List artifact documents (newest first) with totals.
pub fn list_artifacts(db_path: &Path, limit: usize) -> Result<ArtifactListing, ArtifactError> {
    let Some(database) = open_existing(db_path)? else {
        return Ok(ArtifactListing::default());
    };
    let (total_docs, total_bytes) = database
        .artifact_totals()
        .map_err(|error| ArtifactError::Database(error.to_string()))?;
    let mut docs = Vec::new();
    let mut statement = database
        .conn()
        .prepare(
            "SELECT path, coll, length(body), version, updated FROM docs ORDER BY updated DESC, path LIMIT ?1",
        )
        .map_err(|error| ArtifactError::Database(error.to_string()))?;
    let rows = statement
        .query_map([limit.min(2000) as i64], |row| {
            Ok(ArtifactMeta {
                path: row.get(0)?,
                coll: row.get(1)?,
                bytes: row.get::<_, i64>(2)?.max(0) as usize,
                version: row.get(3)?,
                updated: row.get(4)?,
            })
        })
        .map_err(|error| ArtifactError::Database(error.to_string()))?;
    for row in rows {
        docs.push(row.map_err(|error| ArtifactError::Database(error.to_string()))?);
    }
    Ok(ArtifactListing {
        total_docs,
        total_bytes,
        docs,
    })
}

/// Read one artifact body after validating its path.
pub fn read_artifact(db_path: &Path, path: &str) -> Result<ArtifactBody, ArtifactError> {
    if !is_safe_artifact_path(path) {
        return Err(ArtifactError::InvalidPath(path.to_string()));
    }
    let Some(database) = open_existing(db_path)? else {
        return Err(ArtifactError::NotFound(path.to_string()));
    };
    let body = database
        .artifact_doc(path)
        .map_err(|error| ArtifactError::Database(error.to_string()))?;
    let Some(body) = body else {
        return Err(ArtifactError::NotFound(path.to_string()));
    };
    let mut statement = database
        .conn()
        .prepare("SELECT coll, version, updated FROM docs WHERE path = ?1")
        .map_err(|error| ArtifactError::Database(error.to_string()))?;
    let (coll, version, updated) = statement
        .query_row([path], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })
        .map_err(|error| ArtifactError::Database(error.to_string()))?;
    Ok(ArtifactBody {
        meta: ArtifactMeta {
            path: path.to_string(),
            coll,
            bytes: body.len(),
            version,
            updated,
        },
        body,
    })
}

/// Export one artifact to `out_dir` with a sanitized filename.
pub fn export_artifact(
    db_path: &Path,
    path: &str,
    out_dir: &Path,
    max_bytes: usize,
) -> Result<PathBuf, ArtifactError> {
    let artifact = read_artifact(db_path, path)?;
    if artifact.body.len() > max_bytes {
        return Err(ArtifactError::TooLarge {
            size: artifact.body.len(),
            limit: max_bytes,
        });
    }
    let file_name = sanitize_export_name(path);
    std::fs::create_dir_all(out_dir).map_err(|error| ArtifactError::Io(error.to_string()))?;
    let target = out_dir.join(file_name);
    let tmp = out_dir.join(format!(
        ".{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("artifact")
    ));
    std::fs::write(&tmp, artifact.body.as_bytes())
        .map_err(|error| ArtifactError::Io(error.to_string()))?;
    std::fs::rename(&tmp, &target).map_err(|error| ArtifactError::Io(error.to_string()))?;
    Ok(target)
}

/// Derive a safe single-component filename from an artifact path.
pub fn sanitize_export_name(path: &str) -> String {
    let mut name: String = path
        .trim_start_matches('/')
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') {
                ch
            } else {
                '_'
            }
        })
        .collect();
    while name.contains("..") {
        name = name.replace("..", "_");
    }
    let trimmed = name.trim_matches('_').trim_start_matches('.').to_string();
    if trimmed.is_empty() {
        "artifact".to_string()
    } else {
        trimmed.chars().take(96).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seeded_db() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("usage.db");
        let db = Database::open(&path).expect("db");
        db.put_artifact_doc("/notes/hello.md", "# Hello\nworld", 100)
            .expect("put");
        db.put_artifact_doc("/docs/plan", "plan body", 200)
            .expect("put2");
        (dir, path)
    }

    #[test]
    fn lists_reads_and_exports_artifacts() {
        let (dir, path) = seeded_db();
        let listing = list_artifacts(&path, 10).expect("list");
        assert_eq!(listing.total_docs, 2);
        assert_eq!(listing.docs.len(), 2);
        assert_eq!(listing.docs[0].path, "/docs/plan");
        let body = read_artifact(&path, "/notes/hello.md").expect("read");
        assert_eq!(body.body, "# Hello\nworld");
        assert_eq!(body.meta.coll, "/notes");
        let out_dir = dir.path().join("export");
        let exported = export_artifact(&path, "/notes/hello.md", &out_dir, 1024).expect("export");
        assert!(exported.starts_with(&out_dir));
        assert_eq!(std::fs::read_to_string(exported).unwrap(), "# Hello\nworld");
        assert!(matches!(
            export_artifact(&path, "/notes/hello.md", &out_dir, 3),
            Err(ArtifactError::TooLarge { .. })
        ));
    }

    #[test]
    fn rejects_traversal_and_missing_databases() {
        for bad in [
            "",
            "notes/a",
            "/../etc/passwd",
            "/a/../b",
            "/a\\b",
            "/a\0b",
            "/a/b:c",
        ] {
            assert!(!is_safe_artifact_path(bad), "{bad:?} should be unsafe");
        }
        for good in ["/a", "/notes/hello.md", "/docs/plan-2_v1.json"] {
            assert!(is_safe_artifact_path(good), "{good:?} should be safe");
        }
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(matches!(
            read_artifact(&dir.path().join("missing.db"), "/a"),
            Err(ArtifactError::NotFound(_))
        ));
        assert!(
            list_artifacts(&dir.path().join("missing.db"), 10)
                .unwrap()
                .docs
                .is_empty()
        );
        let (_d, path) = seeded_db();
        assert!(matches!(
            read_artifact(&path, "/../secret"),
            Err(ArtifactError::InvalidPath(_))
        ));
        assert!(matches!(
            read_artifact(&path, "/nope"),
            Err(ArtifactError::NotFound(_))
        ));
    }

    #[test]
    fn export_name_is_a_single_safe_component() {
        let name = sanitize_export_name("/notes/../../etc/passwd");
        assert!(!name.contains('/'));
        assert!(!name.contains(".."));
        let name = sanitize_export_name("/a/b c.md");
        assert_eq!(name, "a_b_c.md");
    }
}
