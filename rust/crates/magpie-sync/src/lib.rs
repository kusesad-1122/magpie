//! WebDAV, S3 and GitHub configuration sync (Phase 4).
//!
//! Mirrors `internal/davsync`, `internal/sigv4` and `internal/ghtoken`:
//! - [`sigv4`]: hand-rolled AWS Signature Version 4 with official test vectors.
//! - [`backend`]: [`RemoteStore`] implementations for WebDAV (GET/PUT/MKCOL/
//!   PROPFIND), S3-compatible storage (SigV4 GET/PUT/LIST) and the GitHub
//!   contents API.
//! - [`engine`]: manifest-hash two-way sync with conflict policies and local
//!   atomic writes.
//!
//! Credentials are supplied by the caller and never persisted by this crate;
//! the CLI reads them from environment variables and redacts them in output.

pub mod backend;
pub mod engine;
pub mod sigv4;

pub use backend::{
    GitHubStore, MemoryStore, RemoteStore, S3Store, SyncError, WebDavStore, base64_decode,
    base64_encode, parse_multistatus_hrefs,
};
pub use engine::{
    ConflictPolicy, ConflictRecord, DEFAULT_SYNC_FILES, FileDiff, Manifest, ManifestEntry,
    SyncReport, diff, pull_all, push_all, sync_two_way,
};
pub use sigv4::{EMPTY_SHA256, SignedHeaders, Signer, escape, format_stamp, hash, sign_headers};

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

/// Redacted description of a sync target for CLI and GUI display.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncTargetSummary {
    /// Backend kind.
    pub backend: SyncBackend,
    /// Human-readable endpoint/root label (no credentials).
    pub label: String,
    /// Whether credentials are present.
    pub credentials_present: bool,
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
