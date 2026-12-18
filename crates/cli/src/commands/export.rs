//! `pgnative export` — export query results to CSV, JSON, or SQL INSERT files.

use std::path::Path;

use pgnative_results::export::{export_csv, export_json, export_sql_insert};
use serde::Serialize;

use crate::cli::{Cli, CliFormat, ExportArgs, ExportFileFormat, OutputFormat};
use crate::commands::query::{execute_query_bounded, resolve_sql};
use crate::connect;
use crate::error::CliError;
use crate::output;

#[derive(Debug, Serialize)]
struct ExportOut {
    path: String,
    format: String,
    row_count: usize,
    truncated: bool,
    elapsed_ms: u64,
}

pub async fn run(
    cli: &Cli,
    args: &ExportArgs,
    db_path: &Path,
    stdout_format: OutputFormat,
) -> Result<(), CliError> {
    let sql = resolve_sql(args.sql.as_deref(), args.file.as_deref(), args.stdin)?;
    let export_format = resolve_export_format(cli.format, &args.out)?;

    let target = connect::resolve_target(cli, db_path)?;
    let mut session = connect::connect_target(&target).await?;
    let exec = execute_query_bounded(
        &session,
        &sql,
        args.read_only,
        args.timeout_ms,
        args.max_rows,
    )
    .await;
    session.abort_driver();
    let exec = exec?;

    let (format_name, content) = match export_format {
        ExportFileFormat::Csv => (
            "csv",
            export_csv(&exec.rows, &exec.columns)
                .map_err(|e| CliError::query(format!("CSV export failed: {e}")))?,
        ),
        ExportFileFormat::Json => (
            "json",
            export_json(&exec.rows)
                .map_err(|e| CliError::query(format!("JSON export failed: {e}")))?,
        ),
        ExportFileFormat::SqlInsert => {
            let table = args
                .table
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("exported_rows");
            (
                "sql-insert",
                export_sql_insert(table, &exec.columns, &exec.rows)
                    .map_err(|e| CliError::query(format!("SQL INSERT export failed: {e}")))?,
            )
        }
    };

    if let Some(parent) = args.out.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                CliError::storage(format!(
                    "failed to create output directory '{}': {e}",
                    parent.display()
                ))
            })?;
        }
    }
    std::fs::write(&args.out, content).map_err(|e| {
        CliError::storage(format!(
            "failed to write export file '{}': {e}",
            args.out.display()
        ))
    })?;

    let out = ExportOut {
        path: args.out.display().to_string(),
        format: format_name.to_string(),
        row_count: exec.rows.len(),
        truncated: exec.truncated,
        elapsed_ms: exec.elapsed_ms,
    };

    match stdout_format {
        OutputFormat::Json => output::print_json_ok(&out),
        OutputFormat::Jsonl => output::print_jsonl(&[out]),
        OutputFormat::Csv | OutputFormat::Table => {
            let headers = vec![
                "path".into(),
                "format".into(),
                "row_count".into(),
                "truncated".into(),
                "elapsed_ms".into(),
            ];
            let rows = vec![vec![
                out.path,
                out.format,
                out.row_count.to_string(),
                out.truncated.to_string(),
                out.elapsed_ms.to_string(),
            ]];
            output::print_tabular(stdout_format, &headers, &rows)
        }
    }
}

/// Resolve the export file format from `--format` or infer from the `--out` file extension.
pub fn resolve_export_format(
    cli_format: Option<CliFormat>,
    out_path: &Path,
) -> Result<ExportFileFormat, CliError> {
    if let Some(fmt) = cli_format {
        return match fmt {
            CliFormat::Csv => Ok(ExportFileFormat::Csv),
            CliFormat::Json => Ok(ExportFileFormat::Json),
            CliFormat::SqlInsert => Ok(ExportFileFormat::SqlInsert),
            CliFormat::Jsonl | CliFormat::Table => Err(CliError::usage(
                "export --format must be one of: csv, json, sql-insert",
            )),
        };
    }

    match out_path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("csv") => Ok(ExportFileFormat::Csv),
        Some("json") => Ok(ExportFileFormat::Json),
        Some("sql") => Ok(ExportFileFormat::SqlInsert),
        _ => Err(CliError::usage(
            "export requires --format <csv|json|sql-insert> (or a .csv/.json/.sql output path)",
        )),
    }
}
