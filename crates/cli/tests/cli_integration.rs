//! End-to-end CLI integration tests using isolated temp `--db-path` SQLite DBs.
//!
//! No Docker or PostgreSQL server required.

use std::path::PathBuf;
use std::process::Command;

use chrono::Utc;
use pgnative_storage::history::{self, HistoryEntry};
use rusqlite::Connection;
use serde_json::Value;
use uuid::Uuid;

fn pgnative_bin() -> &'static str {
    env!("CARGO_BIN_EXE_pgnative")
}

fn temp_db_path(label: &str) -> PathBuf {
    std::env::temp_dir().join(format!("pgnative-cli-{label}-{}.db", Uuid::new_v4()))
}

struct TempDb(PathBuf);

impl Drop for TempDb {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
        let _ = std::fs::remove_file(format!("{}-wal", self.0.display()));
        let _ = std::fs::remove_file(format!("{}-shm", self.0.display()));
    }
}

#[test]
fn connections_add_list_remove_roundtrip_without_passwords() {
    let db = TempDb(temp_db_path("conns"));

    // 1. Add a connection without password (no keychain dependency required).
    let add = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "--json",
            "connections",
            "add",
            "--name",
            "staging",
            "--host",
            "db.staging.internal",
            "--port",
            "5433",
            "--db",
            "app_db",
            "--user",
            "readonly_agent",
            "--ssl-mode",
            "require",
        ])
        .output()
        .expect("run pgnative connections add");

    assert!(
        add.status.success(),
        "add failed: stderr={}",
        String::from_utf8_lossy(&add.stderr)
    );
    let add_json: Value = serde_json::from_slice(&add.stdout).expect("valid add JSON");
    assert_eq!(add_json["ok"], true);
    assert_eq!(add_json["connection"]["name"], "staging");
    assert_eq!(add_json["connection"]["host"], "db.staging.internal");
    assert_eq!(add_json["connection"]["port"], 5433);
    assert_eq!(add_json["connection"]["dbname"], "app_db");
    assert_eq!(add_json["connection"]["username"], "readonly_agent");
    assert_eq!(add_json["connection"]["ssl_mode"], "require");
    assert_eq!(add_json["password_stored"], false);
    assert!(add_json["connection"].get("password").is_none());

    // 2. List connections as JSON.
    let list = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "connections",
            "list",
            "--json",
        ])
        .output()
        .expect("run pgnative connections list");

    assert!(list.status.success());
    let list_json: Value = serde_json::from_slice(&list.stdout).expect("valid list JSON");
    assert_eq!(list_json["ok"], true);
    assert_eq!(list_json["count"], 1);
    let conns = list_json["connections"].as_array().unwrap();
    assert_eq!(conns.len(), 1);
    assert_eq!(conns[0]["name"], "staging");
    assert!(conns[0].get("password").is_none());

    // Verify raw SQLite bytes contain no password column or secret.
    let raw_db = std::fs::read(&db.0).expect("read sqlite file");
    let raw_str = String::from_utf8_lossy(&raw_db);
    assert!(raw_str.contains("db.staging.internal"));
    assert!(!raw_str.to_ascii_lowercase().contains("password"));

    // 3. Remove by name.
    let remove = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "--json",
            "connections",
            "remove",
            "staging",
        ])
        .output()
        .expect("run pgnative connections remove");

    assert!(remove.status.success());
    let rm_json: Value = serde_json::from_slice(&remove.stdout).expect("valid remove JSON");
    assert_eq!(rm_json["ok"], true);
    assert_eq!(rm_json["removed"]["name"], "staging");

    // 4. List again — must be empty.
    let list_after = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "connections",
            "list",
            "--json",
        ])
        .output()
        .expect("run pgnative connections list after remove");

    assert!(list_after.status.success());
    let after_json: Value = serde_json::from_slice(&list_after.stdout).expect("valid after JSON");
    assert_eq!(after_json["count"], 0);
}

#[test]
fn history_search_returns_fts_matches_and_recents() {
    let db = TempDb(temp_db_path("history"));

    // Initialize DB via CLI so migrations match.
    let init = Command::new(pgnative_bin())
        .args(["--db-path", db.0.to_str().unwrap(), "connections", "list"])
        .output()
        .expect("init db");
    assert!(init.status.success());

    // Seed history entries directly through pgnative-storage.
    let conn = Connection::open(&db.0).expect("open seeded db");
    history::insert(
        &conn,
        &HistoryEntry {
            id: Uuid::new_v4(),
            connection_id: "conn-1".into(),
            query_text: "SELECT id, email FROM customers WHERE active = true".into(),
            executed_at: Utc::now(),
            duration_ms: Some(14),
            rows_affected: Some(42),
            success: true,
            error_code: None,
        },
    )
    .expect("insert history 1");
    history::insert(
        &conn,
        &HistoryEntry {
            id: Uuid::new_v4(),
            connection_id: "conn-1".into(),
            query_text: "SELECT count(*) FROM invoices".into(),
            executed_at: Utc::now(),
            duration_ms: Some(5),
            rows_affected: Some(1),
            success: true,
            error_code: None,
        },
    )
    .expect("insert history 2");
    drop(conn);

    // FTS search for "customers".
    let search = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "history",
            "search",
            "customers",
            "--json",
        ])
        .output()
        .expect("run history search");

    assert!(
        search.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&search.stderr)
    );
    let json: Value = serde_json::from_slice(&search.stdout).expect("valid history JSON");
    assert_eq!(json["ok"], true);
    assert_eq!(json["count"], 1);
    assert!(json["entries"][0]["query_text"]
        .as_str()
        .unwrap()
        .contains("customers"));

    // Empty query returns recents (2 entries).
    let recents = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "history",
            "search",
            "--limit",
            "10",
            "--json",
        ])
        .output()
        .expect("run history recents");

    assert!(recents.status.success());
    let recents_json: Value = serde_json::from_slice(&recents.stdout).expect("valid recents JSON");
    assert_eq!(recents_json["ok"], true);
    assert_eq!(recents_json["count"], 2);
}

#[test]
fn error_output_sanitizes_passwords_and_sets_exit_codes() {
    let db = TempDb(temp_db_path("err"));

    // 1. Unsupported URL scheme with embedded password -> exit 2, password redacted.
    let bad_scheme = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "--json",
            "--url",
            "mysql://alice:super_secret_pw_123@127.0.0.1:5432/mydb",
            "connections",
            "test",
        ])
        .output()
        .expect("run bad scheme");

    assert_eq!(bad_scheme.status.code(), Some(2));
    let stderr = String::from_utf8_lossy(&bad_scheme.stderr);
    assert!(
        !stderr.contains("super_secret_pw_123"),
        "password leaked in stderr: {stderr}"
    );
    let err_json: Value = serde_json::from_str(&stderr).expect("JSON error on stderr");
    assert_eq!(err_json["ok"], false);
    assert_eq!(err_json["error"]["code"], "usage");

    // 2. Connection refused on closed localhost port with password in URL -> exit 3, password redacted.
    let conn_refused = Command::new(pgnative_bin())
        .args([
            "--db-path",
            db.0.to_str().unwrap(),
            "--json",
            "--url",
            "postgres://alice:another_secret_pw_999@127.0.0.1:1/mydb?sslmode=disable",
            "connections",
            "test",
        ])
        .output()
        .expect("run connection refused");

    assert_eq!(conn_refused.status.code(), Some(3));
    let stderr2 = String::from_utf8_lossy(&conn_refused.stderr);
    assert!(
        !stderr2.contains("another_secret_pw_999"),
        "password leaked in connection error: {stderr2}"
    );
    let err_json2: Value = serde_json::from_str(&stderr2).expect("JSON error on stderr");
    assert_eq!(err_json2["ok"], false);
    assert_eq!(err_json2["error"]["code"], "connection");
}
