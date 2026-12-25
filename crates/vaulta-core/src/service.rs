//! Application services shared by the CLI and the TUI.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::detect::{self, DetectedCommand, WorkspaceContext};
use crate::duplicates::{self, DuplicateCandidate};
use crate::errors::{Result, VaultaError};
use crate::execution::{self, ExecOptions, ExecResult};
use crate::models::{
    new_id, normalize_list, normalize_tag, now, CaptureStatus, CapturedEntry, Command,
    CommandFilter, CommandSource, CommandTemplate, NewCommand, Project, Risk, RunStatus,
    SearchHistoryEntry, Shell, Stats, TemplateVariable, UsageAction, UsageEvent, Workflow,
    WorkflowRun, WorkflowRunStep, WorkflowStep,
};
use crate::paths::Paths;
use crate::repo::VaultStore;
use crate::search::{SearchEngine, SearchQuery, SearchResponse, SortBy};
use crate::snapshot::Snapshot;
use crate::suggest;
use crate::template;
use crate::time;

pub const CURRENT_PROJECT_KEY: &str = "current.project";
pub const DEVICE_ID_KEY: &str = "sync.device_id";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedCommand {
    pub template_id: Option<String>,
    pub name: String,
    pub command: String,
    pub shell: Option<Shell>,
    pub risk: Risk,
    pub risk_reasons: Vec<String>,
    pub variables: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AddResult {
    pub command: Command,
    pub duplicates: Vec<DuplicateCandidate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepDecision {
    Run,
    Skip,
    Cancel,
}

/// Hook used by both interfaces while a workflow runs.
pub trait WorkflowObserver: Send {
    fn workflow_started(&mut self, _workflow: &Workflow) {}
    fn step_started(&mut self, _step: &WorkflowStep, _index: usize, _total: usize) {}
    fn confirm_step(&mut self, _step: &WorkflowStep, _index: usize, _risk: Risk) -> StepDecision {
        StepDecision::Run
    }
    fn step_finished(&mut self, _step: &WorkflowStep, _result: &ExecResult) {}
    fn workflow_finished(&mut self, _run: &WorkflowRun) {}
}

/// Observer that runs every step; used by `--yes`.
pub struct AutoApprove;

impl WorkflowObserver for AutoApprove {}

#[derive(Debug, Clone)]
pub struct WorkflowRunOptions {
    pub shell: Option<Shell>,
    pub timeout: Option<Duration>,
    /// `KEY=VALUE` entries applied to every step.
    pub env: Vec<String>,
    pub output_limit: usize,
}

impl Default for WorkflowRunOptions {
    fn default() -> Self {
        Self {
            shell: None,
            timeout: None,
            env: Vec::new(),
            output_limit: 64 * 1024,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureInput {
    pub command: String,
    pub shell: Shell,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub executed_at: Option<chrono::DateTime<Utc>>,
    #[serde(default)]
    pub exit_code: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptureOutcome {
    pub stored: bool,
    pub redacted: bool,
    pub skipped_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorCheck {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceSyncResult {
    pub context: WorkspaceContext,
    pub project: Project,
    pub project_created: bool,
    pub commands_added: Vec<Command>,
    pub commands_skipped: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestionsBundle {
    pub project: Option<String>,
    pub workspace: Option<WorkspaceContext>,
    pub commands: Vec<Command>,
    pub detected: Vec<DetectedCommand>,
}

#[derive(Clone)]
pub struct Vaulta {
    store: Arc<dyn VaultStore>,
    search: Arc<dyn SearchEngine>,
    config: Config,
    paths: Paths,
}

impl Vaulta {
    pub fn new(
        store: Arc<dyn VaultStore>,
        search: Arc<dyn SearchEngine>,
        config: Config,
        paths: Paths,
    ) -> Self {
        Self {
            store,
            search,
            config,
            paths,
        }
    }

    pub fn store(&self) -> &dyn VaultStore {
        self.store.as_ref()
    }

    pub fn store_arc(&self) -> Arc<dyn VaultStore> {
        Arc::clone(&self.store)
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn reload_config(&mut self) -> Result<()> {
        self.config = Config::load(&self.paths.config_path)?;
        Ok(())
    }

    pub fn paths(&self) -> &Paths {
        &self.paths
    }

    pub fn engine_name(&self) -> &'static str {
        self.search.name()
    }

    // ---- commands -------------------------------------------------------

    pub fn add_command(&self, input: NewCommand) -> Result<AddResult> {
        if input.command.trim().is_empty() {
            return Err(VaultaError::invalid(
                "command content is required (pass it as the first argument or use the interactive flow)",
            ));
        }
        // The configured default shell is a run-time preference, not a property
        // of the command: only an explicitly associated shell becomes metadata.
        let suggestion = suggest::suggest(&input.command, input.shell);
        let now = now();
        let risk = input.risk.unwrap_or(suggestion.risk);
        let mut command = Command {
            id: new_id(),
            name: input
                .name
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(suggestion.name),
            command: input.command.trim().to_string(),
            description: input.description.trim().to_string(),
            explanation: input.explanation.trim().to_string(),
            category: input
                .category
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(suggestion.category),
            shell: input.shell,
            cwd: input.cwd.filter(|value| !value.trim().is_empty()),
            env: normalize_list(input.env, false),
            example: input.example.trim().to_string(),
            notes: input.notes.trim().to_string(),
            tags: if input.tags.is_empty() {
                suggestion.tags
            } else {
                normalize_list(input.tags, true)
                    .into_iter()
                    .map(|tag| normalize_tag(&tag))
                    .collect()
            },
            technologies: if input.technologies.is_empty() {
                suggestion.technologies
            } else {
                normalize_list(input.technologies, true)
            },
            projects: normalize_list(input.projects, false),
            risk,
            source: input.source,
            favorite: false,
            usage_count: 0,
            created_at: now,
            updated_at: now,
            last_used_at: None,
        };
        command.command = command.command.trim().to_string();
        command.name = command.name.trim().to_string();
        command.validate()?;
        let duplicates = self.similar_commands(&command.command, Some(&command.id), 0.7, 3)?;
        self.store.insert_command(&command)?;
        Ok(AddResult {
            command,
            duplicates,
        })
    }

    /// Persist an edited command. Risk is re-classified when the command text
    /// changed, so a dangerous edit cannot keep a stale "normal" label.
    pub fn save_command(&self, mut command: Command) -> Result<Command> {
        let existing = self.store.get_command(&command.id)?;
        command.command = command.command.trim().to_string();
        command.name = command.name.trim().to_string();
        command.tags = normalize_list(command.tags, true)
            .into_iter()
            .map(|tag| normalize_tag(&tag))
            .collect();
        command.technologies = normalize_list(command.technologies, true);
        command.projects = normalize_list(command.projects, false);
        command.env = normalize_list(command.env, false);
        if command.name.is_empty() {
            command.name = suggest::suggested_name(&command.command);
        }
        if command.category.trim().is_empty() {
            command.category = "general".to_string();
        }
        if let Some(previous) = &existing {
            if previous.command != command.command {
                command.risk = execution::command_risk(&command.command);
            }
        }
        command.validate()?;
        command.updated_at = now();
        self.store.update_command(&command)?;
        Ok(command)
    }

    pub fn delete_command(&self, id_or_prefix: &str) -> Result<Command> {
        let command = self.get_command(id_or_prefix)?;
        self.store.delete_command(&command.id)?;
        self.store.record_tombstone("command", &command.id)?;
        Ok(command)
    }

    /// Resolve by id, unique id prefix, or exact (case-insensitive) name.
    pub fn get_command(&self, id_or_prefix: &str) -> Result<Command> {
        match self.store.find_command_by_prefix(id_or_prefix) {
            Ok(command) => Ok(command),
            Err(VaultaError::NotFound { .. }) => {
                let wanted = id_or_prefix.trim();
                let mut matches: Vec<Command> = self
                    .store
                    .all_commands()?
                    .into_iter()
                    .filter(|command| command.name.eq_ignore_ascii_case(wanted))
                    .collect();
                match matches.len() {
                    0 => Err(VaultaError::not_found("command", id_or_prefix)),
                    1 => Ok(matches.pop().expect("one command")),
                    count => Err(VaultaError::Ambiguous {
                        id: id_or_prefix.to_string(),
                        candidates: count,
                    }),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn list_commands(&self, filter: &CommandFilter) -> Result<Vec<Command>> {
        self.store.list_commands(filter)
    }

    pub fn set_favorite(&self, id_or_prefix: &str, favorite: bool) -> Result<Command> {
        let mut command = self.store.find_command_by_prefix(id_or_prefix)?;
        command.favorite = favorite;
        command.updated_at = now();
        self.store.set_favorite(&command.id, favorite)?;
        Ok(command)
    }

    pub fn mark_used(
        &self,
        id: &str,
        action: UsageAction,
        shell: Option<Shell>,
        cwd: Option<String>,
        exit_code: Option<i32>,
    ) -> Result<()> {
        self.store.record_usage(&UsageEvent {
            command_id: id.to_string(),
            used_at: now(),
            action,
            shell,
            cwd,
            exit_code,
        })
    }

    pub fn recent_commands(&self, limit: usize) -> Result<Vec<Command>> {
        self.store.recent_commands(limit)
    }

    pub fn stats(&self) -> Result<Stats> {
        let mut stats = self.store.stats()?;
        stats.db_size_bytes = std::fs::metadata(&self.paths.db_path)
            .map(|meta| meta.len())
            .unwrap_or(0);
        Ok(stats)
    }

    // ---- search ---------------------------------------------------------

    pub fn search(&self, query: &SearchQuery) -> Result<SearchResponse> {
        let mut query = query.clone();
        if query.limit == 0 {
            query.limit = self.config.search.max_results;
        }
        if query.text.trim().is_empty() && query.sort == SortBy::Relevance {
            query.sort = SortBy::Recent;
        }
        let response = self.search.search(self.store.as_ref(), &query)?;
        let text = query.text.trim();
        if text.chars().count() >= 2 {
            let _ = self.store.record_search(text, response.hits.len() as i64);
        }
        Ok(response)
    }

    pub fn similar_commands(
        &self,
        command: &str,
        exclude_id: Option<&str>,
        threshold: f64,
        limit: usize,
    ) -> Result<Vec<DuplicateCandidate>> {
        let existing: Vec<Command> = self
            .store
            .all_commands()?
            .into_iter()
            .filter(|item| Some(item.id.as_str()) != exclude_id)
            .collect();
        Ok(duplicates::find_similar(
            command, &existing, threshold, limit,
        ))
    }

    /// Related commands by shared metadata and command-token overlap.
    pub fn related_commands(&self, id_or_prefix: &str, limit: usize) -> Result<Vec<Command>> {
        let target = self.store.find_command_by_prefix(id_or_prefix)?;
        let mut scored: Vec<(f64, Command)> = self
            .store
            .all_commands()?
            .into_iter()
            .filter(|command| command.id != target.id)
            .map(|command| {
                let mut score = 0.0;
                for tag in &command.tags {
                    if target.tags.contains(tag) {
                        score += 2.0;
                    }
                }
                for technology in &command.technologies {
                    if target.technologies.contains(technology) {
                        score += 3.0;
                    }
                }
                for project in &command.projects {
                    if target.projects.contains(project) {
                        score += 2.0;
                    }
                }
                score += duplicates::similarity(&target.command, &command.command) * 5.0;
                (score, command)
            })
            .filter(|(score, _)| *score > 0.0)
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        Ok(scored
            .into_iter()
            .take(limit)
            .map(|(_, command)| command)
            .collect())
    }

    /// Non-intrusive suggestions: current project first, then favorites and
    /// frequently used commands. Never writes anything.
    pub fn suggestions(&self, limit: usize) -> Result<Vec<Command>> {
        let current = self.current_project()?;
        let mut commands = self.store.all_commands()?;
        let project_name = current.as_ref().map(|project| project.name.to_lowercase());
        let mut scored: Vec<(i64, Command)> = commands
            .drain(..)
            .map(|command| {
                let mut score = command.usage_count;
                if command.favorite {
                    score += 20;
                }
                if let Some(project) = &project_name {
                    if command
                        .projects
                        .iter()
                        .any(|value| &value.to_lowercase() == project)
                    {
                        score += 100;
                    }
                    if let Some(technology) = current
                        .as_ref()
                        .and_then(|project| project.technologies.first())
                    {
                        if command
                            .technologies
                            .iter()
                            .any(|value| value.eq_ignore_ascii_case(technology))
                        {
                            score += 10;
                        }
                    }
                }
                (score, command)
            })
            .collect();
        scored.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        Ok(scored
            .into_iter()
            .take(limit)
            .map(|(_, command)| command)
            .collect())
    }

    // ---- workspace auto-detection & sync --------------------------------

    /// Read-only inspection of `dir` (walking up to the repository root).
    pub fn detect_workspace(&self, dir: &std::path::Path) -> Option<WorkspaceContext> {
        detect::detect(dir)
    }

    /// Resolve the best project name for `dir`: registered directory match
    /// (including parent dirs), else detected workspace name, else active project.
    pub fn resolve_project_for_dir(&self, dir: &std::path::Path) -> Result<Option<String>> {
        if let Some(project) = self
            .store
            .find_project_by_directory(&dir.to_string_lossy())?
        {
            return Ok(Some(project.name));
        }
        if let Some(ctx) = detect::detect(dir) {
            if let Some(project) = self
                .store
                .find_project_by_directory(&ctx.root.to_string_lossy())?
            {
                return Ok(Some(project.name));
            }
            return Ok(Some(ctx.name));
        }
        Ok(self.current_project()?.map(|project| project.name))
    }

    /// Suggestions aware of `dir`: combines saved commands (boosting matching
    /// project and detected technologies) with live manifest commands not saved yet.
    /// Never writes anything.
    pub fn suggestions_for_dir(
        &self,
        dir: &std::path::Path,
        limit: usize,
    ) -> Result<SuggestionsBundle> {
        let workspace = detect::detect(dir);
        let registered = self
            .store
            .find_project_by_directory(&dir.to_string_lossy())?
            .or(match workspace.as_ref() {
                Some(ctx) => self
                    .store
                    .find_project_by_directory(&ctx.root.to_string_lossy())?,
                None => None,
            });
        let current = match registered {
            Some(project) => Some(project),
            None => self.current_project()?,
        };
        let active_project = current
            .as_ref()
            .map(|p| p.name.clone())
            .or_else(|| workspace.as_ref().map(|w| w.name.clone()));

        let mut active_techs: Vec<String> = current
            .as_ref()
            .map(|p| p.technologies.clone())
            .unwrap_or_default();
        if let Some(ctx) = &workspace {
            for tech in &ctx.technologies {
                if !active_techs.iter().any(|t| t.eq_ignore_ascii_case(tech)) {
                    active_techs.push(tech.clone());
                }
            }
        }

        let mut commands = self.store.all_commands()?;
        let saved_lower: std::collections::BTreeSet<String> = commands
            .iter()
            .map(|c| c.command.trim().to_ascii_lowercase())
            .collect();
        let project_lower = active_project.as_deref().map(str::to_lowercase);
        let mut scored: Vec<(i64, Command)> = commands
            .drain(..)
            .map(|command| {
                let mut score = command.usage_count;
                if command.favorite {
                    score += 20;
                }
                if let Some(project) = &project_lower {
                    if command
                        .projects
                        .iter()
                        .any(|value| &value.to_lowercase() == project)
                    {
                        score += 100;
                    }
                }
                for tech in &active_techs {
                    if command
                        .technologies
                        .iter()
                        .any(|value| value.eq_ignore_ascii_case(tech))
                    {
                        score += 10;
                    }
                }
                (score, command)
            })
            .collect();
        scored.sort_by_key(|entry| std::cmp::Reverse(entry.0));
        let top_saved: Vec<Command> = scored
            .into_iter()
            .take(limit)
            .map(|(_, command)| command)
            .collect();

        let detected: Vec<DetectedCommand> = workspace
            .as_ref()
            .map(|ctx| {
                ctx.commands
                    .iter()
                    .filter(|cmd| !saved_lower.contains(&cmd.command.trim().to_ascii_lowercase()))
                    .take(limit)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();

        Ok(SuggestionsBundle {
            project: active_project,
            workspace,
            commands: top_saved,
            detected,
        })
    }

    /// Auto-register the project at `dir` (walking up to its root), set it as
    /// current, and optionally save all newly discovered manifest commands.
    /// Completely idempotent.
    pub fn sync_workspace(
        &self,
        dir: &std::path::Path,
        save_commands: bool,
    ) -> Result<WorkspaceSyncResult> {
        let context = detect::detect(dir).ok_or_else(|| {
            VaultaError::not_found(
                "workspace",
                format!("{} (no git repo or project manifest found)", dir.display()),
            )
        })?;
        let root_str = context.root.to_string_lossy().to_string();
        let existing = self
            .store
            .find_project_by_directory(&root_str)?
            .or(self.store.get_project_by_name(&context.name)?);
        let project_created = existing.is_none();
        let stamp = now();
        let project = match existing {
            Some(mut project) => {
                let mut changed = false;
                if project.directory.is_none() {
                    project.directory = Some(root_str.clone());
                    changed = true;
                }
                for tech in &context.technologies {
                    if !project
                        .technologies
                        .iter()
                        .any(|t| t.eq_ignore_ascii_case(tech))
                    {
                        project.technologies.push(tech.clone());
                        changed = true;
                    }
                }
                if changed {
                    project.technologies = normalize_list(project.technologies, true);
                    project.updated_at = stamp;
                    self.store.update_project(&project)?;
                }
                project
            }
            None => {
                let project = Project {
                    id: new_id(),
                    name: context.name.clone(),
                    description: format!("Auto-detected from {}", context.sources.join(", ")),
                    directory: Some(root_str.clone()),
                    technologies: normalize_list(context.technologies.clone(), true),
                    tags: vec!["auto".to_string()],
                    created_at: stamp,
                    updated_at: stamp,
                };
                self.store.upsert_project(&project)?;
                self.store
                    .get_project_by_name(&project.name)?
                    .unwrap_or(project)
            }
        };
        self.store.set_setting(CURRENT_PROJECT_KEY, &project.name)?;

        let mut commands_added = Vec::new();
        let mut commands_skipped = 0usize;
        if save_commands {
            let existing_commands = self.store.all_commands()?;
            let mut seen_for_project: std::collections::BTreeSet<String> = existing_commands
                .iter()
                .filter(|cmd| {
                    cmd.projects
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&project.name))
                        || cmd.cwd.as_deref() == Some(root_str.as_str())
                })
                .map(|cmd| cmd.command.trim().to_ascii_lowercase())
                .collect();
            for detected in &context.commands {
                let key = detected.command.trim().to_ascii_lowercase();
                if seen_for_project.contains(&key) {
                    commands_skipped += 1;
                    continue;
                }
                let added = self.add_command(NewCommand {
                    command: detected.command.clone(),
                    name: Some(detected.name.clone()),
                    description: detected.description.clone(),
                    category: Some(detected.category.clone()),
                    cwd: Some(root_str.clone()),
                    tags: detected.tags.clone(),
                    technologies: detected.technologies.clone(),
                    projects: vec![project.name.clone()],
                    risk: Some(detected.risk),
                    source: CommandSource::Imported,
                    ..NewCommand::default()
                })?;
                seen_for_project.insert(key);
                commands_added.push(added.command);
            }
        }

        Ok(WorkspaceSyncResult {
            context,
            project,
            project_created,
            commands_added,
            commands_skipped,
        })
    }

    /// Commands that have not been used recently (never-used commands count from
    /// their creation date). Suggestions only.
    pub fn stale_commands(&self, days: i64) -> Result<Vec<Command>> {
        let cutoff = Utc::now() - chrono::Duration::days(days);
        let mut commands: Vec<Command> = self
            .store
            .all_commands()?
            .into_iter()
            .filter(|command| {
                command
                    .last_used_at
                    .map(|used| used < cutoff)
                    .unwrap_or(command.created_at < cutoff)
            })
            .collect();
        commands.sort_by_key(|command| command.last_used_at.unwrap_or(command.created_at));
        Ok(commands)
    }

    pub fn search_history(&self, limit: usize) -> Result<Vec<SearchHistoryEntry>> {
        self.store.recent_searches(limit)
    }

    // ---- templates ------------------------------------------------------

    pub fn add_template(&self, mut template: CommandTemplate) -> Result<CommandTemplate> {
        if template.id.is_empty() {
            template.id = new_id();
        }
        let now = now();
        if template.created_at.timestamp() == 0 {
            template.created_at = now;
        }
        template.updated_at = now;
        template.tags = normalize_list(template.tags, true)
            .into_iter()
            .map(|tag| normalize_tag(&tag))
            .collect();
        template.technologies = normalize_list(template.technologies, true);
        let names = template::variable_names(&template.content)?;
        if template.variables.is_empty() {
            template.variables = names.into_iter().map(TemplateVariable::new).collect();
        }
        template.validate()?;
        self.store.insert_template(&template)?;
        Ok(template)
    }

    pub fn save_template(&self, mut template: CommandTemplate) -> Result<CommandTemplate> {
        template.updated_at = now();
        template.tags = normalize_list(template.tags, true)
            .into_iter()
            .map(|tag| normalize_tag(&tag))
            .collect();
        if template.variables.is_empty() {
            template.variables = template::variable_names(&template.content)?
                .into_iter()
                .map(TemplateVariable::new)
                .collect();
        }
        template.validate()?;
        self.store.update_template(&template)?;
        Ok(template)
    }

    pub fn get_template(&self, id_or_prefix: &str) -> Result<CommandTemplate> {
        match self.store.find_template_by_prefix(id_or_prefix) {
            Ok(template) => Ok(template),
            Err(VaultaError::NotFound { .. }) => self
                .store
                .find_template_by_name(id_or_prefix.trim())?
                .ok_or_else(|| VaultaError::not_found("template", id_or_prefix)),
            Err(error) => Err(error),
        }
    }

    pub fn delete_template(&self, id_or_prefix: &str) -> Result<CommandTemplate> {
        let template = self.get_template(id_or_prefix)?;
        self.store.delete_template(&template.id)?;
        self.store.record_tombstone("template", &template.id)?;
        Ok(template)
    }

    pub fn list_templates(&self) -> Result<Vec<CommandTemplate>> {
        self.store.list_templates()
    }

    /// Validate supplied values, fill defaults, and render the final command.
    pub fn resolve_template(
        &self,
        id_or_prefix: &str,
        values: BTreeMap<String, String>,
    ) -> Result<ResolvedCommand> {
        let template = self.store.find_template_by_prefix(id_or_prefix)?;
        let mut resolved = BTreeMap::new();
        for variable in &template.variables {
            let supplied = values
                .get(&variable.name)
                .cloned()
                .or_else(|| variable.default.clone())
                .unwrap_or_default();
            let value = variable.validate_value(&supplied)?;
            resolved.insert(variable.name.clone(), value);
        }
        for key in values.keys() {
            if !template
                .variables
                .iter()
                .any(|variable| &variable.name == key)
            {
                return Err(VaultaError::invalid(format!(
                    "template `{}` has no variable `{key}`",
                    template.name
                )));
            }
        }
        let command = template::render(&template.content, &resolved)?;
        let assessment = crate::risk::classify(&command);
        Ok(ResolvedCommand {
            template_id: Some(template.id.clone()),
            name: template.name.clone(),
            command,
            shell: template.shell,
            risk: assessment.risk,
            risk_reasons: assessment.reasons,
            variables: resolved,
        })
    }

    /// Variables still missing for a template, with their definitions.
    pub fn template_variables(&self, id_or_prefix: &str) -> Result<Vec<TemplateVariable>> {
        Ok(self.store.find_template_by_prefix(id_or_prefix)?.variables)
    }

    pub fn clone_template(
        &self,
        id_or_prefix: &str,
        name: Option<String>,
    ) -> Result<CommandTemplate> {
        let mut template = self.store.find_template_by_prefix(id_or_prefix)?;
        template.id = new_id();
        template.name = name.unwrap_or_else(|| format!("{} copy", template.name));
        template.created_at = now();
        template.updated_at = template.created_at;
        template.usage_count = 0;
        template.last_used_at = None;
        self.store.insert_template(&template)?;
        Ok(template)
    }

    // ---- workflows ------------------------------------------------------

    pub fn add_workflow(&self, mut workflow: Workflow) -> Result<Workflow> {
        if workflow.id.is_empty() {
            workflow.id = new_id();
        }
        let stamp = now();
        workflow.created_at = stamp;
        workflow.updated_at = stamp;
        for (index, step) in workflow.steps.iter_mut().enumerate() {
            if step.id.is_empty() {
                step.id = new_id();
            }
            step.position = index as i64;
            step.risk = execution::command_risk(&step.command);
        }
        workflow.validate()?;
        self.store.insert_workflow(&workflow)?;
        Ok(workflow)
    }

    pub fn save_workflow(&self, mut workflow: Workflow) -> Result<Workflow> {
        for (index, step) in workflow.steps.iter_mut().enumerate() {
            if step.id.is_empty() {
                step.id = new_id();
            }
            step.position = index as i64;
            step.risk = execution::command_risk(&step.command);
        }
        workflow.updated_at = now();
        workflow.validate()?;
        self.store.update_workflow(&workflow)?;
        Ok(workflow)
    }

    pub fn get_workflow(&self, id_or_prefix: &str) -> Result<Workflow> {
        match self.store.find_workflow_by_prefix(id_or_prefix) {
            Ok(workflow) => Ok(workflow),
            Err(VaultaError::NotFound { .. }) => {
                let wanted = id_or_prefix.trim();
                let mut matches: Vec<Workflow> = self
                    .store
                    .list_workflows()?
                    .into_iter()
                    .filter(|workflow| workflow.name.eq_ignore_ascii_case(wanted))
                    .collect();
                match matches.len() {
                    0 => Err(VaultaError::not_found("workflow", id_or_prefix)),
                    1 => Ok(matches.pop().expect("one workflow")),
                    count => Err(VaultaError::Ambiguous {
                        id: id_or_prefix.to_string(),
                        candidates: count,
                    }),
                }
            }
            Err(error) => Err(error),
        }
    }

    pub fn delete_workflow(&self, id_or_prefix: &str) -> Result<Workflow> {
        let workflow = self.get_workflow(id_or_prefix)?;
        self.store.delete_workflow(&workflow.id)?;
        self.store.record_tombstone("workflow", &workflow.id)?;
        Ok(workflow)
    }

    pub fn list_workflows(&self) -> Result<Vec<Workflow>> {
        self.store.list_workflows()
    }

    pub fn workflow_runs(
        &self,
        workflow_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<WorkflowRun>> {
        self.store.list_workflow_runs(workflow_id, limit)
    }

    /// Execute all steps in order. The observer decides whether each step runs;
    /// nothing runs without that decision. The run is persisted locally.
    pub fn run_workflow(
        &self,
        id_or_prefix: &str,
        options: &WorkflowRunOptions,
        observer: &mut dyn WorkflowObserver,
    ) -> Result<WorkflowRun> {
        let workflow = self.get_workflow(id_or_prefix)?;
        workflow.validate()?;
        let steps = workflow.ordered_steps();
        let total = steps.len();
        let assigned_env = execution::parse_env(&options.env)?;
        let cancel = Arc::new(AtomicBool::new(false));
        let stamp = now();
        let mut run = WorkflowRun {
            id: new_id(),
            workflow_id: workflow.id.clone(),
            workflow_name: workflow.name.clone(),
            started_at: stamp,
            finished_at: None,
            status: RunStatus::Running,
            steps: Vec::new(),
        };
        observer.workflow_started(&workflow);

        let mut cancelled = false;
        let mut failed = false;
        let mut hard_stop = false;

        for (index, step) in steps.iter().enumerate() {
            let mut run_step = WorkflowRunStep {
                id: new_id(),
                run_id: run.id.clone(),
                step_id: step.id.clone(),
                position: index as i64,
                name: step.name.clone(),
                command: step.command.clone(),
                status: RunStatus::Skipped,
                exit_code: None,
                stdout: String::new(),
                stderr: String::new(),
                started_at: None,
                finished_at: None,
            };
            if hard_stop {
                run.steps.push(run_step);
                continue;
            }
            let step_risk = execution::command_risk(&step.command);
            observer.step_started(step, index, total);
            let decision = observer.confirm_step(step, index, step_risk);
            match decision {
                StepDecision::Cancel => {
                    cancelled = true;
                    hard_stop = true;
                    run.steps.push(run_step);
                    continue;
                }
                StepDecision::Skip => {
                    run.steps.push(run_step);
                    continue;
                }
                StepDecision::Run => {}
            }

            if !template::variable_names(&step.command)?.is_empty() {
                return Err(VaultaError::invalid(format!(
                    "workflow step `{}` still contains template variables; edit the step and provide concrete values",
                    step.name
                )));
            }

            let invocation = execution::plan(&step.command, options.shell);
            let invocation = match invocation {
                Ok(invocation) => invocation,
                Err(error) => {
                    run_step.status = RunStatus::Failed;
                    run_step.stderr = error.to_string();
                    run.steps.push(run_step);
                    observer.step_finished(
                        step,
                        &ExecResult {
                            command: step.command.clone(),
                            invocation_kind: "invalid",
                            exit_code: None,
                            success: false,
                            stdout: String::new(),
                            stderr: error.to_string(),
                            duration_ms: 0,
                            timed_out: false,
                            cancelled: false,
                        },
                    );
                    failed = true;
                    if !continue_after_error(&workflow, step) {
                        hard_stop = true;
                    }
                    continue;
                }
            };

            let mut env = assigned_env.clone();
            env.extend(execution::parse_env(&step.env)?);
            let exec_options = ExecOptions {
                shell: options.shell,
                cwd: step.cwd.as_ref().map(std::path::PathBuf::from),
                env,
                timeout: options.timeout,
                cancel: Some(Arc::clone(&cancel)),
                max_output_bytes: options.output_limit,
            };
            run_step.status = RunStatus::Running;
            run_step.started_at = Some(now());
            run.steps.push(run_step);
            let result = execution::execute(&invocation, &exec_options)?;
            let last = run.steps.last_mut().expect("step was just pushed");
            last.status = if result.cancelled {
                cancelled = true;
                RunStatus::Cancelled
            } else if result.success {
                RunStatus::Success
            } else {
                RunStatus::Failed
            };
            last.exit_code = result.exit_code;
            last.stdout = result.stdout.clone();
            last.stderr = result.stderr.clone();
            last.finished_at = Some(now());
            observer.step_finished(step, &result);
            if last.status == RunStatus::Failed {
                failed = true;
                if !continue_after_error(&workflow, step) {
                    hard_stop = true;
                }
            }
            if cancelled {
                hard_stop = true;
            }
            // Persist progress so a crash leaves an inspectable run.
            let _ = self.store.update_workflow_run(&run);
        }

        run.finished_at = Some(now());
        run.status = if cancelled {
            RunStatus::Cancelled
        } else if failed {
            RunStatus::Failed
        } else {
            RunStatus::Success
        };
        let _ = self.store.insert_workflow_run(&run);
        if let Ok(Some(mut stored)) = self.store.get_workflow(&workflow.id) {
            stored.last_run_at = run.finished_at;
            stored.last_status = Some(run.status);
            stored.updated_at = now();
            let _ = self.store.update_workflow(&stored);
        }
        observer.workflow_finished(&run);
        Ok(run)
    }

    // ---- projects -------------------------------------------------------

    pub fn ensure_project(&self, name: &str) -> Result<Project> {
        let name = name.trim();
        if name.is_empty() {
            return Err(VaultaError::invalid("project name cannot be empty"));
        }
        if let Some(project) = self.store.get_project_by_name(name)? {
            return Ok(project);
        }
        let stamp = now();
        let project = Project {
            id: new_id(),
            name: name.to_string(),
            description: String::new(),
            directory: None,
            technologies: Vec::new(),
            tags: Vec::new(),
            created_at: stamp,
            updated_at: stamp,
        };
        self.store.upsert_project(&project)?;
        Ok(project)
    }

    pub fn project_by_name(&self, name: &str) -> Result<Option<Project>> {
        self.store.get_project_by_name(name)
    }

    pub fn list_projects(&self) -> Result<Vec<Project>> {
        self.store.list_projects()
    }

    pub fn current_project(&self) -> Result<Option<Project>> {
        match self.store.get_setting(CURRENT_PROJECT_KEY)? {
            Some(name) => self.store.get_project_by_name(&name),
            None => Ok(None),
        }
    }

    pub fn set_current_project(&self, name: Option<&str>) -> Result<Option<Project>> {
        match name {
            None => {
                self.store.delete_setting(CURRENT_PROJECT_KEY)?;
                Ok(None)
            }
            Some(name) => {
                let project = self.ensure_project(name)?;
                self.store.set_setting(CURRENT_PROJECT_KEY, &project.name)?;
                Ok(Some(project))
            }
        }
    }

    pub fn project_for_directory(&self, directory: &str) -> Result<Option<Project>> {
        self.store.find_project_by_directory(directory)
    }

    pub fn device_id(&self) -> Result<String> {
        if let Some(id) = self.store.get_setting(DEVICE_ID_KEY)? {
            return Ok(id);
        }
        let id = new_id();
        self.store.set_setting(DEVICE_ID_KEY, &id)?;
        Ok(id)
    }

    // ---- capture --------------------------------------------------------

    pub fn ingest_capture(&self, input: CaptureInput) -> Result<CaptureOutcome> {
        let command = input.command.trim();
        if command.chars().count() < self.config.capture.min_length {
            return Ok(CaptureOutcome {
                stored: false,
                redacted: false,
                skipped_reason: Some("command is shorter than capture.min_length".to_string()),
            });
        }
        if let Some(reason) = self.excluded(command, input.cwd.as_deref()) {
            return Ok(CaptureOutcome {
                stored: false,
                redacted: false,
                skipped_reason: Some(reason),
            });
        }

        let mut redacted = false;
        let mut text = command.to_string();
        if self.config.capture.redact_secrets {
            let report = vaulta_security::Redactor::new().redact(&text)?;
            redacted = report.had_secrets();
            text = report.text;
            if redacted {
                // Redaction must never silently break storage.
                if text.trim().is_empty() {
                    return Ok(CaptureOutcome {
                        stored: false,
                        redacted: true,
                        skipped_reason: Some("everything in the command looked secret".to_string()),
                    });
                }
            }
        }
        let executed_at = input.executed_at.unwrap_or_else(now);
        let project = input.cwd.as_deref().and_then(|directory| {
            self.store
                .find_project_by_directory(directory)
                .ok()
                .flatten()
        });
        let entry = CapturedEntry {
            id: new_id(),
            command: text,
            shell: input.shell,
            cwd: input.cwd,
            executed_at,
            captured_at: now(),
            exit_code: input.exit_code,
            project_id: project.map(|project| project.id),
            redacted,
            status: CaptureStatus::New,
            promoted_command_id: None,
        };
        let stored = self.store.insert_capture(&entry)?;
        Ok(CaptureOutcome {
            stored,
            redacted,
            skipped_reason: if stored {
                None
            } else {
                Some("identical capture already recorded".to_string())
            },
        })
    }

    fn excluded(&self, command: &str, cwd: Option<&str>) -> Option<String> {
        if let Some(cwd) = cwd {
            for directory in &self.config.capture.exclude_directories {
                if cwd_path_matches(cwd, directory) {
                    return Some(format!("directory `{directory}` is excluded"));
                }
            }
        }
        for pattern in &self.config.capture.exclude_patterns {
            if let Ok(regex) = regex::Regex::new(pattern) {
                if regex.is_match(command) {
                    return Some(format!("command matches exclude pattern `{pattern}`"));
                }
            }
        }
        None
    }

    pub fn list_captures(
        &self,
        status: Option<CaptureStatus>,
        limit: usize,
    ) -> Result<Vec<CapturedEntry>> {
        self.store.list_captures(status, limit)
    }

    pub fn get_capture(&self, id_or_prefix: &str) -> Result<CapturedEntry> {
        self.store.find_capture_by_prefix(id_or_prefix)
    }

    pub fn promote_capture(&self, id_or_prefix: &str, name: Option<String>) -> Result<Command> {
        let capture = self.store.find_capture_by_prefix(id_or_prefix)?;
        if capture.status == CaptureStatus::Promoted {
            if let Some(command_id) = &capture.promoted_command_id {
                return self.store.find_command_by_prefix(command_id);
            }
        }
        let project_name = capture
            .project_id
            .as_deref()
            .and_then(|id| self.store.get_project(id).ok().flatten())
            .map(|project| project.name);
        let mut tags = vec![capture.shell.as_str().to_string(), "captured".to_string()];
        if let Some(project) = &project_name {
            tags.push(project.to_lowercase());
        }
        let result = self.add_command(NewCommand {
            command: capture.command.clone(),
            name,
            description: capture
                .cwd
                .as_ref()
                .map(|cwd| format!("Captured in {cwd}"))
                .unwrap_or_default(),
            shell: Some(capture.shell),
            source: CommandSource::Captured,
            projects: project_name.into_iter().collect(),
            tags,
            ..NewCommand::default()
        })?;
        self.store.set_capture_status(
            &capture.id,
            CaptureStatus::Promoted,
            Some(&result.command.id),
        )?;
        Ok(result.command)
    }

    pub fn ignore_capture(&self, id_or_prefix: &str) -> Result<()> {
        let capture = self.store.find_capture_by_prefix(id_or_prefix)?;
        self.store
            .set_capture_status(&capture.id, CaptureStatus::Ignored, None)
    }

    pub fn delete_capture(&self, id_or_prefix: &str) -> Result<()> {
        let capture = self.store.find_capture_by_prefix(id_or_prefix)?;
        self.store.delete_capture(&capture.id)?;
        self.store.record_tombstone("capture", &capture.id)
    }

    pub fn clear_captures(&self) -> Result<u64> {
        let captures = self.store.list_captures(None, 0)?;
        let mut removed = 0u64;
        for capture in captures {
            self.store.delete_capture(&capture.id)?;
            self.store.record_tombstone("capture", &capture.id)?;
            removed += 1;
        }
        Ok(removed)
    }

    // ---- portability ----------------------------------------------------

    pub fn snapshot(&self, include_captures: bool) -> Result<Snapshot> {
        self.store.snapshot(include_captures)
    }

    pub fn backup(&self, label: &str) -> Result<std::path::PathBuf> {
        self.paths.ensure()?;
        let path = self.paths.backup_path(label);
        self.store.backup_to(&path)?;
        Ok(path)
    }

    // ---- diagnostics ----------------------------------------------------

    pub fn doctor(&self) -> Result<Vec<DoctorCheck>> {
        let mut checks = Vec::new();
        let integrity = self.store.integrity_check()?;
        checks.push(DoctorCheck {
            name: "database integrity".to_string(),
            ok: integrity.ok,
            detail: if integrity.problems.is_empty() {
                format!(
                    "schema v{}, {} bytes, WAL {}, foreign keys {}",
                    integrity.schema_version,
                    integrity.db_size_bytes,
                    integrity.wal_enabled,
                    integrity.foreign_keys_enabled
                )
            } else {
                integrity.problems.join("; ")
            },
        });
        checks.push(DoctorCheck {
            name: "full-text index".to_string(),
            ok: integrity.fts_ready,
            detail: if integrity.fts_ready {
                "FTS5 index present".to_string()
            } else {
                "FTS5 index missing; run `vaulta doctor --repair`".to_string()
            },
        });
        let config_problem = self.config.validate().err().map(|error| error.to_string());
        checks.push(DoctorCheck {
            name: "configuration".to_string(),
            ok: config_problem.is_none(),
            detail: config_problem.unwrap_or_else(|| {
                format!(
                    "{} (default shell: {})",
                    self.paths.config_path.display(),
                    self.config.default_shell()
                )
            }),
        });
        let writable = self.paths.ensure().is_ok();
        checks.push(DoctorCheck {
            name: "data directory writable".to_string(),
            ok: writable,
            detail: self.paths.data_dir.display().to_string(),
        });
        checks.push(DoctorCheck {
            name: "capture".to_string(),
            ok: true,
            detail: if self.config.capture.enabled {
                format!(
                    "enabled{}",
                    if self.paths.capture_paused_marker.exists() {
                        " (paused)"
                    } else {
                        ""
                    }
                )
            } else {
                "disabled (opt-in with `vaulta capture enable`)".to_string()
            },
        });
        checks.push(DoctorCheck {
            name: "device identity".to_string(),
            ok: self.device_id().is_ok(),
            detail: self
                .device_id()
                .unwrap_or_else(|_| "unavailable".to_string()),
        });
        Ok(checks)
    }

    pub fn integrity_check(&self) -> Result<crate::repo::IntegrityReport> {
        self.store.integrity_check()
    }

    pub fn export_snapshot_json(&self, include_captures: bool) -> Result<String> {
        Ok(serde_json::to_string_pretty(
            &self.store.snapshot(include_captures)?,
        )?)
    }

    pub fn usage_history(&self, id_or_prefix: &str, limit: usize) -> Result<Vec<UsageEvent>> {
        let command = self.store.find_command_by_prefix(id_or_prefix)?;
        self.store.usage_for(&command.id, limit)
    }

    pub fn relative_time(&self, value: chrono::DateTime<Utc>) -> String {
        time::relative(value)
    }
}

fn continue_after_error(workflow: &Workflow, step: &WorkflowStep) -> bool {
    step.continue_on_error.unwrap_or(workflow.continue_on_error)
}

fn cwd_path_matches(cwd: &str, excluded: &str) -> bool {
    let normalize = |value: &str| {
        value
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let cwd = normalize(cwd);
    let excluded = normalize(excluded);
    if excluded.is_empty() {
        return false;
    }
    cwd == excluded || cwd.starts_with(&format!("{excluded}/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn excluded_directories_match_prefixes() {
        assert!(cwd_path_matches(
            "C:\\work\\secret\\app",
            "c:\\work\\secret"
        ));
        assert!(!cwd_path_matches("C:\\work\\public", "c:\\work\\secret"));
    }

    #[test]
    fn workflow_continue_policy_prefers_step_override() {
        let mut workflow = Workflow {
            id: "w".into(),
            name: "w".into(),
            description: String::new(),
            continue_on_error: false,
            created_at: now(),
            updated_at: now(),
            last_run_at: None,
            last_status: None,
            steps: vec![],
        };
        let mut step = WorkflowStep {
            id: "s".into(),
            position: 0,
            name: "s".into(),
            command: "true".into(),
            template_id: None,
            description: String::new(),
            cwd: None,
            env: vec![],
            confirm: true,
            continue_on_error: Some(true),
            risk: Risk::Normal,
        };
        assert!(continue_after_error(&workflow, &step));
        workflow.continue_on_error = true;
        step.continue_on_error = None;
        assert!(continue_after_error(&workflow, &step));
    }
}
