//! SQLite WAL storage layer (`rusqlite`, bundled SQLite).
//!
//! Upstream magpie keeps its durable gateway data in JSON/JSONL files
//! (`usage.jsonl`, `affinity.json`, `balance-history.json`,
//! `credits-daily.json`) and uses SQLite only for artifact page data
//! (`internal/artifact/db.go`) and the session index
//! (`internal/sessions/said_index.go`). MagpieRS keeps the same config-file
//! compatibility for the former and adds a transactional SQLite ledger that
//! mirrors those record shapes. The artifact document store mirrors
//! `internal/artifact/db.go` exactly: `docs(path, coll, body, version, updated,
//! lease_holder, lease_until)`, indexes `docs_coll` / `docs_coll_path`, and the
//! `totals(k=0, docs, bytes)` rollup row.
//!
//! Every connection is configured with:
//! `PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;
//!  PRAGMA busy_timeout = 5000; PRAGMA foreign_keys = ON;`
//! Migrations are idempotent and tracked through `PRAGMA user_version`.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, params};

/// Errors returned by the SQLite storage layer.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// SQLite reported an error.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// Filesystem setup failed.
    #[error("io error: {0}")]
    Io(#[from] io::Error),
}

/// One usage row recorded after a gateway request settles.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct UsageRecord {
    /// Unix timestamp in milliseconds.
    pub ts_ms: i64,
    /// Provider id, if known.
    pub provider_id: Option<String>,
    /// Model id.
    pub model: Option<String>,
    /// Wire protocol used.
    pub protocol: Option<String>,
    /// Caller key id, if the request was authenticated with a named key.
    pub caller_key_id: Option<String>,
    /// Prompt/input tokens.
    pub prompt_tokens: i64,
    /// Completion/output tokens.
    pub completion_tokens: i64,
    /// Cached input read tokens.
    pub cache_read_tokens: i64,
    /// Cached input write tokens.
    pub cache_write_tokens: i64,
    /// Total tokens reported by the upstream.
    pub total_tokens: i64,
    /// Estimated cost in USD.
    pub cost_usd: f64,
    /// HTTP status returned to the client.
    pub status: Option<i64>,
    /// Whether the response was streamed.
    pub stream: bool,
    /// Upstream latency in milliseconds.
    pub latency_ms: Option<i64>,
}

const MIGRATION_1: &str = r#"
CREATE TABLE IF NOT EXISTS usage_records (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_ms INTEGER NOT NULL,
    provider_id TEXT,
    model TEXT,
    protocol TEXT,
    caller_key_id TEXT,
    prompt_tokens INTEGER NOT NULL DEFAULT 0,
    completion_tokens INTEGER NOT NULL DEFAULT 0,
    cache_read_tokens INTEGER NOT NULL DEFAULT 0,
    cache_write_tokens INTEGER NOT NULL DEFAULT 0,
    total_tokens INTEGER NOT NULL DEFAULT 0,
    cost_usd REAL NOT NULL DEFAULT 0,
    status INTEGER,
    stream INTEGER NOT NULL DEFAULT 0,
    latency_ms INTEGER
);
CREATE INDEX IF NOT EXISTS idx_usage_ts ON usage_records(ts_ms);
CREATE INDEX IF NOT EXISTS idx_usage_key_ts ON usage_records(caller_key_id, ts_ms);

CREATE TABLE IF NOT EXISTS ledger_entries (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_ms INTEGER NOT NULL,
    caller_key_id TEXT NOT NULL,
    kind TEXT NOT NULL CHECK(kind IN ('reserve', 'settle', 'release', 'adjust')),
    tokens INTEGER NOT NULL,
    amount_usd REAL NOT NULL DEFAULT 0,
    ref TEXT
);
CREATE INDEX IF NOT EXISTS idx_ledger_key_ts ON ledger_entries(caller_key_id, ts_ms);

CREATE TABLE IF NOT EXISTS affinity_cache (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    expires_at INTEGER
);

CREATE TABLE IF NOT EXISTS balance_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    ts_ms INTEGER NOT NULL,
    provider_id TEXT NOT NULL,
    balance REAL,
    currency TEXT,
    raw TEXT
);
CREATE INDEX IF NOT EXISTS idx_balance_provider_ts ON balance_history(provider_id, ts_ms);

CREATE TABLE IF NOT EXISTS credits_daily (
    day TEXT NOT NULL,
    provider_id TEXT NOT NULL,
    credits REAL NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (day, provider_id)
);

-- Mirrors internal/artifact/db.go's per-artifact document store (docs + totals).
CREATE TABLE IF NOT EXISTS docs (
    path TEXT PRIMARY KEY,
    coll TEXT NOT NULL,
    body TEXT NOT NULL,
    version INTEGER NOT NULL,
    updated INTEGER NOT NULL,
    lease_holder TEXT NOT NULL DEFAULT '',
    lease_until INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS docs_coll ON docs(coll);
CREATE INDEX IF NOT EXISTS docs_coll_path ON docs(coll, path);
CREATE TABLE IF NOT EXISTS totals (
    k INTEGER PRIMARY KEY CHECK (k = 0),
    docs INTEGER NOT NULL,
    bytes INTEGER NOT NULL
);
INSERT OR IGNORE INTO totals VALUES (0, 0, 0);
"#;

const MIGRATIONS: &[&str] = &[MIGRATION_1];

/// Current Unix time in milliseconds.
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Handle to one SQLite database configured for WAL operation.
#[derive(Debug)]
pub struct Database {
    conn: Connection,
}

impl Database {
    /// Open (creating if needed) the database at `path`, configure WAL
    /// pragmas and run pending migrations.
    pub fn open(path: &Path) -> Result<Self, DbError> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let database = Self { conn };
        database.configure()?;
        database.migrate()?;
        // internal/artifact/db.go chmods its data.db to 0600 after setup.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(database)
    }

    /// Open an in-memory database (tests and ephemeral runs).
    pub fn open_in_memory() -> Result<Self, DbError> {
        let conn = Connection::open_in_memory()?;
        let database = Self { conn };
        database.configure()?;
        database.migrate()?;
        Ok(database)
    }

    fn configure(&self) -> Result<(), DbError> {
        self.conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA busy_timeout = 5000;
             PRAGMA foreign_keys = ON;",
        )?;
        Ok(())
    }

    /// Apply pending migrations inside transactions, tracking `user_version`.
    pub fn migrate(&self) -> Result<(), DbError> {
        let current: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        let start = usize::try_from(current).unwrap_or(0);
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(start) {
            let version = (index + 1) as i64;
            self.conn.execute_batch("BEGIN IMMEDIATE;")?;
            let step = (|| -> Result<(), rusqlite::Error> {
                self.conn.execute_batch(sql)?;
                self.conn.pragma_update(None, "user_version", version)?;
                Ok(())
            })();
            match step {
                Ok(()) => self.conn.execute_batch("COMMIT;")?,
                Err(error) => {
                    let _ = self.conn.execute_batch("ROLLBACK;");
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }

    /// Underlying connection (for advanced callers and tests).
    pub fn conn(&self) -> &Connection {
        &self.conn
    }

    /// `PRAGMA journal_mode` as a lowercase string.
    pub fn journal_mode(&self) -> Result<String, DbError> {
        let mode: String = self
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))?;
        Ok(mode.to_ascii_lowercase())
    }

    /// `PRAGMA synchronous` numeric level (1 = NORMAL).
    pub fn synchronous(&self) -> Result<i64, DbError> {
        Ok(self
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))?)
    }

    /// `PRAGMA busy_timeout` in milliseconds.
    pub fn busy_timeout(&self) -> Result<i64, DbError> {
        Ok(self
            .conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))?)
    }

    /// Insert one usage record and return its row id.
    pub fn insert_usage(&self, record: &UsageRecord) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO usage_records (
                ts_ms, provider_id, model, protocol, caller_key_id,
                prompt_tokens, completion_tokens, cache_read_tokens, cache_write_tokens,
                total_tokens, cost_usd, status, stream, latency_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                record.ts_ms,
                record.provider_id,
                record.model,
                record.protocol,
                record.caller_key_id,
                record.prompt_tokens,
                record.completion_tokens,
                record.cache_read_tokens,
                record.cache_write_tokens,
                record.total_tokens,
                record.cost_usd,
                record.status,
                i64::from(record.stream),
                record.latency_ms,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Number of usage rows.
    pub fn usage_count(&self) -> Result<i64, DbError> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM usage_records", [], |row| row.get(0))?)
    }

    /// Insert a ledger entry (`reserve`, `settle`, `release` or `adjust`).
    pub fn insert_ledger(
        &self,
        caller_key_id: &str,
        kind: &str,
        tokens: i64,
        amount_usd: f64,
        now: i64,
    ) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO ledger_entries (ts_ms, caller_key_id, kind, tokens, amount_usd)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now, caller_key_id, kind, tokens, amount_usd],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Sum of `tokens` for one caller key and ledger kind.
    pub fn ledger_sum(&self, caller_key_id: &str, kind: &str) -> Result<i64, DbError> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(tokens), 0) FROM ledger_entries WHERE caller_key_id = ?1 AND kind = ?2",
            params![caller_key_id, kind],
            |row| row.get(0),
        )?)
    }

    /// Insert or replace an affinity cache entry.
    pub fn put_affinity(
        &self,
        key: &str,
        value: &str,
        now: i64,
        expires_at: Option<i64>,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO affinity_cache (key, value, updated_at, expires_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value,
                updated_at = excluded.updated_at, expires_at = excluded.expires_at",
            params![key, value, now, expires_at],
        )?;
        Ok(())
    }

    /// Read a non-expired affinity cache entry.
    pub fn get_affinity(&self, key: &str, now: i64) -> Result<Option<String>, DbError> {
        let mut statement = self.conn.prepare(
            "SELECT value FROM affinity_cache WHERE key = ?1 AND (expires_at IS NULL OR expires_at > ?2)",
        )?;
        let mut rows = statement.query(params![key, now])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }

    /// Record one balance-history sample.
    pub fn insert_balance(
        &self,
        provider_id: &str,
        balance: Option<f64>,
        currency: Option<&str>,
        raw: Option<&str>,
        now: i64,
    ) -> Result<i64, DbError> {
        self.conn.execute(
            "INSERT INTO balance_history (ts_ms, provider_id, balance, currency, raw)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![now, provider_id, balance, currency, raw],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Accumulate daily credits for a provider.
    pub fn add_credits_daily(
        &self,
        day: &str,
        provider_id: &str,
        credits: f64,
        now: i64,
    ) -> Result<(), DbError> {
        self.conn.execute(
            "INSERT INTO credits_daily (day, provider_id, credits, updated_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(day, provider_id) DO UPDATE SET
                credits = credits_daily.credits + excluded.credits,
                updated_at = excluded.updated_at",
            params![day, provider_id, credits, now],
        )?;
        Ok(())
    }

    /// Read accumulated daily credits for a provider.
    pub fn credits_daily(&self, day: &str, provider_id: &str) -> Result<f64, DbError> {
        let mut statement = self
            .conn
            .prepare("SELECT credits FROM credits_daily WHERE day = ?1 AND provider_id = ?2")?;
        let mut rows = statement.query(params![day, provider_id])?;
        match rows.next()? {
            Some(row) => Ok(row.get(0)?),
            None => Ok(0.0),
        }
    }

    /// Insert or update an artifact document, mirroring `internal/artifact/db.go`:
    /// `coll` is the document's collection path (everything before the last
    /// `/`), `version` increments on every write, and the `totals` rollup row
    /// tracks document count and total body bytes. Returns the stored version.
    pub fn put_artifact_doc(&self, path: &str, body: &str, now: i64) -> Result<i64, DbError> {
        let coll = path.rfind('/').map_or("", |index| &path[..index]);
        self.conn.execute_batch("BEGIN IMMEDIATE;")?;
        let step = (|| -> Result<i64, rusqlite::Error> {
            let existing: Option<(i64, i64)> = match self.conn.query_row(
                "SELECT version, octet_length(body) FROM docs WHERE path = ?1",
                params![path],
                |row| Ok((row.get(0)?, row.get(1)?)),
            ) {
                Ok(found) => Some(found),
                Err(rusqlite::Error::QueryReturnedNoRows) => None,
                Err(error) => return Err(error),
            };
            let (version, old_len, docs_delta) = match existing {
                Some((version, old_len)) => (version + 1, old_len, 0_i64),
                None => (1, 0, 1_i64),
            };
            self.conn.execute(
                "INSERT INTO docs (path, coll, body, version, updated)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(path) DO UPDATE SET body = excluded.body,
                    version = excluded.version, updated = excluded.updated",
                params![path, coll, body, version, now],
            )?;
            let new_len = body.len() as i64;
            self.conn.execute(
                "UPDATE totals SET docs = docs + ?1, bytes = bytes - ?2 + ?3 WHERE k = 0",
                params![docs_delta, old_len, new_len],
            )?;
            Ok(version)
        })();
        match step {
            Ok(version) => {
                self.conn.execute_batch("COMMIT;")?;
                Ok(version)
            }
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(error.into())
            }
        }
    }

    /// Read one artifact document body.
    pub fn artifact_doc(&self, path: &str) -> Result<Option<String>, DbError> {
        let mut statement = self.conn.prepare("SELECT body FROM docs WHERE path = ?1")?;
        let mut rows = statement.query(params![path])?;
        match rows.next()? {
            Some(row) => Ok(Some(row.get(0)?)),
            None => Ok(None),
        }
    }

    /// `(docs, bytes)` from the `totals` rollup row.
    pub fn artifact_totals(&self) -> Result<(i64, i64), DbError> {
        Ok(self
            .conn
            .query_row("SELECT docs, bytes FROM totals WHERE k = 0", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wal_pragmas_are_applied_and_migrations_are_idempotent() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("magpie.db");
        let db = Database::open(&path).expect("open");
        assert_eq!(db.journal_mode().expect("journal"), "wal");
        assert_eq!(db.synchronous().expect("sync"), 1);
        assert_eq!(db.busy_timeout().expect("timeout"), 5000);

        let version: i64 = db
            .conn()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("version");
        assert_eq!(version, MIGRATIONS.len() as i64);

        db.migrate().expect("second migrate");
        let version2: i64 = db
            .conn()
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .expect("version");
        assert_eq!(version2, version);
        drop(db);

        let reopened = Database::open(&path).expect("reopen");
        assert_eq!(reopened.journal_mode().expect("journal"), "wal");
    }

    #[test]
    fn usage_ledger_affinity_and_credits_round_trip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Database::open(&dir.path().join("magpie.db")).expect("open");

        let record = UsageRecord {
            ts_ms: 1_700_000_000_000,
            provider_id: Some("provider-a".into()),
            model: Some("model-x".into()),
            protocol: Some("openai-chat".into()),
            caller_key_id: Some("key-1".into()),
            prompt_tokens: 100,
            completion_tokens: 50,
            total_tokens: 150,
            cost_usd: 0.000_45,
            status: Some(200),
            stream: true,
            latency_ms: Some(42),
            ..UsageRecord::default()
        };
        let id = db.insert_usage(&record).expect("insert usage");
        assert!(id > 0);
        assert_eq!(db.usage_count().expect("count"), 1);

        db.insert_ledger("key-1", "reserve", 1000, 0.0, 1)
            .expect("reserve");
        db.insert_ledger("key-1", "settle", 150, 0.000_45, 2)
            .expect("settle");
        db.insert_ledger("key-1", "release", -850, 0.0, 3)
            .expect("release");
        assert_eq!(db.ledger_sum("key-1", "settle").expect("sum"), 150);
        assert_eq!(db.ledger_sum("key-1", "reserve").expect("sum"), 1000);

        db.put_affinity("model-x", "provider-a", 10, Some(100))
            .expect("put");
        assert_eq!(
            db.get_affinity("model-x", 50).expect("get"),
            Some("provider-a".to_string())
        );
        assert_eq!(db.get_affinity("model-x", 100).expect("expired"), None);

        db.insert_balance("provider-a", Some(12.5), Some("usd"), None, 1)
            .expect("balance");
        db.add_credits_daily("2026-12-26", "provider-a", 2.5, 1)
            .expect("credits");
        db.add_credits_daily("2026-12-26", "provider-a", 1.5, 2)
            .expect("credits");
        assert_eq!(
            db.credits_daily("2026-12-26", "provider-a")
                .expect("credits"),
            4.0
        );

        let version = db
            .put_artifact_doc("/notes/a", "{\"text\":\"hi\"}", 5)
            .expect("artifact");
        assert_eq!(version, 1);
        assert_eq!(
            db.artifact_doc("/notes/a").expect("read artifact"),
            Some("{\"text\":\"hi\"}".to_string())
        );
        let coll: String = db
            .conn()
            .query_row("SELECT coll FROM docs WHERE path = '/notes/a'", [], |row| {
                row.get(0)
            })
            .expect("coll");
        assert_eq!(coll, "/notes");
        assert_eq!(db.artifact_totals().expect("totals"), (1, 13));
        let version2 = db
            .put_artifact_doc("/notes/a", "{\"text\":\"bye\"}", 6)
            .expect("update artifact");
        assert_eq!(version2, 2);
        assert_eq!(db.artifact_totals().expect("totals"), (1, 14));
        let lease: (String, i64) = db
            .conn()
            .query_row(
                "SELECT lease_holder, lease_until FROM docs WHERE path = '/notes/a'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .expect("lease columns");
        assert_eq!(lease, (String::new(), 0));
    }

    #[test]
    fn concurrent_writers_serialize_through_busy_timeout() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("concurrent.db");
        let db = Database::open(&path).expect("open");
        drop(db);

        let writer_path = path.clone();
        let writer = std::thread::spawn(move || {
            let db = Database::open(&writer_path).expect("writer open");
            for i in 0..200 {
                db.insert_ledger("key-concurrent", "reserve", 1, 0.0, i)
                    .expect("insert");
            }
        });
        let reader_path = path.clone();
        let reader = std::thread::spawn(move || {
            let db = Database::open(&reader_path).expect("reader open");
            for _ in 0..50 {
                db.ledger_sum("key-concurrent", "reserve").expect("sum");
            }
        });
        writer.join().expect("writer");
        reader.join().expect("reader");

        let db = Database::open(&path).expect("reopen");
        assert_eq!(
            db.ledger_sum("key-concurrent", "reserve").expect("sum"),
            200
        );
    }

    #[test]
    fn rolled_back_transaction_leaves_no_partial_rows() {
        let dir = tempfile::tempdir().expect("tempdir");
        let db = Database::open(&dir.path().join("rollback.db")).expect("open");
        db.conn().execute_batch("BEGIN IMMEDIATE;").expect("begin");
        db.insert_ledger("key-rb", "reserve", 5, 0.0, 1)
            .expect("insert");
        db.conn().execute_batch("ROLLBACK;").expect("rollback");
        assert_eq!(db.ledger_sum("key-rb", "reserve").expect("sum"), 0);
    }
}
