//! Command-line surface. Every command has a human default and a `--json` form.

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "vaulta",
    version,
    about = "Your personal command knowledge base",
    long_about = "Vaulta captures, organizes, searches, explains and safely reuses commands and \
                  terminal workflows. Everything is stored locally in SQLite.",
    propagate_version = true,
    disable_help_subcommand = true,
    after_help = "Exit codes: 0 ok, 1 error, 2 usage, 3 not found, 4 conflict, 5 safety refusal, 6 security, 7 storage"
)]
pub struct Cli {
    /// Machine-readable JSON on stdout.
    #[arg(long, global = true)]
    pub json: bool,

    /// Suppress decorative output; results only.
    #[arg(long, global = true)]
    pub quiet: bool,

    /// Disable ANSI colors.
    #[arg(long = "no-color", global = true)]
    pub no_color: bool,

    /// Open the terminal UI when no command is given.
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Save a command (interactive when no command text is given).
    Add(AddArgs),
    /// Show one command in detail.
    Show(ShowArgs),
    /// Edit a command.
    Edit(EditArgs),
    /// Delete a command.
    Delete(DeleteArgs),
    /// List saved commands.
    List(ListArgs),
    /// Mark a command as a favorite.
    Favorite(IdArgs),
    /// Remove the favorite mark.
    Unfavorite(IdArgs),
    /// Copy a command to the clipboard.
    Copy(IdArgs),
    /// Run a command after showing its risk and asking for confirmation.
    Run(RunArgs),
    /// Hybrid search: exact, full-text, fuzzy, intent.
    Search(SearchArgs),
    /// Auto-detect the current project, save its commands, and optionally import shell history.
    Auto(AutoArgs),
    /// Build one compact read-only context bundle for a task.
    Advise(AdviseArgs),
    /// Recently used commands.
    Recent(RecentArgs),
    /// Non-intrusive suggestions for the current project.
    Suggest(SuggestArgs),
    /// Commands that have not been used recently.
    Stale(StaleArgs),
    /// Usage statistics.
    Stats,
    /// Manage reusable templates.
    Template {
        #[command(subcommand)]
        command: TemplateCommand,
    },
    /// Manage multi-step workflows.
    Workflow {
        #[command(subcommand)]
        command: WorkflowCommand,
    },
    /// Manage projects.
    Project {
        #[command(subcommand)]
        command: ProjectCommand,
    },
    /// Opt-in shell history capture.
    Capture {
        #[command(subcommand)]
        command: CaptureCommand,
    },
    /// Install or remove shell integration.
    Init(InitArgs),
    /// Inspect and edit configuration.
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Diagnose installation health.
    Doctor(DoctorArgs),
    /// Export the knowledge base.
    Export(ExportArgs),
    /// Import an archive (merge; never replaces local data wholesale).
    Import(ImportArgs),
    /// Encrypted, provider-independent synchronization.
    Sync {
        #[command(subcommand)]
        command: SyncCommand,
    },
    /// Copy the database to a backup file.
    Backup(BackupArgs),
    /// List search history.
    History(HistoryArgs),
    /// Emit a machine-readable capability manifest for agents.
    Capabilities,
}

#[derive(Debug, Args)]
pub struct AddArgs {
    /// Command text. Omit to be prompted.
    pub command: Option<String>,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub explanation: Option<String>,
    #[arg(long)]
    pub category: Option<String>,
    /// Comma-separated tags.
    #[arg(long, value_delimiter = ',')]
    pub tags: Vec<String>,
    /// Comma-separated technologies.
    #[arg(long = "tech", value_delimiter = ',')]
    pub technologies: Vec<String>,
    /// Comma-separated projects.
    #[arg(long, value_delimiter = ',')]
    pub project: Vec<String>,
    #[arg(long)]
    pub shell: Option<String>,
    #[arg(long)]
    pub cwd: Option<String>,
    /// KEY=VALUE environment requirement (repeatable).
    #[arg(long = "env")]
    pub env: Vec<String>,
    #[arg(long)]
    pub example: Option<String>,
    #[arg(long)]
    pub notes: Option<String>,
    /// informational | normal | elevated | destructive | unknown
    #[arg(long)]
    pub risk: Option<String>,
    /// Do not ask optional questions.
    #[arg(long)]
    pub no_prompt: bool,
}

#[derive(Debug, Args)]
pub struct ShowArgs {
    pub id: String,
    /// Include related commands and usage history.
    #[arg(long)]
    pub related: bool,
}

#[derive(Debug, Args)]
pub struct EditArgs {
    pub id: String,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub command: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub explanation: Option<String>,
    #[arg(long)]
    pub category: Option<String>,
    #[arg(long = "tags", value_delimiter = ',')]
    pub tags: Option<Vec<String>>,
    #[arg(long = "tech", value_delimiter = ',')]
    pub technologies: Option<Vec<String>>,
    #[arg(long = "project", value_delimiter = ',')]
    pub projects: Option<Vec<String>>,
    #[arg(long)]
    pub shell: Option<String>,
    #[arg(long)]
    pub cwd: Option<String>,
    #[arg(long)]
    pub example: Option<String>,
    #[arg(long)]
    pub notes: Option<String>,
    /// Interactive edit (prompts for every field).
    #[arg(long)]
    pub interactive: bool,
}

#[derive(Debug, Args)]
pub struct DeleteArgs {
    pub id: String,
    /// Do not ask for confirmation.
    #[arg(long, short = 'y')]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct IdArgs {
    pub id: String,
}

#[derive(Debug, Args)]
pub struct ListArgs {
    #[arg(long)]
    pub project: Option<String>,
    #[arg(long = "tech")]
    pub technology: Option<String>,
    #[arg(long)]
    pub tag: Option<String>,
    #[arg(long)]
    pub shell: Option<String>,
    #[arg(long)]
    pub category: Option<String>,
    /// Only favorites.
    #[arg(long, short = 'f')]
    pub favorite: bool,
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct RunArgs {
    pub id: String,
    /// Skip the confirmation prompt. Elevated, destructive and unknown
    /// commands additionally require --force.
    #[arg(long, short = 'y')]
    pub yes: bool,
    /// Allow running elevated/destructive/unknown commands non-interactively.
    #[arg(long)]
    pub force: bool,
    /// Show what would run without executing.
    #[arg(long)]
    pub dry_run: bool,
    #[arg(long)]
    pub shell: Option<String>,
}

#[derive(Debug, Args)]
pub struct SearchArgs {
    /// Natural-language or keyword query.
    pub query: Vec<String>,
    #[arg(long)]
    pub project: Option<String>,
    #[arg(long = "tech")]
    pub technology: Option<String>,
    #[arg(long)]
    pub tag: Option<String>,
    #[arg(long)]
    pub shell: Option<String>,
    #[arg(long, short = 'f')]
    pub favorite: bool,
    /// relevance | recent | frequency | created
    #[arg(long, default_value = "relevance")]
    pub sort: String,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Show why each result ranked where it did.
    #[arg(long)]
    pub explain: bool,
}

#[derive(Debug, Args)]
pub struct AdviseArgs {
    /// Task description (natural language). Quote it.
    pub task: Vec<String>,
    #[arg(long)]
    pub project: Option<String>,
    #[arg(long = "tech")]
    pub technology: Option<String>,
    /// Directory to auto-detect project/commands from (defaults to current directory).
    #[arg(long)]
    pub dir: Option<String>,
    /// Approximate token budget for the JSON bundle.
    #[arg(long, default_value_t = vaulta_core::advise::DEFAULT_BUDGET)]
    pub budget: usize,
    /// Maximum matching commands.
    #[arg(long, default_value_t = vaulta_core::advise::DEFAULT_LIMIT)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct AutoArgs {
    /// Directory to inspect (defaults to current directory).
    #[arg(long)]
    pub dir: Option<String>,
    /// Preview everything Vaulta detects without saving anything.
    #[arg(long)]
    pub dry_run: bool,
    /// Register/update the project without saving detected commands.
    #[arg(long)]
    pub no_save: bool,
    /// Also import existing shell history (read-only, redacted, filtered).
    #[arg(long)]
    pub history: bool,
    /// Also auto-promote frequent safe (normal/informational, non-redacted) history commands.
    #[arg(long)]
    pub promote_history: bool,
    /// Minimum repeat count required to auto-promote a history entry.
    #[arg(long, default_value_t = 2)]
    pub min_count: usize,
    /// Maximum deduplicated history entries to consider.
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct RecentArgs {
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct SuggestArgs {
    /// Directory to auto-detect project/commands from (defaults to current directory).
    #[arg(long)]
    pub dir: Option<String>,
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct StaleArgs {
    /// Unused for at least this many days.
    #[arg(long, default_value_t = 180)]
    pub days: i64,
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
}

#[derive(Debug, Subcommand)]
pub enum TemplateCommand {
    /// List templates.
    List(TemplateListArgs),
    /// Create a template.
    Add(TemplateAddArgs),
    /// Show a template and its variables.
    Show(IdArgs),
    /// Prompt for variables and resolve the command.
    Use(TemplateUseArgs),
    /// Edit a template.
    Edit(TemplateEditArgs),
    /// Delete a template.
    Delete(DeleteArgs),
    /// Duplicate a template.
    Clone(TemplateCloneArgs),
}

#[derive(Debug, Args)]
pub struct TemplateListArgs {
    #[arg(long)]
    pub tag: Option<String>,
}

#[derive(Debug, Args)]
pub struct TemplateAddArgs {
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub content: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub category: Option<String>,
    #[arg(long)]
    pub shell: Option<String>,
    /// NAME[:kind][=default] (repeatable). Inferred when omitted.
    #[arg(long = "variable", short = 'v')]
    pub variables: Vec<String>,
    #[arg(long = "tags", value_delimiter = ',')]
    pub tags: Vec<String>,
    #[arg(long = "tech", value_delimiter = ',')]
    pub technologies: Vec<String>,
    #[arg(long)]
    pub no_prompt: bool,
}

#[derive(Debug, Args)]
pub struct TemplateUseArgs {
    pub id: String,
    /// NAME=VALUE (repeatable).
    #[arg(long = "value", short = 's')]
    pub values: Vec<String>,
    /// Resolve only; do not offer run/copy afterwards.
    #[arg(long)]
    pub print: bool,
    /// Run the resolved command without offering copy.
    #[arg(long, short = 'r')]
    pub run: bool,
    #[arg(long, short = 'y')]
    pub yes: bool,
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct TemplateEditArgs {
    pub id: String,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub content: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub category: Option<String>,
    #[arg(long)]
    pub shell: Option<String>,
    #[arg(long = "variable", short = 'v')]
    pub variables: Vec<String>,
    #[arg(long = "tags", value_delimiter = ',')]
    pub tags: Option<Vec<String>>,
    #[arg(long = "tech", value_delimiter = ',')]
    pub technologies: Option<Vec<String>>,
}

#[derive(Debug, Args)]
pub struct TemplateCloneArgs {
    pub id: String,
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum WorkflowCommand {
    List,
    Add(WorkflowAddArgs),
    Show(WorkflowShowArgs),
    Run(WorkflowRunArgs),
    Edit(WorkflowEditArgs),
    Delete(DeleteArgs),
    /// List recorded runs.
    Runs(WorkflowRunsArgs),
}

#[derive(Debug, Args)]
pub struct WorkflowAddArgs {
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub continue_on_error: bool,
    /// NAME::COMMAND (repeatable). Interactive when omitted.
    #[arg(long = "step")]
    pub steps: Vec<String>,
    #[arg(long)]
    pub no_prompt: bool,
}

#[derive(Debug, Args)]
pub struct WorkflowShowArgs {
    pub id: String,
    /// Include the most recent run.
    #[arg(long)]
    pub last_run: bool,
}

#[derive(Debug, Args)]
pub struct WorkflowRunArgs {
    pub id: String,
    #[arg(long, short = 'y')]
    pub yes: bool,
    #[arg(long)]
    pub force: bool,
    #[arg(long)]
    pub dry_run: bool,
    /// Do not ask between steps.
    #[arg(long)]
    pub no_confirm: bool,
}

#[derive(Debug, Args)]
pub struct WorkflowEditArgs {
    pub id: String,
    #[arg(long)]
    pub name: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub continue_on_error: Option<bool>,
    /// Replace all steps: NAME::COMMAND (repeatable).
    #[arg(long = "step")]
    pub steps: Vec<String>,
}

#[derive(Debug, Args)]
pub struct WorkflowRunsArgs {
    #[arg(long)]
    pub workflow: Option<String>,
    #[arg(long, default_value_t = 10)]
    pub limit: usize,
}

#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    List(ProjectListArgs),
    Add(ProjectAddArgs),
    Show(IdArgs),
    Use(ProjectUseArgs),
    Current,
    Delete(DeleteArgs),
}

#[derive(Debug, Args)]
pub struct ProjectListArgs {}

#[derive(Debug, Args)]
pub struct ProjectAddArgs {
    pub name: String,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub dir: Option<String>,
    #[arg(long = "tech", value_delimiter = ',')]
    pub technologies: Vec<String>,
    #[arg(long = "tags", value_delimiter = ',')]
    pub tags: Vec<String>,
}

#[derive(Debug, Args)]
pub struct ProjectUseArgs {
    /// Project name; omit or pass `none` to clear.
    pub name: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum CaptureCommand {
    /// Turn capture on (installs no hooks; run `vaulta init`).
    Enable,
    /// Turn capture off.
    Disable,
    /// Show capture state, hooks, pending spool files.
    Status,
    /// Temporarily pause while keeping the setting on.
    Pause,
    /// Resume a paused capture.
    Resume,
    /// Ingest spool and list captured commands.
    List(CaptureListArgs),
    /// Ingest pending spool and interactively promote captures.
    Review,
    Show(IdArgs),
    /// Promote a captured command into the knowledge base.
    Promote(CapturePromoteArgs),
    /// Ignore a captured command.
    Ignore(IdArgs),
    /// Delete one captured command.
    Delete(DeleteArgs),
    /// Delete all captured history (not saved commands).
    Clear(CaptureClearArgs),
    /// Bootstrap captures from existing shell history files (read-only, redacted).
    ImportHistory(CaptureImportHistoryArgs),
}

#[derive(Debug, Args)]
pub struct CaptureImportHistoryArgs {
    /// Restrict to one shell (powershell | bash | zsh | fish).
    #[arg(long)]
    pub shell: Option<String>,
    /// Maximum deduplicated entries to import.
    #[arg(long, default_value_t = 100)]
    pub limit: usize,
    /// Auto-promote frequent safe (normal/informational, non-redacted) commands.
    #[arg(long)]
    pub promote: bool,
    /// Minimum repeat count required to auto-promote.
    #[arg(long, default_value_t = 2)]
    pub min_count: usize,
}

#[derive(Debug, Args)]
pub struct CaptureListArgs {
    /// Include promoted and ignored captures.
    #[arg(long)]
    pub all: bool,
    #[arg(long, default_value_t = 50)]
    pub limit: usize,
}

#[derive(Debug, Args)]
pub struct CapturePromoteArgs {
    pub id: String,
    #[arg(long)]
    pub name: Option<String>,
}

#[derive(Debug, Args)]
pub struct CaptureClearArgs {
    #[arg(long, short = 'y')]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct InitArgs {
    /// powershell | bash | zsh | fish
    pub shell: Option<String>,
    /// Remove the integration block.
    #[arg(long)]
    pub uninstall: bool,
    /// Print the integration script instead of installing it.
    #[arg(long)]
    pub print: bool,
    /// Write to a specific profile path (testing and custom setups).
    #[arg(long)]
    pub profile: Option<String>,
    /// Install for every detected shell without prompting.
    #[arg(long)]
    pub all: bool,
}

#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    /// Write a documented default configuration.
    Init(ConfigInitArgs),
    /// Print the configuration file path.
    Path,
    /// Print the effective configuration.
    Show,
    /// Read one dotted key (for example search.max_results).
    Get { key: String },
    /// Set one dotted key.
    Set { key: String, value: String },
}

#[derive(Debug, Args)]
pub struct ConfigInitArgs {
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct DoctorArgs {
    /// Rebuild the full-text index and optimize the database.
    #[arg(long)]
    pub repair: bool,
}

#[derive(Debug, Args)]
pub struct ExportArgs {
    /// Output file (default: vaulta-export-<timestamp>.vaulta).
    #[arg(long, short = 'o')]
    pub output: Option<String>,
    /// Encrypt with a passphrase (Argon2id + XChaCha20-Poly1305).
    #[arg(long)]
    pub encrypted: bool,
    /// Passphrase for --encrypted. Prefer the interactive prompt or VAULTA_PASSPHRASE.
    #[arg(long, env = "VAULTA_PASSPHRASE", hide_env_values = true)]
    pub passphrase: Option<String>,
    /// Include captured shell history (excluded by default).
    #[arg(long)]
    pub include_captures: bool,
    /// Only export commands for this project (repeatable).
    #[arg(long = "project")]
    pub projects: Vec<String>,
    /// Write compact JSON.
    #[arg(long)]
    pub compact: bool,
}

#[derive(Debug, Args)]
pub struct ImportArgs {
    pub file: String,
    #[arg(long, env = "VAULTA_PASSPHRASE", hide_env_values = true)]
    pub passphrase: Option<String>,
    /// Report changes without writing anything.
    #[arg(long)]
    pub dry_run: bool,
    /// Merge is always the policy; accepted for script compatibility.
    #[arg(long)]
    pub merge: bool,
}

#[derive(Debug, Subcommand)]
pub enum SyncCommand {
    /// Write this device's encrypted snapshot to the sync directory.
    Push(SyncArgs),
    /// Decrypt and merge snapshots from other devices.
    Pull(SyncArgs),
    /// Show device identity and remote snapshots.
    Status(SyncArgs),
    /// Push, then pull.
    Sync(SyncArgs),
}

#[derive(Debug, Args)]
pub struct SyncArgs {
    /// Directory replicated by your own tool (Syncthing, iCloud, git, ...).
    #[arg(long, short = 'd', env = "VAULTA_SYNC_DIR")]
    pub dir: String,
    #[arg(long, env = "VAULTA_PASSPHRASE", hide_env_values = true)]
    pub passphrase: Option<String>,
    /// Include captured shell history in pushed snapshots.
    #[arg(long)]
    pub include_captures: bool,
}

#[derive(Debug, Args)]
pub struct BackupArgs {
    #[arg(long, short = 'o')]
    pub output: Option<String>,
}

#[derive(Debug, Args)]
pub struct HistoryArgs {
    #[arg(long, default_value_t = 20)]
    pub limit: usize,
    /// Clear search history.
    #[arg(long, short = 'c')]
    pub clear: bool,
}
