//! CLI shared state, error mapping and dispatch.

mod admin;
mod advise;
mod auto;
mod capabilities;
mod capture_cmds;
mod commands;
mod portability;
mod projects;
mod render;
mod templates;
mod workflows;

use std::io::IsTerminal;

use vaulta_core::config::Config;
use vaulta_core::errors::VaultaError;
use vaulta_core::paths::Paths;
use vaulta_core::service::Vaulta;
use vaulta_search::HybridSearch;
use vaulta_storage::SqliteStore;

use crate::args::{Cli, Command, ConfigCommand, InitArgs};

pub use render::Style;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Vaulta(#[from] VaultaError),
    #[error("{0}")]
    Safety(String),
    #[error("{0}")]
    Usage(String),
    #[error("{0}")]
    Message(String),
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{message}")]
    CommandFailed { code: i32, message: String },
}

pub type CliResult<T = ()> = std::result::Result<T, CliError>;

impl From<vaulta_security::SecurityError> for CliError {
    fn from(error: vaulta_security::SecurityError) -> Self {
        CliError::Vaulta(VaultaError::from(error))
    }
}

impl From<dialoguer::Error> for CliError {
    fn from(error: dialoguer::Error) -> Self {
        match error {
            dialoguer::Error::IO(io) if io.kind() == std::io::ErrorKind::Interrupted => {
                CliError::Cancelled
            }
            dialoguer::Error::IO(io) => CliError::Io(io),
        }
    }
}

impl CliError {
    pub fn code(&self) -> u8 {
        match self {
            CliError::Vaulta(error) => match error {
                VaultaError::NotFound { .. } | VaultaError::Ambiguous { .. } => 3,
                VaultaError::Conflict(_) => 4,
                VaultaError::Invalid(_) | VaultaError::Config(_) | VaultaError::Json(_) => 2,
                VaultaError::Security(_) => 6,
                VaultaError::Storage(_) | VaultaError::Io(_) => 7,
                VaultaError::ReadOnly => 7,
            },
            CliError::Usage(_) => 2,
            CliError::Safety(_) => 5,
            CliError::Message(_) => 1,
            CliError::Cancelled => 130,
            CliError::Io(_) | CliError::Json(_) => 7,
            CliError::CommandFailed { code, .. } => (*code).clamp(1, 255) as u8,
        }
    }

    pub fn hint(&self) -> Option<&'static str> {
        match self {
            CliError::Vaulta(VaultaError::NotFound { entity, .. }) => match *entity {
                "command" => Some("run `vaulta list` or `vaulta search <words>` to find the id"),
                "template" => Some("run `vaulta template list`"),
                "workflow" => Some("run `vaulta workflow list`"),
                "captured command" => Some("run `vaulta capture list`"),
                _ => None,
            },
            CliError::Vaulta(VaultaError::Ambiguous { .. }) => {
                Some("use a longer id prefix, or the full id from `vaulta list --json`")
            }
            CliError::Vaulta(VaultaError::Security(
                vaulta_security::SecurityError::WrongPassphrase,
            )) => Some("the passphrase is case-sensitive; the archive is unchanged"),
            CliError::Safety(_) => {
                Some("review the command, then re-run with --force if you accept the risk")
            }
            CliError::Cancelled => None,
            _ => None,
        }
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "error": {
                "code": self.error_code(),
                "message": self.to_string(),
                "hint": self.hint(),
            }
        })
    }

    pub fn error_code(&self) -> &'static str {
        match self {
            CliError::Vaulta(error) => error.code(),
            CliError::Safety(_) => "safety_refused",
            CliError::Usage(_) => "usage",
            CliError::Message(_) => "error",
            CliError::Cancelled => "cancelled",
            CliError::Io(_) => "io_error",
            CliError::Json(_) => "serialization_error",
            CliError::CommandFailed { .. } => "command_failed",
        }
    }
}

pub struct App {
    pub vaulta: Vaulta,
    pub json: bool,
    pub quiet: bool,
    pub style: Style,
}

impl App {
    pub fn open(json: bool, quiet: bool, no_color: bool) -> CliResult<Self> {
        let paths = Paths::resolve()?;
        paths.ensure()?;
        let config = Config::load(&paths.config_path)?;
        let store = SqliteStore::open(&paths.db_path)?;
        let search = HybridSearch::from_config(&config);
        let style = Style::new(
            !no_color
                && !json
                && std::env::var_os("NO_COLOR").is_none()
                && std::io::stdout().is_terminal(),
        );
        Ok(Self {
            vaulta: Vaulta::new(
                std::sync::Arc::new(store),
                std::sync::Arc::new(search),
                config,
                paths,
            ),
            json,
            quiet,
            style,
        })
    }

    pub fn interactive(&self) -> bool {
        !self.json && std::io::stdin().is_terminal() && std::io::stdout().is_terminal()
    }

    /// Decorative status line (suppressed by --quiet).
    pub fn say(&self, message: impl AsRef<str>) {
        if !self.quiet {
            println!("{}", message.as_ref());
        }
    }

    pub fn print_json<T: serde::Serialize>(&self, value: &T) -> CliResult<()> {
        println!("{}", serde_json::to_string_pretty(value)?);
        Ok(())
    }
}

pub fn run(cli: Cli) -> CliResult<()> {
    // These must work even when the configuration/database is unavailable.
    match &cli.command {
        Some(Command::Capabilities) => return capabilities::print(),
        Some(Command::Config {
            command: ConfigCommand::Path,
        }) => return admin::print_config_path(),
        Some(Command::Config {
            command: ConfigCommand::Init(args),
        }) => return admin::config_init(args.force),
        Some(Command::Init(InitArgs { print: true, .. })) => {
            return admin::init_print(cli.command.as_ref().expect("init command"));
        }
        _ => {}
    }

    let app = App::open(cli.json, cli.quiet, cli.no_color)?;
    let Some(command) = cli.command else {
        let vaulta = std::sync::Arc::new(app.vaulta);
        return vaulta_tui::run(vaulta).map_err(CliError::Vaulta);
    };

    match command {
        Command::Add(args) => commands::add(&app, args),
        Command::Show(args) => commands::show(&app, args),
        Command::Edit(args) => commands::edit(&app, args),
        Command::Delete(args) => commands::delete(&app, args),
        Command::List(args) => commands::list(&app, args),
        Command::Favorite(args) => commands::favorite(&app, args, true),
        Command::Unfavorite(args) => commands::favorite(&app, args, false),
        Command::Copy(args) => commands::copy(&app, args),
        Command::Run(args) => commands::run(&app, args),
        Command::Search(args) => commands::search(&app, args),
        Command::Auto(args) => auto::run(&app, args),
        Command::Advise(args) => advise::run(&app, args),
        Command::Recent(args) => commands::recent(&app, args),
        Command::Suggest(args) => commands::suggest(&app, args),
        Command::Stale(args) => commands::stale(&app, args),
        Command::Stats => commands::stats(&app),
        Command::History(args) => commands::history(&app, args),
        Command::Template { command } => templates::dispatch(&app, command),
        Command::Workflow { command } => workflows::dispatch(&app, command),
        Command::Project { command } => projects::dispatch(&app, command),
        Command::Capture { command } => capture_cmds::dispatch(&app, command),
        Command::Init(args) => admin::init(&app, args),
        Command::Config { command } => admin::config(&app, command),
        Command::Doctor(args) => admin::doctor(&app, args),
        Command::Export(args) => portability::export(&app, args),
        Command::Import(args) => portability::import(&app, args),
        Command::Sync { command } => portability::sync(&app, command),
        Command::Backup(args) => portability::backup(&app, args),
        Command::Capabilities => capabilities::print(),
    }
}

pub(crate) fn parse_shell(value: &str) -> CliResult<vaulta_core::models::Shell> {
    value
        .parse()
        .map_err(|error: VaultaError| CliError::Usage(error.to_string()))
}

pub(crate) fn parse_risk(value: &str) -> CliResult<vaulta_core::models::Risk> {
    value
        .parse()
        .map_err(|error: VaultaError| CliError::Usage(error.to_string()))
}

pub(crate) fn parse_sort(value: &str) -> CliResult<vaulta_core::search::SortBy> {
    vaulta_core::search::SortBy::parse(value).ok_or_else(|| {
        CliError::Usage(format!(
            "unknown sort `{value}` (relevance, recent, frequency, created)"
        ))
    })
}
