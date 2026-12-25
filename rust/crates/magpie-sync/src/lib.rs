//! WebDAV, S3 and GitHub configuration sync (Phase 4).
//!
//! Mirrors `internal/davsync`, `internal/sigv4` and `internal/ghtoken`,
//! including conflict detection and merge handling. Phase 0 only pins the
//! backend identifiers.

use serde::{Deserialize, Serialize};

/// Remote storage backends supported by configuration sync.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SyncBackend {
    /// WebDAV server.
    WebDav,
    /// S3-compatible object storage (AWS Signature Version 4).
    S3,
    /// GitHub repository storage.
    GitHub,
}

impl SyncBackend {
    /// Every sync backend required by Phase 4.
    pub const ALL: [SyncBackend; 3] = [SyncBackend::WebDav, SyncBackend::S3, SyncBackend::GitHub];
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backends_round_trip_through_serde() {
        for backend in SyncBackend::ALL {
            let json = serde_json::to_string(&backend).expect("serialize");
            let parsed: SyncBackend = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(parsed, backend);
        }
    }
}
