//! CLI error types, exit codes, and secret-safe message sanitization.

use std::process::ExitCode;

use serde::Serialize;
use thiserror::Error;

/// Machine-readable error category for JSON stderr output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ErrorCode {
    Connection,
    Query,
    Timeout,
    Usage,
    Storage,
}

impl ErrorCode {
    /// Process exit code matching the CLI contract:
    /// `0` success, `1` query, `2` usage/storage, `3` connection, `4` timeout.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Query => 1,
            Self::Usage | Self::Storage => 2,
            Self::Connection => 3,
            Self::Timeout => 4,
        }
    }
}

/// Structured CLI error with sanitized message and deterministic exit code.
#[derive(Debug, Error)]
#[error("{message}")]
pub struct CliError {
    pub code: ErrorCode,
    pub message: String,
}

impl CliError {
    #[must_use]
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: sanitize_message(&message.into()),
        }
    }

    #[must_use]
    pub fn usage(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Usage, message)
    }

    #[must_use]
    pub fn storage(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Storage, message)
    }

    #[must_use]
    pub fn connection(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Connection, message)
    }

    #[must_use]
    pub fn query(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Query, message)
    }

    #[must_use]
    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Timeout, message)
    }

    pub fn exit_code(&self) -> ExitCode {
        ExitCode::from(self.code.exit_code())
    }
}

/// Sanitize any PostgreSQL URLs or `password=...` fragments embedded in a message.
#[must_use]
pub fn sanitize_message(raw: &str) -> String {
    let mut result = String::with_capacity(raw.len());
    let mut rest = raw;

    while let Some(pos) = find_pg_scheme(rest) {
        result.push_str(&pgnative_db::connection::sanitize_url(&rest[..pos]));
        let after = &rest[pos..];
        let end = after
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '}' | '"' | '\'' | ','))
            .unwrap_or(after.len());
        let url_slice = &after[..end];
        result.push_str(&pgnative_db::connection::sanitize_url(url_slice));
        rest = &after[end..];
    }

    result.push_str(&pgnative_db::connection::sanitize_url(rest));
    result
}

fn find_pg_scheme(s: &str) -> Option<usize> {
    let lower = s.to_ascii_lowercase();
    let p1 = lower.find("postgres://");
    let p2 = lower.find("postgresql://");
    match (p1, p2) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exit_codes_match_contract() {
        assert_eq!(ErrorCode::Query.exit_code(), 1);
        assert_eq!(ErrorCode::Usage.exit_code(), 2);
        assert_eq!(ErrorCode::Storage.exit_code(), 2);
        assert_eq!(ErrorCode::Connection.exit_code(), 3);
        assert_eq!(ErrorCode::Timeout.exit_code(), 4);
    }

    #[test]
    fn sanitize_message_redacts_embedded_urls_and_params() {
        let msg = "connect failed for postgres://alice:super-secret@db.internal:5432/prod?sslmode=require (refused)";
        let clean = sanitize_message(msg);
        assert!(!clean.contains("super-secret"), "leaked password: {clean}");
        assert!(clean.contains("***"), "expected redaction marker: {clean}");
        assert!(clean.contains("db.internal"));

        let kv = "bad config password=topsecret host=localhost";
        let clean_kv = sanitize_message(kv);
        assert!(
            !clean_kv.contains("topsecret"),
            "leaked kv password: {clean_kv}"
        );
    }
}
