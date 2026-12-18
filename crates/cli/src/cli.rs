//! Command-line argument definitions for `pgnative`.

use std::io::IsTerminal;
use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

/// Lightweight, agent-friendly PostgreSQL CLI for pgNative.
#[derive(Debug, Parser)]
#[command(
    name = "pgnative",
    version,
    about = "Lightweight, agent-friendly PostgreSQL CLI",
    long_about = "Inspect PostgreSQL schemas, run bounded read-only or timeout-safe queries, preview tables, search history, manage saved connections, and export results."
)]
pub struct Cli {
    /// Saved connection name or UUID from pgNative's local SQLite store.
    #[arg(
        short = 'c',
        long = "connection",
        global = true,
        value_name = "NAME_OR_ID"
    )]
    pub connection: Option<String>,

    /// Direct PostgreSQL connection URL (falls back to `PGNATIVE_URL`, then `DATABASE_URL`).
    #[arg(
        long = "url",
        global = true,
        env = "PGNATIVE_URL",
        value_name = "POSTGRES_URL"
    )]
    pub url: Option<String>,

    /// Read the database password from this environment variable (never pass passwords on argv).
    #[arg(long = "password-env", global = true, value_name = "ENV_VAR")]
    pub password_env: Option<String>,

    /// Output format (defaults to json when --json is set or stdout is not a TTY; table on a TTY).
    /// For `export`, sets the exported file format (`csv`, `json`, `sql-insert`).
    #[arg(long = "format", global = true, value_enum)]
    pub format: Option<CliFormat>,

    /// Shorthand for `--format json` (structured JSON output on stdout and stderr).
    #[arg(long = "json", global = true)]
    pub json: bool,

    /// Override the local pgNative SQLite database path.
    #[arg(long = "db-path", global = true, value_name = "PATH")]
    pub db_path: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Command,
}

impl Cli {
    /// Resolve stdout output format for non-export commands (and status output for export).
    #[must_use]
    pub fn resolve_output_format(&self, is_export: bool) -> OutputFormat {
        if self.json {
            return OutputFormat::Json;
        }
        if !is_export {
            if let Some(fmt) = self.format {
                return match fmt {
                    CliFormat::Json | CliFormat::SqlInsert => OutputFormat::Json,
                    CliFormat::Jsonl => OutputFormat::Jsonl,
                    CliFormat::Csv => OutputFormat::Csv,
                    CliFormat::Table => OutputFormat::Table,
                };
            }
        }
        if std::io::stdout().is_terminal() {
            OutputFormat::Table
        } else {
            OutputFormat::Json
        }
    }

    /// Whether errors should be formatted as JSON on stderr.
    #[must_use]
    pub fn json_errors(&self) -> bool {
        self.json
            || matches!(self.format, Some(CliFormat::Json | CliFormat::Jsonl))
            || !std::io::stdout().is_terminal()
    }
}

/// Format values accepted by `--format`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliFormat {
    Json,
    Jsonl,
    Csv,
    Table,
    #[value(name = "sql-insert")]
    SqlInsert,
}

/// Stdout rendering format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Json,
    Jsonl,
    Csv,
    Table,
}

/// Export file format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFileFormat {
    Csv,
    Json,
    SqlInsert,
}

/// Top-level subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage saved connections and test connectivity.
    Connections {
        #[command(subcommand)]
        action: ConnectionsCommand,
    },
    /// Introspect database schemas, tables, columns, keys, and functions.
    Schema {
        #[command(subcommand)]
        action: SchemaCommand,
    },
    /// Execute a bounded, timeout-safe SQL query.
    Query(QueryArgs),
    /// Safe table browsing utilities.
    Table {
        #[command(subcommand)]
        action: TableCommand,
    },
    /// Search local pgNative SQL query history.
    History {
        #[command(subcommand)]
        action: HistoryCommand,
    },
    /// Export query results to CSV, JSON, or SQL INSERT statements.
    Export(ExportArgs),
}

/// `pgnative connections` subcommands.
#[derive(Debug, Subcommand)]
pub enum ConnectionsCommand {
    /// List saved connections (never includes passwords).
    List,
    /// Save a connection to local SQLite (password stored in OS keychain if supplied).
    Add(ConnectionAddArgs),
    /// Remove a saved connection by name or UUID from SQLite and OS keychain.
    Remove {
        /// Connection name or UUID.
        name_or_id: String,
    },
    /// Test connectivity and report PostgreSQL version and latency.
    Test,
}

/// Arguments for `pgnative connections add`.
#[derive(Debug, Args)]
pub struct ConnectionAddArgs {
    /// Display name for the saved connection.
    #[arg(long)]
    pub name: String,

    /// PostgreSQL hostname (required unless `--url` is passed).
    #[arg(long)]
    pub host: Option<String>,

    /// PostgreSQL database name (required unless `--url` is passed).
    #[arg(long = "db")]
    pub db: Option<String>,

    /// PostgreSQL port.
    #[arg(long, default_value_t = 5432)]
    pub port: u16,

    /// PostgreSQL username.
    #[arg(long = "user")]
    pub user: Option<String>,

    /// SSL mode (`disable`, `prefer`, `require`, `verify-ca`, `verify-full`).
    #[arg(long = "ssl-mode", default_value = "prefer")]
    pub ssl_mode: String,
}

/// Relation kind filter for `pgnative schema list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RelationKindFilter {
    Table,
    View,
    Mview,
    Foreign,
}

/// `pgnative schema` subcommands.
#[derive(Debug, Subcommand)]
pub enum SchemaCommand {
    /// List schemas and relations.
    List {
        /// Filter to a single schema name.
        #[arg(long)]
        schema: Option<String>,
        /// Filter by relation kind.
        #[arg(long, value_enum)]
        kind: Option<RelationKindFilter>,
    },
    /// Describe a table or view (`table` or `schema.table`).
    Describe {
        /// Table name (`table` or `schema.table`).
        table: String,
    },
    /// List database functions and procedures.
    Functions {
        /// Filter to a single schema name.
        #[arg(long)]
        schema: Option<String>,
    },
}

/// Arguments for `pgnative query`.
#[derive(Debug, Args)]
pub struct QueryArgs {
    /// SQL statement to execute, or `-` to read from stdin.
    pub sql: Option<String>,

    /// Read SQL from a file path.
    #[arg(short = 'f', long = "file", value_name = "PATH")]
    pub file: Option<PathBuf>,

    /// Read SQL from standard input.
    #[arg(long = "stdin")]
    pub stdin: bool,

    /// Execute inside `BEGIN TRANSACTION READ ONLY` and `ROLLBACK` on exit.
    #[arg(long = "read-only")]
    pub read_only: bool,

    /// Query timeout in milliseconds (cancels via PostgreSQL `CancelRequest`).
    #[arg(long = "timeout-ms", default_value_t = 30_000)]
    pub timeout_ms: u64,

    /// Maximum rows to buffer and return.
    #[arg(long = "max-rows", default_value_t = 1_000)]
    pub max_rows: usize,

    /// Do not record this query in pgNative's local SQLite history.
    #[arg(long = "no-history")]
    pub no_history: bool,
}

/// `pgnative table` subcommands.
#[derive(Debug, Subcommand)]
pub enum TableCommand {
    /// Preview rows from a table with safe identifier quoting (read-only by default).
    Preview(TablePreviewArgs),
}

/// Arguments for `pgnative table preview`.
#[derive(Debug, Args)]
pub struct TablePreviewArgs {
    /// Table name (`table` or `schema.table`).
    pub table: String,

    /// Maximum number of rows to preview.
    #[arg(long, default_value_t = 50)]
    pub limit: usize,

    /// Query timeout in milliseconds.
    #[arg(long = "timeout-ms", default_value_t = 30_000)]
    pub timeout_ms: u64,

    /// Do not record this preview query in local history.
    #[arg(long = "no-history")]
    pub no_history: bool,
}

/// `pgnative history` subcommands.
#[derive(Debug, Subcommand)]
pub enum HistoryCommand {
    /// Full-text search over local query history (returns recent queries when omitted).
    Search {
        /// Optional FTS5 search query.
        query: Option<String>,
        /// Maximum number of entries to return.
        #[arg(long, default_value_t = 20)]
        limit: usize,
    },
}

/// Arguments for `pgnative export`.
#[derive(Debug, Args)]
pub struct ExportArgs {
    /// SQL statement to execute, or `-` to read from stdin.
    pub sql: Option<String>,

    /// Read SQL from a file path.
    #[arg(short = 'f', long = "file", value_name = "PATH")]
    pub file: Option<PathBuf>,

    /// Read SQL from standard input.
    #[arg(long = "stdin")]
    pub stdin: bool,

    /// Output file path.
    #[arg(short = 'o', long = "out", value_name = "PATH")]
    pub out: PathBuf,

    /// Target table name for `sql-insert` format.
    #[arg(long = "table", value_name = "NAME")]
    pub table: Option<String>,

    /// Maximum number of rows to export.
    #[arg(long = "max-rows", default_value_t = 10_000)]
    pub max_rows: usize,

    /// Execute inside `BEGIN TRANSACTION READ ONLY` and `ROLLBACK` on exit.
    #[arg(long = "read-only")]
    pub read_only: bool,

    /// Query timeout in milliseconds.
    #[arg(long = "timeout-ms", default_value_t = 30_000)]
    pub timeout_ms: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_query_defaults_and_flags() {
        let cli = Cli::try_parse_from(["pgnative", "query", "SELECT 1"]).unwrap();
        let Command::Query(args) = &cli.command else {
            panic!("expected query command");
        };
        assert_eq!(args.sql.as_deref(), Some("SELECT 1"));
        assert!(!args.read_only);
        assert_eq!(args.max_rows, 1_000);
        assert_eq!(args.timeout_ms, 30_000);
        assert!(!args.no_history);

        let cli2 = Cli::try_parse_from([
            "pgnative",
            "--json",
            "-c",
            "prod",
            "query",
            "--read-only",
            "--max-rows",
            "250",
            "--timeout-ms",
            "5000",
            "--no-history",
            "SELECT * FROM users",
        ])
        .unwrap();
        assert!(cli2.json);
        assert_eq!(cli2.connection.as_deref(), Some("prod"));
        assert_eq!(cli2.resolve_output_format(false), OutputFormat::Json);
        let Command::Query(args2) = &cli2.command else {
            panic!("expected query command");
        };
        assert!(args2.read_only);
        assert_eq!(args2.max_rows, 250);
        assert_eq!(args2.timeout_ms, 5_000);
        assert!(args2.no_history);
    }

    #[test]
    fn resolves_explicit_formats() {
        for (raw, expected) in [
            ("json", OutputFormat::Json),
            ("jsonl", OutputFormat::Jsonl),
            ("csv", OutputFormat::Csv),
            ("table", OutputFormat::Table),
        ] {
            let cli =
                Cli::try_parse_from(["pgnative", "connections", "list", "--format", raw]).unwrap();
            assert_eq!(cli.resolve_output_format(false), expected);
        }
    }

    #[test]
    fn parses_table_preview_defaults() {
        let cli = Cli::try_parse_from(["pgnative", "table", "preview", "public.users"]).unwrap();
        let Command::Table {
            action: TableCommand::Preview(args),
        } = &cli.command
        else {
            panic!("expected table preview");
        };
        assert_eq!(args.table, "public.users");
        assert_eq!(args.limit, 50);
        assert_eq!(args.timeout_ms, 30_000);
    }

    #[test]
    fn parses_export_with_sql_insert_format() {
        let cli = Cli::try_parse_from([
            "pgnative",
            "--json",
            "export",
            "SELECT * FROM users",
            "--out",
            "/tmp/users.sql",
            "--format",
            "sql-insert",
            "--table",
            "users",
            "--read-only",
        ])
        .unwrap();
        assert_eq!(cli.format, Some(CliFormat::SqlInsert));
        assert_eq!(cli.resolve_output_format(true), OutputFormat::Json);
        let Command::Export(args) = &cli.command else {
            panic!("expected export");
        };
        assert_eq!(args.table.as_deref(), Some("users"));
        assert!(args.read_only);
    }

    #[test]
    fn never_accepts_plaintext_password_flag() {
        let res = Cli::try_parse_from(["pgnative", "--password", "secret", "connections", "list"]);
        assert!(res.is_err(), "--password must never be accepted on argv");
    }
}
