//! Storage primitives shared across MagpieRS.
//!
//! Phase 0 provided atomic file replacement and the repository `.gitignore`
//! security baseline. Phase 1 adds owner-only (0600) writes, cross-process
//! file locks and the SQLite WAL layer (`rusqlite`, bundled).

pub mod atomic;
pub mod cache;
pub mod filelock;
pub mod gitignore;
pub mod sqlite;
pub mod text;

pub use atomic::{write_atomic, write_atomic_private, write_atomic_with_mode};
pub use cache::{cache_path, read_fresh_cache, read_stale_cache, write_cache};
pub use filelock::{FileLock, LockError};
pub use gitignore::{SECURITY_PATTERNS, write_safe_gitignore};
pub use sqlite::{Database, DbError, UsageRecord, now_ms};
pub use text::read_text_file;
