//! `pgnative query` — bounded, read-only-capable, cancel-on-timeout SQL execution.

use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use pgnative_db::connection::LiveSession;
use pgnative_results::export::export_csv;
use pgnative_results::store::{ResultStore, StoreConfig};
use pgnative_results::stream::{
    channel, column_meta_from_pg, pg_error_text, spawn_drive, StreamConfig, StreamEvent,
};
use pgnative_results::value::{CellValue, Row};
use serde::Serialize;
use serde_json::Value;

use crate::cli::{Cli, OutputFormat, QueryArgs};
use crate::connect;
use crate::error::CliError;
use crate::output;
use crate::storage;

/// Bounded result returned by [`execute_query_bounded`].
pub struct QueryExecution {
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Serialize)]
struct QueryJsonOut {
    columns: Vec<String>,
    rows: Vec<Value>,
    row_count: usize,
    truncated: bool,
    elapsed_ms: u64,
}

/// Resolve SQL input from positional arg, `--file`, or `--stdin` / `-`.
pub fn resolve_sql(
    positional: Option<&str>,
    file: Option<&Path>,
    stdin_flag: bool,
) -> Result<String, CliError> {
    let from_dash = positional.is_some_and(|s| s.trim() == "-");
    let use_stdin = stdin_flag || from_dash;

    let sources = usize::from(positional.is_some() && !from_dash)
        + usize::from(file.is_some())
        + usize::from(use_stdin);

    if sources == 0 {
        return Err(CliError::usage(
            "no SQL provided: pass <SQL>, --file <PATH>, or --stdin / -",
        ));
    }
    if sources > 1 {
        return Err(CliError::usage(
            "specify only one SQL source: positional <SQL>, --file <PATH>, or --stdin",
        ));
    }

    let sql = if use_stdin {
        let mut buf = String::new();
        std::io::stdin()
            .read_to_string(&mut buf)
            .map_err(|e| CliError::usage(format!("failed to read SQL from stdin: {e}")))?;
        buf
    } else if let Some(path) = file {
        std::fs::read_to_string(path).map_err(|e| {
            CliError::usage(format!("failed to read SQL file '{}': {e}", path.display()))
        })?
    } else {
        positional.unwrap_or_default().to_string()
    };

    if sql.trim().is_empty() {
        return Err(CliError::usage("SQL input is empty"));
    }
    Ok(sql)
}

pub async fn run(
    cli: &Cli,
    args: &QueryArgs,
    db_path: &Path,
    format: OutputFormat,
) -> Result<(), CliError> {
    let sql = resolve_sql(args.sql.as_deref(), args.file.as_deref(), args.stdin)?;
    run_sql(
        cli,
        &sql,
        args.read_only,
        args.timeout_ms,
        args.max_rows,
        args.no_history,
        db_path,
        format,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn run_sql(
    cli: &Cli,
    sql: &str,
    read_only: bool,
    timeout_ms: u64,
    max_rows: usize,
    no_history: bool,
    db_path: &Path,
    format: OutputFormat,
) -> Result<(), CliError> {
    let target = connect::resolve_target(cli, db_path)?;
    let mut session = connect::connect_target(&target).await?;

    let start = Instant::now();
    let result = execute_query_bounded(&session, sql, read_only, timeout_ms, max_rows).await;
    session.abort_driver();

    match result {
        Ok(exec) => {
            if !no_history {
                let rows_i64 = i64::try_from(exec.rows.len()).ok();
                storage::record_history(
                    db_path,
                    &target.history_conn_id,
                    sql,
                    exec.elapsed_ms,
                    rows_i64,
                    true,
                    None,
                );
            }
            render_query_result(&exec, format)
        }
        Err(err) => {
            if !no_history {
                let elapsed = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
                storage::record_history(
                    db_path,
                    &target.history_conn_id,
                    sql,
                    elapsed,
                    None,
                    false,
                    Some(format!("{:?}", err.code).to_ascii_lowercase()),
                );
            }
            Err(err)
        }
    }
}

/// Execute a single SQL query with optional read-only transaction wrapper,
/// real PostgreSQL `CancelRequest` on timeout, and bounded `ResultStore` buffering.
pub async fn execute_query_bounded(
    session: &LiveSession,
    sql: &str,
    read_only: bool,
    timeout_ms: u64,
    max_rows: usize,
) -> Result<QueryExecution, CliError> {
    let start = Instant::now();

    if read_only {
        session
            .client
            .batch_execute("BEGIN TRANSACTION READ ONLY")
            .await
            .map_err(|e| CliError::query(pg_error_text(&e)))?;
    }

    let exec_res = if timeout_ms > 0 {
        let dur = Duration::from_millis(timeout_ms);
        if let Ok(inner) = tokio::time::timeout(dur, run_streamed(session, sql, max_rows)).await {
            inner
        } else {
            // Send a real PostgreSQL CancelRequest over the session's TLS posture.
            let _ = session.cancel_query_via_tls().await;
            Err(CliError::timeout(format!(
                "query timed out after {timeout_ms}ms (CancelRequest sent)"
            )))
        }
    } else {
        run_streamed(session, sql, max_rows).await
    };

    if read_only {
        let _ = session.client.batch_execute("ROLLBACK").await;
    }

    let (columns, rows, truncated) = exec_res?;
    let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
    Ok(QueryExecution {
        columns,
        rows,
        truncated,
        elapsed_ms,
    })
}

async fn run_streamed(
    session: &LiveSession,
    sql: &str,
    max_rows: usize,
) -> Result<(Vec<String>, Vec<Row>, bool), CliError> {
    let stmt = session
        .client
        .prepare(sql)
        .await
        .map_err(|e| CliError::query(pg_error_text(&e)))?;

    let metas: Vec<_> = stmt.columns().iter().map(column_meta_from_pg).collect();
    let empty: Vec<&(dyn tokio_postgres::types::ToSql + Sync)> = Vec::new();
    let row_stream = session
        .client
        .query_raw(&stmt, empty)
        .await
        .map_err(|e| CliError::query(pg_error_text(&e)))?;

    let stream_cfg = StreamConfig::default();
    let (tx, mut rx) = channel(&stream_cfg);
    let drive = spawn_drive(Box::pin(row_stream), metas, stream_cfg, tx);

    let mut store = ResultStore::new(StoreConfig {
        row_budget: max_rows.max(1),
        byte_budget: 64 * 1024 * 1024,
    });
    let mut buffered: usize = 0;
    let mut truncated = false;

    while let Some(ev) = rx.recv().await {
        match ev {
            StreamEvent::Meta(cols) => {
                store.set_columns(cols.into_iter().map(|c| c.name).collect());
            }
            StreamEvent::Batch(batch) => {
                if max_rows == 0 {
                    if !batch.is_empty() {
                        truncated = true;
                        break;
                    }
                    continue;
                }
                if buffered >= max_rows {
                    truncated = true;
                    break;
                }
                let remaining = max_rows - buffered;
                if batch.len() > remaining {
                    store.push_batch(batch.into_iter().take(remaining).collect());
                    truncated = true;
                    break;
                }
                buffered += batch.len();
                store.push_batch(batch);
            }
            StreamEvent::Complete { .. } => {
                store.complete();
                break;
            }
            StreamEvent::Error(e) => {
                store.fail();
                drive.abort();
                return Err(CliError::query(e.to_string()));
            }
            StreamEvent::Cancelled => {
                store.cancel();
                drive.abort();
                return Err(CliError::timeout("query cancelled"));
            }
        }
    }

    drop(rx);
    if truncated {
        let _ = session.cancel_query_via_tls().await;
        drive.abort();
    } else {
        let _ = drive.await;
    }

    let columns = store.columns();
    let rows = store.snapshot_range(0, store.len()).to_vec();
    Ok((columns, rows, truncated))
}

/// Render a [`QueryExecution`] according to the requested [`OutputFormat`].
pub fn render_query_result(exec: &QueryExecution, format: OutputFormat) -> Result<(), CliError> {
    match format {
        OutputFormat::Json => {
            let json_rows: Vec<Value> = exec
                .rows
                .iter()
                .map(|r| output::row_to_json_object(&exec.columns, r))
                .collect();
            let out = QueryJsonOut {
                columns: exec.columns.clone(),
                row_count: json_rows.len(),
                rows: json_rows,
                truncated: exec.truncated,
                elapsed_ms: exec.elapsed_ms,
            };
            output::print_json_ok(&out)
        }
        OutputFormat::Jsonl => {
            let json_rows: Vec<Value> = exec
                .rows
                .iter()
                .map(|r| output::row_to_json_object(&exec.columns, r))
                .collect();
            output::print_jsonl(&json_rows)
        }
        OutputFormat::Csv => {
            let csv = export_csv(&exec.rows, &exec.columns)
                .map_err(|e| CliError::query(format!("CSV encode failed: {e}")))?;
            print!("{csv}");
            Ok(())
        }
        OutputFormat::Table => {
            let str_rows: Vec<Vec<String>> = exec
                .rows
                .iter()
                .map(|r| {
                    r.cells
                        .iter()
                        .map(|c| match c {
                            CellValue::Null => "NULL".to_string(),
                            _ => c.to_display_string(),
                        })
                        .collect()
                })
                .collect();
            output::print_tabular(OutputFormat::Table, &exec.columns, &str_rows)
        }
    }
}
