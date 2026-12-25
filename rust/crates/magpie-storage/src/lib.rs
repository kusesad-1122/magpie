//! Storage primitives shared across MagpieRS.
//!
//! Phase 0 provides atomic file replacement (the basis for config writes in
//! Phase 1) and the repository `.gitignore` security baseline. The SQLite
//! WAL layer (`rusqlite`) lands in Phase 1 under this same crate.

pub mod atomic;
pub mod gitignore;

pub use atomic::write_atomic;
pub use gitignore::{SECURITY_PATTERNS, write_safe_gitignore};
