//! Domain models. These types are shared by storage, search, CLI and TUI, and are
//! the vocabulary of the JSON import/export format.

use std::fmt;
use std::str::FromStr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::errors::{Result, VaultaError};
use crate::time;

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn now() -> DateTime<Utc> {
    time::now()
}

/// Coarse safety classification. `Unknown` is treated as dangerous: Vaulta would
/// rather ask than execute something it cannot explain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Risk {
    Informational,
    #[default]
    Normal,
    Elevated,
    Destructive,
    Unknown,
}

impl Risk {
    pub const ALL: [Risk; 5] = [
        Risk::Informational,
        Risk::Normal,
        Risk::Elevated,
        Risk::Destructive,
        Risk::Unknown,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Risk::Informational => "informational",
            Risk::Normal => "normal",
            Risk::Elevated => "elevated",
            Risk::Destructive => "destructive",
            Risk::Unknown => "unknown",
        }
    }

    /// Risk levels that always require explicit confirmation.
    pub fn requires_confirmation(self) -> bool {
        matches!(self, Risk::Elevated | Risk::Destructive | Risk::Unknown)
    }

    pub fn is_destructive(self) -> bool {
        matches!(self, Risk::Destructive | Risk::Unknown)
    }

    pub fn icon(self) -> &'static str {
        match self {
            Risk::Informational => "i",
            Risk::Normal => "-",
            Risk::Elevated => "!",
            Risk::Destructive => "!!",
            Risk::Unknown => "?",
        }
    }
}

impl fmt::Display for Risk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Risk {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "informational" | "info" => Ok(Risk::Informational),
            "normal" | "safe" => Ok(Risk::Normal),
            "elevated" | "sudo" => Ok(Risk::Elevated),
            "destructive" | "danger" => Ok(Risk::Destructive),
            "unknown" => Ok(Risk::Unknown),
            other => Err(VaultaError::invalid(format!(
                "unknown risk level `{other}` (expected informational, normal, elevated, destructive or unknown)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CommandSource {
    #[default]
    Manual,
    Imported,
    Captured,
}

impl CommandSource {
    pub fn as_str(self) -> &'static str {
        match self {
            CommandSource::Manual => "manual",
            CommandSource::Imported => "imported",
            CommandSource::Captured => "captured",
        }
    }
}

impl fmt::Display for CommandSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for CommandSource {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "manual" => Ok(CommandSource::Manual),
            "imported" => Ok(CommandSource::Imported),
            "captured" => Ok(CommandSource::Captured),
            other => Err(VaultaError::invalid(format!(
                "unknown source `{other}` (expected manual, imported or captured)"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shell {
    Powershell,
    Bash,
    Zsh,
    Fish,
    Sh,
}

impl Shell {
    pub const ALL: [Shell; 5] = [
        Shell::Powershell,
        Shell::Bash,
        Shell::Zsh,
        Shell::Fish,
        Shell::Sh,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Shell::Powershell => "powershell",
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::Sh => "sh",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Shell::Powershell => "PowerShell",
            Shell::Bash => "Bash",
            Shell::Zsh => "Zsh",
            Shell::Fish => "Fish",
            Shell::Sh => "POSIX sh",
        }
    }

    /// Executable used for shell invocation. On Windows `powershell.exe` is
    /// always available; on Unix `pwsh` is the cross-platform binary.
    pub fn executable(self) -> &'static str {
        match self {
            Shell::Powershell if cfg!(windows) => "powershell",
            Shell::Powershell => "pwsh",
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::Sh => "sh",
        }
    }

    /// Usable on the current platform without additional installation.
    pub fn is_native(self) -> bool {
        match self {
            Shell::Powershell => cfg!(windows),
            Shell::Bash | Shell::Sh => cfg!(unix),
            Shell::Zsh | Shell::Fish => cfg!(unix),
        }
    }

    pub fn default_for_platform() -> Self {
        if cfg!(windows) {
            Shell::Powershell
        } else {
            Shell::Bash
        }
    }
}

impl fmt::Display for Shell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Shell {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "powershell" | "pwsh" | "ps" | "ps1" => Ok(Shell::Powershell),
            "bash" => Ok(Shell::Bash),
            "zsh" => Ok(Shell::Zsh),
            "fish" => Ok(Shell::Fish),
            "sh" | "posix" => Ok(Shell::Sh),
            other => Err(VaultaError::invalid(format!(
                "unknown shell `{other}` (expected powershell, bash, zsh, fish or sh)"
            ))),
        }
    }
}

fn default_category() -> String {
    "general".to_string()
}

/// A saved command, the central entity of Vaulta.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Command {
    pub id: String,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub explanation: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub shell: Option<Shell>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub technologies: Vec<String>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub risk: Risk,
    #[serde(default)]
    pub source: CommandSource,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub usage_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub last_used_at: Option<DateTime<Utc>>,
}

impl Command {
    pub fn validate(&self) -> Result<()> {
        let content = self.command.trim();
        if content.is_empty() {
            return Err(VaultaError::invalid("command content cannot be empty"));
        }
        if content.contains('\0') {
            return Err(VaultaError::invalid("command contains a NUL byte"));
        }
        if self.name.trim().is_empty() {
            return Err(VaultaError::invalid("command name cannot be empty"));
        }
        if self.name.chars().count() > 200 {
            return Err(VaultaError::invalid(
                "command name is limited to 200 characters",
            ));
        }
        Ok(())
    }

    pub fn matches_id_prefix(&self, prefix: &str) -> bool {
        self.id.starts_with(prefix)
    }

    pub fn primary_project(&self) -> Option<&str> {
        self.projects.first().map(String::as_str)
    }
}

/// Input for `vaulta add`. Only `command` is required.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct NewCommand {
    pub command: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub explanation: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub shell: Option<Shell>,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub example: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub technologies: Vec<String>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub risk: Option<Risk>,
    #[serde(default)]
    pub source: CommandSource,
}

#[derive(Debug, Clone, Default)]
pub struct CommandFilter {
    pub project: Option<String>,
    pub technology: Option<String>,
    pub tag: Option<String>,
    pub shell: Option<Shell>,
    pub category: Option<String>,
    pub favorites_only: bool,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageAction {
    Run,
    Copy,
    View,
}

impl UsageAction {
    pub fn as_str(self) -> &'static str {
        match self {
            UsageAction::Run => "run",
            UsageAction::Copy => "copy",
            UsageAction::View => "view",
        }
    }
}

impl FromStr for UsageAction {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "run" => Ok(UsageAction::Run),
            "copy" => Ok(UsageAction::Copy),
            "view" => Ok(UsageAction::View),
            other => Err(VaultaError::invalid(format!(
                "unknown usage action `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsageEvent {
    pub command_id: String,
    pub used_at: DateTime<Utc>,
    pub action: UsageAction,
    pub shell: Option<Shell>,
    pub cwd: Option<String>,
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VariableKind {
    #[default]
    Text,
    Number,
    Port,
    Path,
}

impl VariableKind {
    pub fn as_str(self) -> &'static str {
        match self {
            VariableKind::Text => "text",
            VariableKind::Number => "number",
            VariableKind::Port => "port",
            VariableKind::Path => "path",
        }
    }
}

impl FromStr for VariableKind {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "text" | "string" => Ok(VariableKind::Text),
            "number" | "int" => Ok(VariableKind::Number),
            "port" => Ok(VariableKind::Port),
            "path" | "file" | "dir" => Ok(VariableKind::Path),
            other => Err(VaultaError::invalid(format!(
                "unknown variable kind `{other}`"
            ))),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateVariable {
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub default: Option<String>,
    #[serde(default = "default_true")]
    pub required: bool,
    #[serde(default)]
    pub kind: VariableKind,
    #[serde(default)]
    pub pattern: Option<String>,
    #[serde(default)]
    pub choices: Vec<String>,
}

fn default_true() -> bool {
    true
}

impl TemplateVariable {
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            label: humanize(&name),
            name,
            default: None,
            required: true,
            kind: VariableKind::Text,
            pattern: None,
            choices: Vec::new(),
        }
    }

    /// Validate a supplied value. Returns the value to substitute.
    pub fn validate_value(&self, value: &str) -> Result<String> {
        let value = value.trim_matches('"').trim();
        if value.is_empty() {
            if self.required {
                return Err(VaultaError::invalid(format!(
                    "variable `{}` is required",
                    self.name
                )));
            }
            return Ok(String::new());
        }
        if !self.choices.is_empty() && !self.choices.iter().any(|choice| choice == value) {
            return Err(VaultaError::invalid(format!(
                "variable `{}` must be one of: {}",
                self.name,
                self.choices.join(", ")
            )));
        }
        match self.kind {
            VariableKind::Text => {}
            VariableKind::Number => {
                if value.parse::<f64>().is_err() {
                    return Err(VaultaError::invalid(format!(
                        "variable `{}` must be a number",
                        self.name
                    )));
                }
            }
            VariableKind::Port => match value.parse::<u16>() {
                Ok(port) if port > 0 => {}
                _ => {
                    return Err(VaultaError::invalid(format!(
                        "variable `{}` must be a port between 1 and 65535",
                        self.name
                    )))
                }
            },
            VariableKind::Path => {
                if value.contains('\0') {
                    return Err(VaultaError::invalid(format!(
                        "variable `{}` contains an invalid path character",
                        self.name
                    )));
                }
            }
        }
        if let Some(pattern) = &self.pattern {
            let regex = regex::Regex::new(pattern).map_err(|error| {
                VaultaError::invalid(format!(
                    "variable `{}` has an invalid pattern: {error}",
                    self.name
                ))
            })?;
            if !regex.is_match(value) {
                return Err(VaultaError::invalid(format!(
                    "variable `{}` does not match the expected pattern",
                    self.name
                )));
            }
        }
        Ok(value.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandTemplate {
    pub id: String,
    pub name: String,
    pub content: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub shell: Option<Shell>,
    #[serde(default)]
    pub variables: Vec<TemplateVariable>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub technologies: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub usage_count: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub last_used_at: Option<DateTime<Utc>>,
}

impl CommandTemplate {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(VaultaError::invalid("template name cannot be empty"));
        }
        if self.content.trim().is_empty() {
            return Err(VaultaError::invalid("template content cannot be empty"));
        }
        let names = crate::template::variable_names(&self.content)?;
        for name in &names {
            if !self.variables.iter().any(|variable| &variable.name == name) {
                return Err(VaultaError::invalid(format!(
                    "template variable `{name}` is used but not defined"
                )));
            }
        }
        for variable in &self.variables {
            if !names.contains(&variable.name) {
                return Err(VaultaError::invalid(format!(
                    "template defines `{}` but never uses it",
                    variable.name
                )));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Pending,
    Running,
    Success,
    Failed,
    Cancelled,
    Skipped,
}

impl RunStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            RunStatus::Pending => "pending",
            RunStatus::Running => "running",
            RunStatus::Success => "success",
            RunStatus::Failed => "failed",
            RunStatus::Cancelled => "cancelled",
            RunStatus::Skipped => "skipped",
        }
    }

    pub fn is_failure(self) -> bool {
        matches!(self, RunStatus::Failed | RunStatus::Cancelled)
    }
}

impl FromStr for RunStatus {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "pending" => Ok(RunStatus::Pending),
            "running" => Ok(RunStatus::Running),
            "success" => Ok(RunStatus::Success),
            "failed" => Ok(RunStatus::Failed),
            "cancelled" => Ok(RunStatus::Cancelled),
            "skipped" => Ok(RunStatus::Skipped),
            other => Err(VaultaError::invalid(format!(
                "unknown run status `{other}`"
            ))),
        }
    }
}

impl fmt::Display for RunStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowStep {
    pub id: String,
    pub position: i64,
    pub name: String,
    pub command: String,
    #[serde(default)]
    pub template_id: Option<String>,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Vec<String>,
    /// Ask before this step (defaults to true).
    #[serde(default = "default_true")]
    pub confirm: bool,
    /// Override the workflow-level continue-on-error for this step.
    #[serde(default)]
    pub continue_on_error: Option<bool>,
    #[serde(default)]
    pub risk: Risk,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Workflow {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub continue_on_error: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub last_run_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub last_status: Option<RunStatus>,
    #[serde(default)]
    pub steps: Vec<WorkflowStep>,
}

impl Workflow {
    pub fn validate(&self) -> Result<()> {
        if self.name.trim().is_empty() {
            return Err(VaultaError::invalid("workflow name cannot be empty"));
        }
        if self.steps.is_empty() {
            return Err(VaultaError::invalid("workflow needs at least one step"));
        }
        for (index, step) in self.steps.iter().enumerate() {
            if step.command.trim().is_empty() {
                return Err(VaultaError::invalid(format!(
                    "step {} has no command",
                    index + 1
                )));
            }
            if step.name.trim().is_empty() {
                return Err(VaultaError::invalid(format!(
                    "step {} has no name",
                    index + 1
                )));
            }
        }
        Ok(())
    }

    pub fn ordered_steps(&self) -> Vec<&WorkflowStep> {
        let mut steps: Vec<&WorkflowStep> = self.steps.iter().collect();
        steps.sort_by_key(|step| step.position);
        steps
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRunStep {
    pub id: String,
    pub run_id: String,
    pub step_id: String,
    pub position: i64,
    pub name: String,
    pub command: String,
    pub status: RunStatus,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    pub started_at: Option<DateTime<Utc>>,
    pub finished_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRun {
    pub id: String,
    pub workflow_id: String,
    pub workflow_name: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub status: RunStatus,
    #[serde(default)]
    pub steps: Vec<WorkflowRunStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub directory: Option<String>,
    #[serde(default)]
    pub technologies: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptureStatus {
    #[default]
    New,
    Promoted,
    Ignored,
}

impl CaptureStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptureStatus::New => "new",
            CaptureStatus::Promoted => "promoted",
            CaptureStatus::Ignored => "ignored",
        }
    }
}

impl FromStr for CaptureStatus {
    type Err = VaultaError;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "new" => Ok(CaptureStatus::New),
            "promoted" => Ok(CaptureStatus::Promoted),
            "ignored" => Ok(CaptureStatus::Ignored),
            other => Err(VaultaError::invalid(format!(
                "unknown capture status `{other}`"
            ))),
        }
    }
}

impl fmt::Display for CaptureStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CapturedEntry {
    pub id: String,
    pub command: String,
    pub shell: Shell,
    pub cwd: Option<String>,
    pub executed_at: DateTime<Utc>,
    pub captured_at: DateTime<Utc>,
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub redacted: bool,
    #[serde(default)]
    pub status: CaptureStatus,
    #[serde(default)]
    pub promoted_command_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHistoryEntry {
    pub query: String,
    pub searched_at: DateTime<Utc>,
    pub result_count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CountedName {
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Stats {
    pub commands: i64,
    pub favorites: i64,
    pub templates: i64,
    pub workflows: i64,
    pub projects: i64,
    pub captured_pending: i64,
    pub total_uses: i64,
    pub top_technologies: Vec<CountedName>,
    pub top_tags: Vec<CountedName>,
    pub recent: Vec<Command>,
    pub most_used: Vec<Command>,
    pub db_size_bytes: u64,
}

/// Short human label from a machine name: `container_name` -> `Container name`.
pub fn humanize(name: &str) -> String {
    let spaced = name.replace(['_', '-'], " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Normalize a user-supplied list: trim, drop empties, dedupe case-insensitively.
pub fn normalize_list<I, S>(values: I, lowercase: bool) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for value in values {
        let trimmed = value.as_ref().trim();
        if trimmed.is_empty() {
            continue;
        }
        let normalized = if lowercase {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        };
        if seen.insert(normalized.to_lowercase()) {
            result.push(normalized);
        }
    }
    result
}

/// Normalize a single tag: lowercase, spaces become dashes.
pub fn normalize_tag(value: &str) -> String {
    value.trim().to_lowercase().replace(' ', "-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risk_confirmation_policy() {
        assert!(!Risk::Informational.requires_confirmation());
        assert!(!Risk::Normal.requires_confirmation());
        assert!(Risk::Elevated.requires_confirmation());
        assert!(Risk::Destructive.requires_confirmation());
        assert!(Risk::Unknown.requires_confirmation());
    }

    #[test]
    fn shell_aliases_parse() {
        assert_eq!("pwsh".parse::<Shell>().unwrap(), Shell::Powershell);
        assert_eq!("PS".parse::<Shell>().unwrap(), Shell::Powershell);
        assert_eq!("bash".parse::<Shell>().unwrap(), Shell::Bash);
        assert!("tcsh".parse::<Shell>().is_err());
    }

    #[test]
    fn normalize_list_dedupes_case_insensitively() {
        assert_eq!(
            normalize_list(["docker", "Docker", " git ", ""], true),
            vec!["docker", "git"]
        );
    }

    #[test]
    fn variable_validation_enforces_ports() {
        let mut variable = TemplateVariable::new("port");
        variable.kind = VariableKind::Port;
        assert_eq!(variable.validate_value("8080").unwrap(), "8080");
        assert!(variable.validate_value("70000").is_err());
        assert!(variable.validate_value("abc").is_err());
    }

    #[test]
    fn required_variable_rejects_empty() {
        let variable = TemplateVariable::new("host");
        assert!(variable.validate_value("  ").is_err());
    }
}
