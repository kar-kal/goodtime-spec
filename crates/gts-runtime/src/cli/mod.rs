//! Command-line argument parsing and dispatch.

mod args;
mod checkpoint;
mod commands;
mod entrypoints;
mod run;
mod util;

use args::Cli;
use clap::Parser;
use run::dispatch as run_dispatch;

/// Failure returned by a CLI command with its process exit code.
#[derive(Debug)]
struct CliError {
    code: u8,
    message: String,
}

pub fn run() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run_dispatch(&cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            if !error.message.is_empty() {
                eprintln!("{}", error.message);
            }
            std::process::ExitCode::from(error.code)
        }
    }
}
