//! `pgnative` — lightweight, agent-friendly PostgreSQL CLI.

mod cli;
mod commands;
mod connect;
mod error;
mod output;
mod storage;

use std::io::IsTerminal;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Cli, CliFormat, Command};
use crate::error::CliError;

#[tokio::main]
async fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(parsed) => parsed,
        Err(err) => {
            use clap::error::ErrorKind;
            match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                    let _ = err.print();
                    return ExitCode::SUCCESS;
                }
                _ => {
                    let want_json =
                        std::env::args().any(|a| a == "--json") || !std::io::stdout().is_terminal();
                    let cli_err = CliError::usage(err.to_string().trim().to_string());
                    output::print_error(&cli_err, want_json);
                    return cli_err.exit_code();
                }
            }
        }
    };

    let json_errors = cli.json_errors();
    match dispatch(&cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            output::print_error(&err, json_errors);
            err.exit_code()
        }
    }
}

async fn dispatch(cli: &Cli) -> Result<(), CliError> {
    let is_export = matches!(cli.command, Command::Export(_));
    if !is_export && cli.format == Some(CliFormat::SqlInsert) {
        return Err(CliError::usage(
            "--format sql-insert is only supported with the `export` subcommand",
        ));
    }

    let format = cli.resolve_output_format(is_export);
    let db_path = storage::resolve_db_path(cli.db_path.as_deref());

    match &cli.command {
        Command::Connections { action } => {
            commands::connections::run(cli, action, &db_path, format).await
        }
        Command::Schema { action } => commands::schema::run(cli, action, &db_path, format).await,
        Command::Query(args) => commands::query::run(cli, args, &db_path, format).await,
        Command::Table { action } => commands::table::run(cli, action, &db_path, format).await,
        Command::History { action } => commands::history::run(action, &db_path, format),
        Command::Export(args) => commands::export::run(cli, args, &db_path, format).await,
    }
}
