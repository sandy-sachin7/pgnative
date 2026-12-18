//! `pgnative table preview` — safe, identifier-quoted read-only table preview.

use std::path::Path;

use crate::cli::{Cli, OutputFormat, TableCommand};
use crate::commands::query;
use crate::error::CliError;

pub async fn run(
    cli: &Cli,
    action: &TableCommand,
    db_path: &Path,
    format: OutputFormat,
) -> Result<(), CliError> {
    match action {
        TableCommand::Preview(args) => {
            let sql = build_preview_sql(&args.table, args.limit)?;
            query::run_sql(
                cli,
                &sql,
                true,
                args.timeout_ms,
                args.limit,
                args.no_history,
                db_path,
                format,
            )
            .await
        }
    }
}

/// Split a `table` or `schema.table` reference (with optional surrounding double quotes).
pub fn parse_table_identifier(raw: &str) -> Result<(Option<String>, String), CliError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage("table name cannot be empty"));
    }

    let parts = split_dot_respecting_quotes(trimmed)?;
    match parts.as_slice() {
        [table] => {
            let t = unquote_ident(table)?;
            Ok((None, t))
        }
        [schema, table] => {
            let s = unquote_ident(schema)?;
            let t = unquote_ident(table)?;
            Ok((Some(s), t))
        }
        _ => Err(CliError::usage(format!(
            "invalid table identifier '{raw}': expected `table` or `schema.table`"
        ))),
    }
}

/// Quote a PostgreSQL identifier safely by doubling embedded double quotes.
#[must_use]
pub fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

/// Build a safe, identifier-quoted `SELECT * FROM "schema"."table" LIMIT N` preview query.
pub fn build_preview_sql(raw_table: &str, limit: usize) -> Result<String, CliError> {
    let (schema, table) = parse_table_identifier(raw_table)?;
    let qualified = match schema {
        Some(s) => format!("{}.{}", quote_ident(&s), quote_ident(&table)),
        None => quote_ident(&table),
    };
    Ok(format!("SELECT * FROM {qualified} LIMIT {limit}"))
}

fn split_dot_respecting_quotes(input: &str) -> Result<Vec<String>, CliError> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            '"' => {
                current.push(c);
                if in_quotes && chars.peek() == Some(&'"') {
                    if let Some(next_q) = chars.next() {
                        current.push(next_q);
                    }
                } else {
                    in_quotes = !in_quotes;
                }
            }
            '.' if !in_quotes => {
                parts.push(std::mem::take(&mut current));
            }
            _ => current.push(c),
        }
    }

    if in_quotes {
        return Err(CliError::usage(format!(
            "unclosed double quote in identifier '{input}'"
        )));
    }
    parts.push(current);
    Ok(parts)
}

fn unquote_ident(part: &str) -> Result<String, CliError> {
    let trimmed = part.trim();
    if trimmed.is_empty() {
        return Err(CliError::usage("empty identifier segment"));
    }
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        if inner.is_empty() {
            return Err(CliError::usage("empty quoted identifier"));
        }
        return Ok(inner.replace("\"\"", "\""));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unqualified_and_qualified_table_names() {
        assert_eq!(
            parse_table_identifier("users").unwrap(),
            (None, "users".to_string())
        );
        assert_eq!(
            parse_table_identifier("public.users").unwrap(),
            (Some("public".to_string()), "users".to_string())
        );
        assert_eq!(
            parse_table_identifier("\"my.schema\".\"my\"\"table\"").unwrap(),
            (Some("my.schema".to_string()), "my\"table".to_string())
        );
    }

    #[test]
    fn rejects_invalid_table_identifiers() {
        assert!(parse_table_identifier("").is_err());
        assert!(parse_table_identifier("a.b.c").is_err());
        assert!(parse_table_identifier("public.").is_err());
        assert!(parse_table_identifier("\"unclosed").is_err());
    }

    #[test]
    fn builds_safely_quoted_preview_sql() {
        assert_eq!(
            build_preview_sql("users", 50).unwrap(),
            "SELECT * FROM \"users\" LIMIT 50"
        );
        assert_eq!(
            build_preview_sql("analytics.daily_events", 10).unwrap(),
            "SELECT * FROM \"analytics\".\"daily_events\" LIMIT 10"
        );
        assert_eq!(
            build_preview_sql("\"weird\"\"schema\".\"a; DROP TABLE x; --\"", 5).unwrap(),
            "SELECT * FROM \"weird\"\"schema\".\"a; DROP TABLE x; --\" LIMIT 5"
        );
    }
}
