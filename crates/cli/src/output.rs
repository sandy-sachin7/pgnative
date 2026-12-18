//! Output formatters for `json`, `jsonl`, `csv`, and human-readable `table`.

use std::io::Write;

use pgnative_results::value::{CellValue, Row};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::cli::OutputFormat;
use crate::error::CliError;

/// Convert a [`CellValue`] into a typed JSON value (preserving null, bool, numbers, JSON/JSONB).
#[must_use]
pub fn cell_to_json(cell: &CellValue) -> Value {
    match cell {
        CellValue::Null => Value::Null,
        CellValue::Bool(b) => Value::Bool(*b),
        CellValue::SmallInt(v) => Value::from(*v),
        CellValue::Int(v) => Value::from(*v),
        CellValue::BigInt(v) => Value::from(*v),
        CellValue::Float(v) => serde_json::Number::from_f64(f64::from(*v))
            .map_or_else(|| Value::String(v.to_string()), Value::Number),
        CellValue::Double(v) => serde_json::Number::from_f64(*v)
            .map_or_else(|| Value::String(v.to_string()), Value::Number),
        CellValue::Json(b) | CellValue::Jsonb(b) => {
            let s = String::from_utf8_lossy(b);
            serde_json::from_str(&s).unwrap_or_else(|_| Value::String(s.into_owned()))
        }
        _ => Value::String(cell.to_display_string()),
    }
}

/// Convert a [`Row`] + column names into a JSON object (`{col: value}`).
#[must_use]
pub fn row_to_json_object(columns: &[String], row: &Row) -> Value {
    let mut map = Map::with_capacity(columns.len());
    for (idx, cell) in row.cells.iter().enumerate() {
        let key = columns
            .get(idx)
            .cloned()
            .unwrap_or_else(|| format!("col_{idx}"));
        map.insert(key, cell_to_json(cell));
    }
    Value::Object(map)
}

/// Print a structured `{"ok": true, ...}` JSON object to stdout.
pub fn print_json_ok<T: Serialize>(payload: &T) -> Result<(), CliError> {
    let mut value = serde_json::to_value(payload)
        .map_err(|e| CliError::query(format!("failed to serialize output: {e}")))?;
    let wrapped = match value {
        Value::Object(ref mut map) => {
            let mut out = Map::with_capacity(map.len() + 1);
            out.insert("ok".to_string(), Value::Bool(true));
            for (k, v) in std::mem::take(map) {
                out.insert(k, v);
            }
            Value::Object(out)
        }
        other => {
            let mut out = Map::new();
            out.insert("ok".to_string(), Value::Bool(true));
            out.insert("data".to_string(), other);
            Value::Object(out)
        }
    };
    let line = serde_json::to_string_pretty(&wrapped)
        .map_err(|e| CliError::query(format!("failed to format JSON: {e}")))?;
    println!("{line}");
    Ok(())
}

/// Print a list of serializable items as JSON Lines (one compact JSON object per line).
pub fn print_jsonl<T: Serialize>(items: &[T]) -> Result<(), CliError> {
    let mut stdout = std::io::stdout().lock();
    for item in items {
        let line = serde_json::to_string(item)
            .map_err(|e| CliError::query(format!("failed to serialize JSONL row: {e}")))?;
        writeln!(stdout, "{line}")
            .map_err(|e| CliError::query(format!("stdout write failed: {e}")))?;
    }
    Ok(())
}

/// Print a structured error to stderr (JSON or plain text).
pub fn print_error(err: &CliError, json_mode: bool) {
    if json_mode {
        let payload = serde_json::json!({
            "ok": false,
            "error": {
                "code": err.code,
                "message": err.message,
            }
        });
        eprintln!("{payload}");
    } else {
        eprintln!("error: {}", err.message);
    }
}

/// Format a simple aligned ASCII table from headers and string rows.
#[must_use]
pub fn render_table(headers: &[String], rows: &[Vec<String>]) -> String {
    if headers.is_empty() {
        return String::new();
    }
    let mut widths: Vec<usize> = headers.iter().map(|h| h.chars().count()).collect();
    for row in rows {
        for (i, cell) in row.iter().enumerate() {
            if let Some(w) = widths.get_mut(i) {
                let single_line_len = sanitize_table_cell(cell).chars().count();
                if single_line_len > *w {
                    *w = single_line_len.min(80);
                }
            }
        }
    }

    let mut out = String::new();
    write_table_row(&mut out, headers, &widths);
    let sep: Vec<String> = widths.iter().map(|&w| "-".repeat(w.max(1))).collect();
    out.push_str(&sep.join("-+-"));
    out.push('\n');
    for row in rows {
        let clean: Vec<String> = (0..headers.len())
            .map(|i| {
                row.get(i)
                    .map_or_default(|c| truncate_chars(&sanitize_table_cell(c), widths[i]))
            })
            .collect();
        write_table_row(&mut out, &clean, &widths);
    }
    out
}

fn sanitize_table_cell(s: &str) -> String {
    s.replace('\r', "").replace('\n', "\\n")
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        return s.to_string();
    }
    if max_chars <= 1 {
        return "…".to_string();
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn write_table_row(out: &mut String, cells: &[String], widths: &[usize]) {
    for (i, width) in widths.iter().enumerate() {
        if i > 0 {
            out.push_str(" | ");
        }
        let cell = cells.get(i).map_or("", String::as_str);
        out.push_str(cell);
        let len = cell.chars().count();
        if len < *width {
            for _ in 0..(*width - len) {
                out.push(' ');
            }
        }
    }
    out.push('\n');
}

/// Format string rows as RFC 4180 CSV.
#[must_use]
pub fn render_csv_strings(headers: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::new();
    push_csv_record(&mut out, headers);
    for row in rows {
        push_csv_record(&mut out, row);
    }
    out
}

fn push_csv_record(out: &mut String, fields: &[String]) {
    for (i, field) in fields.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        if field.contains([',', '"', '\n', '\r']) {
            out.push('"');
            out.push_str(&field.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(field);
        }
    }
    out.push('\n');
}

/// Render tabular data for `csv` / `table` formats.
pub fn print_tabular(
    format: OutputFormat,
    headers: &[String],
    rows: &[Vec<String>],
) -> Result<(), CliError> {
    match format {
        OutputFormat::Csv => {
            print!("{}", render_csv_strings(headers, rows));
            Ok(())
        }
        OutputFormat::Table => {
            print!("{}", render_table(headers, rows));
            Ok(())
        }
        OutputFormat::Json | OutputFormat::Jsonl => Err(CliError::usage(
            "internal error: print_tabular called for JSON format",
        )),
    }
}
