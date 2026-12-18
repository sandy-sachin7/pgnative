//! SQLite connections (non-secret) — per AGENTS §27.
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedConnection {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub dbname: String,
    pub username: String,
    pub ssl_mode: String,
}

#[derive(Debug, Error)]
pub enum StoreError {
    #[error("rusqlite: {0}")]
    Rusqlite(#[from] rusqlite::Error),
}

pub fn init(conn: &Connection) -> Result<(), StoreError> {
    conn.execute(
        "CREATE TABLE IF NOT EXISTS connections (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            host TEXT NOT NULL,
            port INTEGER NOT NULL,
            dbname TEXT NOT NULL,
            username TEXT NOT NULL,
            ssl_mode TEXT NOT NULL
        )",
        [],
    )?;
    Ok(())
}

pub fn upsert(conn: &Connection, c: &SavedConnection) -> Result<(), StoreError> {
    conn.execute(
        "INSERT INTO connections(id,name,host,port,dbname,username,ssl_mode)
         VALUES (?1,?2,?3,?4,?5,?6,?7)
         ON CONFLICT(id) DO UPDATE SET name=?2, host=?3, port=?4, dbname=?5, username=?6, ssl_mode=?7",
        params![c.id, c.name, c.host, c.port, c.dbname, c.username, c.ssl_mode],
    )?;
    Ok(())
}

pub fn list(conn: &Connection) -> Result<Vec<SavedConnection>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT id, name, host, port, dbname, username, ssl_mode
         FROM connections
         ORDER BY name COLLATE NOCASE ASC, id ASC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(SavedConnection {
            id: r.get(0)?,
            name: r.get(1)?,
            host: r.get(2)?,
            port: r.get(3)?,
            dbname: r.get(4)?,
            username: r.get(5)?,
            ssl_mode: r.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub fn delete(conn: &Connection, id: &str) -> Result<bool, StoreError> {
    let affected = conn.execute("DELETE FROM connections WHERE id = ?1", params![id])?;
    Ok(affected > 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        let c = SavedConnection {
            id: "1".into(),
            name: "local".into(),
            host: "localhost".into(),
            port: 5432,
            dbname: "test".into(),
            username: "bob".into(),
            ssl_mode: "prefer".into(),
        };
        upsert(&conn, &c).unwrap();
    }

    #[test]
    fn list_and_delete_roundtrip() {
        let conn = Connection::open_in_memory().unwrap();
        init(&conn).unwrap();
        assert!(list(&conn).unwrap().is_empty());
        assert!(!delete(&conn, "missing").unwrap());

        let c1 = SavedConnection {
            id: "2".into(),
            name: "prod-analytics".into(),
            host: "db.prod.internal".into(),
            port: 5432,
            dbname: "analytics".into(),
            username: "analyst".into(),
            ssl_mode: "require".into(),
        };
        let c2 = SavedConnection {
            id: "1".into(),
            name: "local-dev".into(),
            host: "localhost".into(),
            port: 5432,
            dbname: "postgres".into(),
            username: "postgres".into(),
            ssl_mode: "prefer".into(),
        };
        upsert(&conn, &c1).unwrap();
        upsert(&conn, &c2).unwrap();

        let all = list(&conn).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "local-dev");
        assert_eq!(all[1].name, "prod-analytics");

        assert!(delete(&conn, "1").unwrap());
        assert!(!delete(&conn, "1").unwrap());

        let remaining = list(&conn).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "2");
    }

    /// §24: the SQLite file must never contain a password — there is not even
    /// a column for one. Writes a temp file DB, upserts, then scans raw bytes.
    #[test]
    fn sqlite_file_contains_no_password() {
        let path =
            std::env::temp_dir().join(format!("pgnative-p5-test-{}.db", uuid::Uuid::new_v4()));
        let conn = Connection::open(&path).unwrap();
        init(&conn).unwrap();
        upsert(
            &conn,
            &SavedConnection {
                id: "abc".into(),
                name: "prod".into(),
                host: "db.example".into(),
                port: 5432,
                dbname: "app".into(),
                username: "alice".into(),
                ssl_mode: "verify-full".into(),
            },
        )
        .unwrap();
        drop(conn);
        let bytes = std::fs::read(&path).unwrap();
        let blob = String::from_utf8_lossy(&bytes);
        // Usernames/hosts are non-secret and must survive; a password sentinel
        // must be absent (no password is ever written — see PRAGMA check below).
        assert!(blob.contains("alice"));
        assert!(!blob.contains("s3cret-pw-never-stored"));
        // The schema itself must offer no password-shaped column.
        let conn = Connection::open(&path).unwrap();
        let mut stmt = conn.prepare("PRAGMA table_info(connections)").unwrap();
        let cols: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .map(|c| c.unwrap().to_ascii_lowercase())
            .collect();
        for col in &cols {
            assert!(
                !col.contains("pass") && !col.contains("secret") && !col.contains("pwd"),
                "no secret column allowed, found: {col}"
            );
        }
        std::fs::remove_file(&path).ok();
    }
}
