//! `pgnative connections` — list, add, remove, and test PostgreSQL connections.

use std::path::Path;
use std::time::Instant;

use pgnative_db::connection::{parse_connection_url, ssl_mode_from_str};
use pgnative_storage::connections::SavedConnection;
use serde::Serialize;
use uuid::Uuid;

use crate::cli::{Cli, ConnectionAddArgs, ConnectionsCommand, OutputFormat};
use crate::connect;
use crate::error::CliError;
use crate::output;
use crate::storage;

#[derive(Debug, Serialize)]
struct ConnectionsListOut {
    connections: Vec<SavedConnection>,
    count: usize,
}

#[derive(Debug, Serialize)]
struct ConnectionAddOut {
    connection: SavedConnection,
    password_stored: bool,
}

#[derive(Debug, Serialize)]
struct ConnectionRemoveOut {
    removed: SavedConnection,
}

#[derive(Debug, Serialize)]
struct ConnectionTestOut {
    host: String,
    port: u16,
    dbname: String,
    username: String,
    ssl_mode: String,
    version: String,
    latency_ms: u64,
}

pub async fn run(
    cli: &Cli,
    action: &ConnectionsCommand,
    db_path: &Path,
    format: OutputFormat,
) -> Result<(), CliError> {
    match action {
        ConnectionsCommand::List => run_list(db_path, format),
        ConnectionsCommand::Add(args) => run_add(cli, args, db_path, format),
        ConnectionsCommand::Remove { name_or_id } => run_remove(name_or_id, db_path, format),
        ConnectionsCommand::Test => run_test(cli, db_path, format).await,
    }
}

fn run_list(db_path: &Path, format: OutputFormat) -> Result<(), CliError> {
    let conn = storage::open_db(db_path)?;
    let list = storage::list_connections(&conn)?;
    match format {
        OutputFormat::Json => {
            let out = ConnectionsListOut {
                count: list.len(),
                connections: list,
            };
            output::print_json_ok(&out)
        }
        OutputFormat::Jsonl => output::print_jsonl(&list),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec![
                "id".into(),
                "name".into(),
                "host".into(),
                "port".into(),
                "dbname".into(),
                "username".into(),
                "ssl_mode".into(),
            ];
            let rows: Vec<Vec<String>> = list
                .iter()
                .map(|c| {
                    vec![
                        c.id.clone(),
                        c.name.clone(),
                        c.host.clone(),
                        c.port.to_string(),
                        c.dbname.clone(),
                        c.username.clone(),
                        c.ssl_mode.clone(),
                    ]
                })
                .collect();
            output::print_tabular(format, &headers, &rows)
        }
    }
}

fn run_add(
    cli: &Cli,
    args: &ConnectionAddArgs,
    db_path: &Path,
    format: OutputFormat,
) -> Result<(), CliError> {
    let name = args.name.trim();
    if name.is_empty() {
        return Err(CliError::usage("--name cannot be empty"));
    }

    let env_password = connect::read_password_env(cli.password_env.as_deref())?;

    let (host, port, dbname, username, ssl_mode, url_password) = if let Some(raw_url) =
        cli.url.as_deref()
    {
        let (cfg, pw) = parse_connection_url(raw_url).map_err(CliError::usage)?;
        (
            cfg.host,
            cfg.port,
            cfg.dbname,
            cfg.username,
            cfg.ssl_mode.to_string(),
            pw,
        )
    } else {
        let host = args
            .host
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CliError::usage("provide either --url <POSTGRES_URL> or --host <HOST> --db <DB>")
            })?
            .to_string();
        let db = args
            .db
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                CliError::usage("--db <DB> is required when adding a connection without --url")
            })?
            .to_string();
        let username = args.user.as_deref().map_or("", str::trim).to_string();
        let ssl_mode = ssl_mode_from_str(&args.ssl_mode).to_string();
        (host, args.port, db, username, ssl_mode, None)
    };

    let conn = storage::open_db(db_path)?;
    // Reuse existing UUID if a connection with the same name already exists.
    let id = match storage::find_connection(&conn, name)? {
        Some(existing) => Uuid::parse_str(&existing.id).unwrap_or_else(|_| Uuid::new_v4()),
        None => Uuid::new_v4(),
    };

    let password = env_password.or(url_password);
    let mut password_stored = false;
    if let Some(pw) = password {
        pgnative_storage::keychain::set_password(id, pw).map_err(|e| {
            CliError::storage(format!("failed to store password in OS keychain: {e}"))
        })?;
        password_stored = true;
    }

    let saved = SavedConnection {
        id: id.to_string(),
        name: name.to_string(),
        host,
        port,
        dbname,
        username,
        ssl_mode,
    };
    storage::upsert_connection(&conn, &saved)?;

    match format {
        OutputFormat::Json => output::print_json_ok(&ConnectionAddOut {
            connection: saved,
            password_stored,
        }),
        OutputFormat::Jsonl => output::print_jsonl(&[saved]),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec![
                "id".into(),
                "name".into(),
                "host".into(),
                "port".into(),
                "dbname".into(),
                "username".into(),
                "ssl_mode".into(),
            ];
            let rows = vec![vec![
                saved.id,
                saved.name,
                saved.host,
                saved.port.to_string(),
                saved.dbname,
                saved.username,
                saved.ssl_mode,
            ]];
            output::print_tabular(format, &headers, &rows)
        }
    }
}

fn run_remove(name_or_id: &str, db_path: &Path, format: OutputFormat) -> Result<(), CliError> {
    let conn = storage::open_db(db_path)?;
    let existing = storage::find_connection(&conn, name_or_id)?
        .ok_or_else(|| CliError::usage(format!("saved connection '{name_or_id}' not found")))?;

    storage::delete_connection(&conn, &existing.id)?;
    if let Ok(uuid) = Uuid::parse_str(&existing.id) {
        // Best-effort keychain cleanup: ignore if no password was stored or keychain unavailable.
        let _ = pgnative_storage::keychain::delete_password(uuid);
    }

    match format {
        OutputFormat::Json => output::print_json_ok(&ConnectionRemoveOut { removed: existing }),
        OutputFormat::Jsonl => output::print_jsonl(&[existing]),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec!["removed_id".into(), "removed_name".into()];
            let rows = vec![vec![existing.id, existing.name]];
            output::print_tabular(format, &headers, &rows)
        }
    }
}

async fn run_test(cli: &Cli, db_path: &Path, format: OutputFormat) -> Result<(), CliError> {
    let target = connect::resolve_target(cli, db_path)?;
    let start = Instant::now();
    let mut session = connect::connect_target(&target).await?;

    let row = session
        .client
        .query_one("SELECT version()", &[])
        .await
        .map_err(|e| CliError::query(pgnative_results::stream::pg_error_text(&e)))?;
    let version: String = row.get(0);
    let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    session.abort_driver();

    let out = ConnectionTestOut {
        host: target.config.host,
        port: target.config.port,
        dbname: target.config.dbname,
        username: target.config.username,
        ssl_mode: target.config.ssl_mode.to_string(),
        version,
        latency_ms,
    };

    match format {
        OutputFormat::Json => output::print_json_ok(&out),
        OutputFormat::Jsonl => output::print_jsonl(&[out]),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec![
                "host".into(),
                "port".into(),
                "dbname".into(),
                "ssl_mode".into(),
                "latency_ms".into(),
                "version".into(),
            ];
            let rows = vec![vec![
                out.host,
                out.port.to_string(),
                out.dbname,
                out.ssl_mode,
                out.latency_ms.to_string(),
                out.version,
            ]];
            output::print_tabular(format, &headers, &rows)
        }
    }
}
