//! Vaulta CLI entry point.

mod args;
mod cli;

use std::process::ExitCode;

use clap::Parser;

use crate::args::Cli;

fn main() -> ExitCode {
    let cli = Cli::parse();
    init_tracing();
    let json = cli.json;
    match cli::run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            if json {
                eprintln!(
                    "{}",
                    serde_json::to_string_pretty(&error.json())
                        .unwrap_or_else(|_| "{\"error\":{\"code\":\"error\"}}".into())
                );
            } else {
                eprintln!("vaulta: {error}");
                if let Some(hint) = error.hint() {
                    eprintln!("  hint: {hint}");
                }
            }
            ExitCode::from(error.code())
        }
    }
}

fn init_tracing() {
    if std::env::var_os("VAULTA_LOG").is_none() {
        return;
    }
    let filter = tracing_subscriber::EnvFilter::from_env("VAULTA_LOG");
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .try_init();
}
