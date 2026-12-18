//! `pgnative history search` — FTS5 search over pgNative's local SQLite history DB.

use std::path::Path;

use serde::Serialize;

use crate::cli::{HistoryCommand, OutputFormat};
use crate::error::CliError;
use crate::output;
use crate::storage;

#[derive(Debug, Serialize)]
struct HistoryEntryOut {
    id: String,
    connection_id: String,
    query_text: String,
    executed_at: String,
    duration_ms: Option<u64>,
    rows_affected: Option<i64>,
    success: bool,
    error_code: Option<String>,
}

#[derive(Debug, Serialize)]
struct HistorySearchOut {
    entries: Vec<HistoryEntryOut>,
    count: usize,
}

pub fn run(action: &HistoryCommand, db_path: &Path, format: OutputFormat) -> Result<(), CliError> {
    match action {
        HistoryCommand::Search { query, limit } => {
            let conn = storage::open_db(db_path)?;
            let raw = storage::search_history(&conn, query.as_deref(), *limit)?;
            let entries: Vec<HistoryEntryOut> = raw
                .into_iter()
                .map(|e| HistoryEntryOut {
                    id: e.id.to_string(),
                    connection_id: e.connection_id,
                    query_text: e.query_text,
                    executed_at: e.executed_at.to_rfc3339(),
                    duration_ms: e.duration_ms,
                    rows_affected: e.rows_affected,
                    success: e.success,
                    error_code: e.error_code,
                })
                .collect();

            match format {
                OutputFormat::Json => output::print_json_ok(&HistorySearchOut {
                    count: entries.len(),
                    entries,
                }),
                OutputFormat::Jsonl => output::print_jsonl(&entries),
                OutputFormat::Csv | OutputFormat::Table => {
                    let headers = vec![
                        "executed_at".into(),
                        "success".into(),
                        "duration_ms".into(),
                        "rows_affected".into(),
                        "query_text".into(),
                    ];
                    let rows: Vec<Vec<String>> = entries
                        .iter()
                        .map(|e| {
                            vec![
                                e.executed_at.clone(),
                                e.success.to_string(),
                                e.duration_ms.map_or_else(String::new, |v| v.to_string()),
                                e.rows_affected.map_or_else(String::new, |v| v.to_string()),
                                e.query_text.clone(),
                            ]
                        })
                        .collect();
                    output::print_tabular(format, &headers, &rows)
                }
            }
        }
    }
}
