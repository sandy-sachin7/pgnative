//! Local SQLite storage access shared with `pgnative-app`.
//!
//! Uses the exact same database path (`com.pgnative.pgnative/pgnative.db`) and
//! versioned migration schema so connections and history stay in sync between
//! the desktop GUI and the CLI.

use std::path::{Path, PathBuf};

use chrono::Utc;
use pgnative_storage::connections::SavedConnection;
use pgnative_storage::history::HistoryEntry;
use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::error::CliError;

/// Resolve the default pgNative SQLite DB path, matching `pgnative-app`.
#[must_use]
pub fn default_db_path() -> PathBuf {
    if let Some(proj) = directories::ProjectDirs::from("com", "pgnative", "pgnative") {
        let dir = proj.data_dir().to_path_buf();
        let _ = std::fs::create_dir_all(&dir);
        dir.join("pgnative.db")
    } else {
        std::env::temp_dir().join("pgnative.db")
    }
}

/// Resolve the effective DB path using `--db-path` override when supplied.
#[must_use]
pub fn resolve_db_path(override_path: Option<&Path>) -> PathBuf {
    override_path.map_or_else(default_db_path, Path::to_path_buf)
}

/// Open (or create) the pgNative SQLite database and apply idempotent migrations.
pub fn open_db(path: &Path) -> Result<Connection, CliError> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                CliError::storage(format!(
                    "failed to create database directory '{}': {e}",
                    parent.display()
                ))
            })?;
        }
    }
    let conn = Connection::open(path).map_err(|e| {
        CliError::storage(format!(
            "failed to open SQLite DB '{}': {e}",
            path.display()
        ))
    })?;
    migrate(&conn).map_err(|e| CliError::storage(format!("SQLite migration failed: {e}")))?;
    Ok(conn)
}

/// Apply the exact same additive migrations as `pgnative-app` (up to `user_version = 2`).
fn migrate(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON;",
    )?;
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);

    if version < 1 {
        conn.execute("BEGIN", [])?;
        let res: Result<(), rusqlite::Error> = (|| {
            pgnative_storage::connections::init(conn).map_err(|e| match e {
                pgnative_storage::connections::StoreError::Rusqlite(inner) => inner,
            })?;
            pgnative_storage::history::init(conn).map_err(|e| match e {
                pgnative_storage::history::HistoryError::Rusqlite(inner) => inner,
            })?;
            pgnative_storage::editor_state::init(conn).map_err(|e| match e {
                pgnative_storage::editor_state::EditorError::Rusqlite(inner) => inner,
            })?;
            pgnative_storage::preferences::init(conn).map_err(|e| match e {
                pgnative_storage::preferences::PrefError::Rusqlite(inner) => inner,
                pgnative_storage::preferences::PrefError::Json(_) => {
                    rusqlite::Error::InvalidParameterName("json".into())
                }
            })?;
            conn.execute("PRAGMA user_version=1", [])?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                conn.execute("COMMIT", [])?;
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(e);
            }
        }
    }

    if version < 2 {
        conn.execute("BEGIN", [])?;
        let res: Result<(), rusqlite::Error> = (|| {
            let has_updated: bool = conn
                .prepare("SELECT sql FROM sqlite_master WHERE type='table' AND name='connections'")
                .ok()
                .and_then(|mut s| {
                    s.query_row([], |r| r.get::<_, Option<String>>(0))
                        .ok()
                        .flatten()
                })
                .is_some_and(|sql| sql.contains("updated_at"));
            if !has_updated {
                let _ = conn.execute(
                    "ALTER TABLE connections ADD COLUMN updated_at INTEGER DEFAULT NULL",
                    [],
                );
            }
            let _ = conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_history_connection ON history(connection_id)",
                [],
            );
            let _ = conn.execute(
                "CREATE INDEX IF NOT EXISTS idx_history_executed_at ON history(executed_at DESC)",
                [],
            );
            conn.execute("PRAGMA user_version=2", [])?;
            Ok(())
        })();
        match res {
            Ok(()) => {
                conn.execute("COMMIT", [])?;
            }
            Err(e) => {
                let _ = conn.execute("ROLLBACK", []);
                return Err(e);
            }
        }
    }

    Ok(())
}

/// List all saved connections ordered by name, then id.
pub fn list_connections(conn: &Connection) -> Result<Vec<SavedConnection>, CliError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, host, port, dbname, username, ssl_mode
             FROM connections
             ORDER BY name COLLATE NOCASE ASC, id ASC",
        )
        .map_err(|e| CliError::storage(format!("failed to prepare connections query: {e}")))?;

    let rows = stmt
        .query_map([], |row| {
            Ok(SavedConnection {
                id: row.get(0)?,
                name: row.get(1)?,
                host: row.get(2)?,
                port: row.get(3)?,
                dbname: row.get(4)?,
                username: row.get(5)?,
                ssl_mode: row.get(6)?,
            })
        })
        .map_err(|e| CliError::storage(format!("failed to list connections: {e}")))?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r.map_err(|e| CliError::storage(format!("failed to read connection row: {e}")))?);
    }
    Ok(out)
}

/// Find a saved connection by exact UUID id or exact name.
pub fn find_connection(
    conn: &Connection,
    name_or_id: &str,
) -> Result<Option<SavedConnection>, CliError> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, host, port, dbname, username, ssl_mode
             FROM connections
             WHERE id = ?1 OR name = ?1
             ORDER BY CASE WHEN id = ?1 THEN 0 ELSE 1 END
             LIMIT 1",
        )
        .map_err(|e| CliError::storage(format!("failed to query connection: {e}")))?;

    let mut rows = stmt
        .query([name_or_id])
        .map_err(|e| CliError::storage(format!("failed to query connection: {e}")))?;

    if let Some(row) = rows
        .next()
        .map_err(|e| CliError::storage(format!("failed to read connection: {e}")))?
    {
        Ok(Some(SavedConnection {
            id: row
                .get(0)
                .map_err(|e| CliError::storage(format!("invalid connection id: {e}")))?,
            name: row
                .get(1)
                .map_err(|e| CliError::storage(format!("invalid connection name: {e}")))?,
            host: row
                .get(2)
                .map_err(|e| CliError::storage(format!("invalid connection host: {e}")))?,
            port: row
                .get(3)
                .map_err(|e| CliError::storage(format!("invalid connection port: {e}")))?,
            dbname: row
                .get(4)
                .map_err(|e| CliError::storage(format!("invalid connection dbname: {e}")))?,
            username: row
                .get(5)
                .map_err(|e| CliError::storage(format!("invalid connection username: {e}")))?,
            ssl_mode: row
                .get(6)
                .map_err(|e| CliError::storage(format!("invalid connection ssl_mode: {e}")))?,
        }))
    } else {
        Ok(None)
    }
}

/// Upsert a saved connection (never stores passwords in SQLite).
pub fn upsert_connection(conn: &Connection, saved: &SavedConnection) -> Result<(), CliError> {
    pgnative_storage::connections::upsert(conn, saved)
        .map_err(|e| CliError::storage(format!("failed to save connection: {e}")))
}

/// Remove a saved connection by id. Returns true if a row was deleted.
pub fn delete_connection(conn: &Connection, id: &str) -> Result<bool, CliError> {
    let affected = conn
        .execute("DELETE FROM connections WHERE id = ?1", params![id])
        .map_err(|e| CliError::storage(format!("failed to delete connection: {e}")))?;
    Ok(affected > 0)
}

/// Record a query execution into local SQLite history (sanitized by `pgnative_storage::history`).
pub fn record_history(
    db_path: &Path,
    connection_id: &str,
    sql: &str,
    duration_ms: u64,
    rows_affected: Option<i64>,
    success: bool,
    error_code: Option<String>,
) {
    let Ok(conn) = open_db(db_path) else {
        return;
    };
    let entry = HistoryEntry {
        id: Uuid::new_v4(),
        connection_id: connection_id.to_string(),
        query_text: sql.to_string(),
        executed_at: Utc::now(),
        duration_ms: Some(duration_ms),
        rows_affected,
        success,
        error_code,
    };
    let _ = pgnative_storage::history::insert(&conn, &entry);
}

/// Search local query history (FTS5 when `query` is non-empty, otherwise recents).
pub fn search_history(
    conn: &Connection,
    query: Option<&str>,
    limit: usize,
) -> Result<Vec<HistoryEntry>, CliError> {
    let mut entries = if let Some(q) = query.map(str::trim).filter(|s| !s.is_empty()) {
        pgnative_storage::history::search(conn, q)
            .map_err(|e| CliError::storage(format!("history search failed: {e}")))?
    } else {
        let cap = u32::try_from(limit).unwrap_or(u32::MAX);
        pgnative_storage::history::recent(conn, cap)
            .map_err(|e| CliError::storage(format!("history fetch failed: {e}")))?
    };
    entries.truncate(limit);
    Ok(entries)
}
