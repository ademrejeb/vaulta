//! Vaulta SQLite storage: schema migrations, repositories and FTS5 indexing.
//!
//! One `SqliteStore` is shared by the CLI and TUI. Writes are transactional;
//! command relations and the full-text index are updated in the same transaction
//! as the command row.

mod capture;
mod commands;
mod extras;
mod projects;
mod templates;
mod trait_impl;
mod util;
mod workflows;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;
use vaulta_core::errors::{Result, VaultaError};

pub use util::StoreError;

use crate::util::StoreResult;

pub mod migrations {
    /// Ordered, immutable schema migrations. Never edit an applied migration;
    /// add a new one instead.
    pub const MIGRATIONS: &[(i64, &str)] = &[(1, include_str!("migrations/0001_initial.sql"))];

    pub fn latest_version() -> i64 {
        MIGRATIONS.last().map(|(version, _)| *version).unwrap_or(0)
    }
}

pub struct SqliteStore {
    pub(crate) conn: Mutex<Connection>,
    pub(crate) path: PathBuf,
}

impl std::fmt::Debug for SqliteStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SqliteStore")
            .field("path", &self.path)
            .finish()
    }
}

impl SqliteStore {
    /// Open (or create) a database, applying pending migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let existed = path.exists();
        let connection = Connection::open(&path).map_err(storage_error)?;
        Self::prepare(connection, path, existed)
    }

    /// In-memory database, used by tests and `vaulta doctor --dry-run`.
    pub fn open_in_memory() -> Result<Self> {
        let connection = Connection::open_in_memory().map_err(storage_error)?;
        Self::prepare(connection, PathBuf::from(":memory:"), false)
    }

    fn prepare(mut connection: Connection, path: PathBuf, existed: bool) -> Result<Self> {
        configure(&connection, &path)?;
        migrate(&mut connection, &path, existed)?;
        Ok(Self {
            conn: Mutex::new(connection),
            path,
        })
    }

    pub(crate) fn lock(&self) -> StoreResult<MutexGuard<'_, Connection>> {
        self.conn.lock().map_err(|_| {
            VaultaError::Storage("database lock was poisoned by a previous panic".to_string())
                .into()
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

fn storage_error(error: rusqlite::Error) -> VaultaError {
    VaultaError::Storage(error.to_string())
}

fn configure(connection: &Connection, path: &Path) -> Result<()> {
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;\
             PRAGMA busy_timeout = 5000;\
             PRAGMA synchronous = NORMAL;\
             PRAGMA temp_store = MEMORY;\
             PRAGMA trusted_schema = OFF;",
        )
        .map_err(storage_error)?;
    // WAL is the right journal for a file database; in-memory ignores it.
    if path != Path::new(":memory:") {
        let _ = connection.pragma_update(None, "journal_mode", "WAL");
    }
    Ok(())
}

fn migrate(connection: &mut Connection, path: &Path, existed: bool) -> Result<()> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (\
                version INTEGER PRIMARY KEY,\
                applied_at TEXT NOT NULL\
             );",
        )
        .map_err(storage_error)?;
    let current: i64 = connection
        .query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )
        .map_err(storage_error)?;
    let latest = migrations::latest_version();
    if current > latest {
        return Err(VaultaError::Storage(format!(
            "database schema v{current} is newer than this Vaulta build (v{latest}); upgrade Vaulta"
        )));
    }
    if current == latest {
        return Ok(());
    }
    if existed && current > 0 {
        // Keep a copy before an irreversible upgrade. Failure does not block the
        // upgrade, but is surfaced in the log.
        let backup = path.with_extension(format!("pre-v{current}.bak"));
        if !backup.exists() {
            if let Err(error) = std::fs::copy(path, &backup) {
                tracing::warn!(path = %backup.display(), %error, "could not back up database before migration");
            } else {
                tracing::info!(path = %backup.display(), "database backed up before migration");
            }
        }
    }
    for (version, sql) in migrations::MIGRATIONS
        .iter()
        .filter(|(version, _)| *version > current)
    {
        let transaction = connection.transaction().map_err(storage_error)?;
        transaction.execute_batch(sql).map_err(storage_error)?;
        transaction
            .execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                rusqlite::params![
                    version,
                    vaulta_core::time::to_rfc3339(&vaulta_core::models::now())
                ],
            )
            .map_err(storage_error)?;
        transaction
            .pragma_update(None, "user_version", version)
            .map_err(storage_error)?;
        transaction.commit().map_err(storage_error)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_migrates() {
        let store = SqliteStore::open_in_memory().unwrap();
        let report = vaulta_core::repo::VaultStore::integrity_check(&store).unwrap();
        assert!(report.ok, "{report:?}");
        assert_eq!(report.schema_version, 1);
        assert!(report.fts_ready);
    }

    #[test]
    fn migration_is_idempotent() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("vaulta.db");
        {
            let _store = SqliteStore::open(&path).unwrap();
        }
        let store = SqliteStore::open(&path).unwrap();
        let version: i64 = store
            .lock()
            .unwrap()
            .query_row(
                "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(version, 1);
    }
}
