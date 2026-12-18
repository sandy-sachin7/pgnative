//! Target connection resolution and live PostgreSQL session setup.

use std::path::Path;

use pgnative_db::connection::{
    connect_live, parse_connection_url, ssl_mode_from_str, ConnectionConfig, ConnectionErrorKind,
    ConnectionId, LiveSession,
};
use secrecy::SecretString;
use uuid::Uuid;

use crate::cli::Cli;
use crate::error::CliError;
use crate::storage;

/// Resolved connection target before establishing a TCP/TLS session.
pub struct ResolvedTarget {
    pub config: ConnectionConfig,
    pub password: Option<SecretString>,
    pub history_conn_id: String,
}

/// Read a password from an environment variable name if specified.
pub fn read_password_env(var_name: Option<&str>) -> Result<Option<SecretString>, CliError> {
    let Some(name) = var_name else {
        return Ok(None);
    };
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage(
            "--password-env requires a non-empty variable name",
        ));
    }
    let val = std::env::var(trimmed).map_err(|_| {
        CliError::usage(format!(
            "environment variable '{trimmed}' referenced by --password-env is not set"
        ))
    })?;
    Ok(Some(SecretString::new(val.into())))
}

/// Resolve connection config + optional secret from CLI global options.
///
/// Precedence:
/// 1. `--url` (or `PGNATIVE_URL` env via clap)
/// 2. `-c / --connection` (saved connection in local SQLite + OS keychain)
/// 3. `DATABASE_URL` environment variable fallback
pub fn resolve_target(cli: &Cli, db_path: &Path) -> Result<ResolvedTarget, CliError> {
    let env_password = read_password_env(cli.password_env.as_deref())?;

    if let Some(raw_url) = cli.url.as_deref() {
        let (cfg, url_pw) = parse_connection_url(raw_url).map_err(CliError::usage)?;
        let history_conn_id = cfg.sanitized_url(None);
        return Ok(ResolvedTarget {
            config: cfg,
            password: env_password.or(url_pw),
            history_conn_id,
        });
    }

    if let Some(name_or_id) = cli.connection.as_deref() {
        let conn = storage::open_db(db_path)?;
        let saved = storage::find_connection(&conn, name_or_id)?.ok_or_else(|| {
            CliError::usage(format!(
                "saved connection '{name_or_id}' not found (run `pgnative connections list`)"
            ))
        })?;
        let uuid = Uuid::parse_str(&saved.id).unwrap_or_else(|_| Uuid::new_v4());
        let password = match env_password {
            Some(pw) => Some(pw),
            None => pgnative_storage::keychain::get_password(uuid).ok(),
        };
        let cfg = ConnectionConfig {
            id: ConnectionId(uuid),
            name: saved.name,
            host: saved.host,
            port: saved.port,
            dbname: saved.dbname,
            username: saved.username,
            ssl_mode: ssl_mode_from_str(&saved.ssl_mode),
            ssl_root_cert: None,
            ssh_tunnel: None,
        };
        return Ok(ResolvedTarget {
            config: cfg,
            password,
            history_conn_id: saved.id,
        });
    }

    if let Ok(database_url) = std::env::var("DATABASE_URL") {
        if !database_url.trim().is_empty() {
            let (cfg, url_pw) = parse_connection_url(&database_url).map_err(CliError::usage)?;
            let history_conn_id = cfg.sanitized_url(None);
            return Ok(ResolvedTarget {
                config: cfg,
                password: env_password.or(url_pw),
                history_conn_id,
            });
        }
    }

    Err(CliError::usage(
        "no database target specified: pass --connection <NAME_OR_ID>, --url <POSTGRES_URL>, or set PGNATIVE_URL / DATABASE_URL",
    ))
}

/// Connect to the resolved target and map driver errors into sanitized [`CliError`]s.
pub async fn connect_target(target: &ResolvedTarget) -> Result<LiveSession, CliError> {
    connect_live(&target.config, target.password.as_ref())
        .await
        .map_err(|e| map_connection_error(&e))
}

fn map_connection_error(err: &ConnectionErrorKind) -> CliError {
    CliError::connection(err.to_string())
}
