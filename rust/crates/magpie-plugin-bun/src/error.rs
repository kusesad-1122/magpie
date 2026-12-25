//! Error types for the Bun plugin host supervisor.

use std::path::PathBuf;

/// Failures raised while discovering Bun, starting or talking to a plugin host.
#[derive(Debug, thiserror::Error)]
pub enum BunError {
    /// No usable Bun runtime was found.
    #[error("bun runtime not found; checked: {searched:?} (set MAGPIE_BUN_BIN to override)")]
    BunNotFound {
        /// Candidate locations that were probed.
        searched: Vec<String>,
    },
    /// The configured runtime path is not executable.
    #[error("bun runtime at {path} is not executable")]
    BunNotExecutable {
        /// Path that failed the executable check.
        path: PathBuf,
    },
    /// Materializing host scripts failed.
    #[error("materialize plugin host scripts: {0}")]
    Materialize(#[from] std::io::Error),
    /// Host script hash verification failed.
    #[error("plugin host script {path} does not match its content hash")]
    ScriptHashMismatch {
        /// Path whose content differed from the expected digest.
        path: PathBuf,
    },
    /// Spawning the host process failed.
    #[error("spawn plugin host: {0}")]
    Spawn(String),
    /// Host exited or closed its pipes.
    #[error("plugin host is not running: {0}")]
    HostGone(String),
    /// Protocol error while framing messages.
    #[error("plugin host protocol error: {0}")]
    Protocol(#[from] magpie_plugin_protocol::ProtocolError),
    /// A host call failed with an error message from the host.
    #[error("plugin host call failed: {0}")]
    Host(String),
    /// A host call did not finish before its timeout.
    #[error("plugin host call {method} timed out after {millis} ms")]
    Timeout {
        /// RPC method name.
        method: String,
        /// Timeout in milliseconds.
        millis: u64,
    },
    /// Plugin package management failed.
    #[error("plugin package operation failed: {0}")]
    Package(String),
}
