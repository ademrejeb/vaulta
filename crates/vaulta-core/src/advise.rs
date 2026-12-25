//! Procedural intelligence: turn a task description into one compact, read-only
//! context bundle for an agent.
//!
//! Selection is deterministic and lexical: shared informative tokens between
//! the task (plus project/technology context) and saved metadata. No model
//! calls, no randomness, and nothing is ever executed.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::detect;
use crate::errors::{Result, VaultaError};
use crate::models::{Command, CommandSource, CommandTemplate, Risk, Workflow};
use crate::search::{SearchQuery, SortBy};
use crate::service::Vaulta;
use crate::time;

pub const SCHEMA: &str = "vaulta.advise/v1";
pub const DEFAULT_BUDGET: usize = 1200;
pub const DEFAULT_LIMIT: usize = 5;
pub const MAX_TEMPLATES: usize = 3;
pub const STALE_DAYS: i64 = 180;

/// Mild preference for a command that belongs to the requested project.
const PROJECT_MATCH_BOOST: f64 = 0.05;

const STOPWORDS: &[&str] = &[
    "a", "about", "after", "an", "and", "are", "as", "at", "be", "been", "being", "before", "but",
    "by", "can", "could", "did", "do", "does", "for", "from", "here", "how", "i", "if", "in",
    "into", "is", "it", "its", "just", "me", "my", "need", "no", "not", "of", "on", "onto", "or",
    "our", "over", "please", "should", "so", "than", "that", "the", "then", "there", "these",
    "this", "those", "to", "under", "use", "using", "want", "was", "we", "were", "what", "when",
    "where", "which", "who", "why", "will", "with", "would", "yes", "you", "your",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdviseBundle {
    pub schema: String,
    pub task: String,
    pub project: Option<String>,
    pub summary: String,
    pub workflow: Option<AdvisedWorkflow>,
    pub commands: Vec<AdvisedCommand>,
    pub templates: Vec<AdvisedTemplate>,
    pub warnings: Vec<String>,
    pub suggested_next: Vec<String>,
    pub truncated: bool,
    pub estimated_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdvisedWorkflow {
    pub id: String,
    pub name: String,
    pub score: f64,
    pub steps: Vec<AdvisedStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdvisedStep {
    pub name: String,
    pub command: String,
    pub risk: Risk,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdvisedCommand {
    pub id: String,
    pub name: String,
    pub command: String,
    pub description: String,
    pub risk: Risk,
    pub score: f64,
    pub reasons: Vec<String>,
    pub usage_count: i64,
    pub last_used_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdvisedTemplate {
    pub id: String,
    pub name: String,
    pub content: String,
    pub score: f64,
    pub variables: Vec<AdvisedVariable>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AdvisedVariable {
    pub name: String,
    pub required: bool,
    pub default: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AdviseOptions {
    pub task: String,
    pub project: Option<String>,
    pub technology: Option<String>,
    pub cwd: Option<PathBuf>,
    pub budget: usize,
    pub limit: usize,
}

impl AdviseOptions {
    pub fn new(task: impl Into<String>) -> Self {
        Self {
            task: task.into(),
            project: None,
            technology: None,
            cwd: None,
            budget: DEFAULT_BUDGET,
            limit: DEFAULT_LIMIT,
        }
    }
}

/// A command candidate prepared by search (or directly by a caller/testing).
#[derive(Debug, Clone)]
pub struct CommandCandidate {
    pub command: Command,
    pub score: f64,
    pub reasons: Vec<String>,
}

/// Everything the pure builder needs.
pub struct AdviseRequest<'a> {
    pub task: &'a str,
    pub project: Option<&'a str>,
    pub technology: Option<&'a str>,
    pub budget: usize,
    pub limit: usize,
    pub commands: Vec<CommandCandidate>,
    pub templates: &'a [CommandTemplate],
    pub workflows: &'a [Workflow],
    pub base_warnings: Vec<String>,
}

/// Lowercase alphanumeric tokens, deduplicated and sorted, dropping short
/// tokens and common English stopwords.
pub fn tokenize(text: &str) -> Vec<String> {
    let mut set = BTreeSet::new();
    let mut current = String::new();
    for ch in text.to_lowercase().chars() {
        if ch.is_alphanumeric() {
            current.push(ch);
        } else if !current.is_empty() {
            push_token(&mut set, &current);
            current.clear();
        }
    }
    if !current.is_empty() {
        push_token(&mut set, &current);
    }
    set.into_iter().collect()
}

fn push_token(set: &mut BTreeSet<String>, token: &str) {
    if token.chars().count() < 2 || is_stopword(token) {
        return;
    }
    set.insert(token.to_string());
}

fn is_stopword(token: &str) -> bool {
    STOPWORDS.contains(&token)
}

fn token_set(text: &str) -> BTreeSet<String> {
    tokenize(text).into_iter().collect()
}

fn shared_tokens(query: &BTreeSet<String>, text: &str) -> Vec<String> {
    tokenize(text)
        .into_iter()
        .filter(|token| query.contains(token))
        .collect()
}

fn context_tokens(task: &str, project: Option<&str>, technology: Option<&str>) -> BTreeSet<String> {
    let mut tokens = token_set(task);
    if let Some(project) = project {
        tokens.extend(token_set(project));
    }
    if let Some(technology) = technology {
        tokens.extend(token_set(technology));
    }
    tokens
}

fn command_text(command: &Command) -> String {
    let mut text = String::new();
    for part in [
        command.name.as_str(),
        command.command.as_str(),
        command.description.as_str(),
        command.category.as_str(),
    ] {
        text.push_str(part);
        text.push(' ');
    }
    for value in command
        .tags
        .iter()
        .chain(command.technologies.iter())
        .chain(command.projects.iter())
    {
        text.push_str(value);
        text.push(' ');
    }
    text
}

fn template_text(template: &CommandTemplate) -> String {
    let mut text = String::new();
    for part in [
        template.name.as_str(),
        template.description.as_str(),
        template.content.as_str(),
    ] {
        text.push_str(part);
        text.push(' ');
    }
    for value in template
        .tags
        .iter()
        .chain(template.technologies.iter())
        .chain(template.variables.iter().map(|variable| &variable.name))
    {
        text.push_str(value);
        text.push(' ');
    }
    text
}

fn workflow_text(workflow: &Workflow) -> String {
    let mut text = String::new();
    for part in [workflow.name.as_str(), workflow.description.as_str()] {
        text.push_str(part);
        text.push(' ');
    }
    for step in workflow.ordered_steps() {
        text.push_str(&step.name);
        text.push(' ');
        text.push_str(&step.command);
        text.push(' ');
        text.push_str(&step.description);
        text.push(' ');
    }
    text
}

fn project_matches(command: &Command, project: &str) -> bool {
    command
        .projects
        .iter()
        .any(|value| value.eq_ignore_ascii_case(project))
}

fn sort_commands(candidates: &mut [CommandCandidate]) {
    candidates.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.command.favorite.cmp(&a.command.favorite))
            .then_with(|| b.command.usage_count.cmp(&a.command.usage_count))
            .then_with(|| b.command.last_used_at.cmp(&a.command.last_used_at))
            .then_with(|| a.command.id.cmp(&b.command.id))
    });
}

fn rank_commands(
    candidates: Vec<CommandCandidate>,
    project: Option<&str>,
    query: &BTreeSet<String>,
) -> Vec<CommandCandidate> {
    let mut by_id: BTreeMap<String, CommandCandidate> = BTreeMap::new();
    for mut candidate in candidates {
        if let Some(project) = project {
            if project_matches(&candidate.command, project) {
                candidate.score += PROJECT_MATCH_BOOST;
                let reason = format!("project: {project}");
                if !candidate.reasons.contains(&reason) {
                    candidate.reasons.push(reason);
                }
            }
        }
        if candidate.reasons.is_empty() {
            let shared = shared_tokens(query, &command_text(&candidate.command));
            if !shared.is_empty() {
                candidate
                    .reasons
                    .push(format!("shared terms: {}", shared.join(", ")));
            }
        }
        if candidate.reasons.is_empty() {
            candidate
                .reasons
                .push(format!("relevance score {:.2}", candidate.score));
        }
        match by_id.get(&candidate.command.id) {
            Some(existing) if existing.score >= candidate.score => {}
            _ => {
                by_id.insert(candidate.command.id.clone(), candidate);
            }
        }
    }
    let mut ranked: Vec<CommandCandidate> = by_id.into_values().collect();
    sort_commands(&mut ranked);
    ranked
}

fn select_workflow(
    workflows: &[Workflow],
    query: &BTreeSet<String>,
    top_command_tokens: &BTreeSet<String>,
) -> Option<AdvisedWorkflow> {
    let mut best: Option<(f64, Option<DateTime<Utc>>, &Workflow)> = None;
    for workflow in workflows {
        let text = workflow_text(workflow);
        let mut matched: BTreeSet<String> = shared_tokens(query, &text).into_iter().collect();
        if !top_command_tokens.is_empty() {
            let text_tokens = token_set(&text);
            for token in text_tokens {
                if top_command_tokens.contains(&token) {
                    matched.insert(token);
                }
            }
        }
        if matched.is_empty() {
            continue;
        }
        let score = matched.len() as f64;
        let replace = match &best {
            None => true,
            Some((best_score, best_last_run, best_workflow)) => {
                score > *best_score
                    || (score == *best_score
                        && (workflow.last_run_at > *best_last_run
                            || (workflow.last_run_at == *best_last_run
                                && workflow.id < best_workflow.id)))
            }
        };
        if replace {
            best = Some((score, workflow.last_run_at, workflow));
        }
    }
    best.map(|(score, _, workflow)| {
        let steps = workflow
            .ordered_steps()
            .into_iter()
            .map(|step| AdvisedStep {
                name: step.name.clone(),
                command: step.command.clone(),
                risk: step.risk,
            })
            .collect();
        AdvisedWorkflow {
            id: workflow.id.clone(),
            name: workflow.name.clone(),
            score,
            steps,
        }
    })
}

fn is_pure_duplicate(command: &Command, workflow: &AdvisedWorkflow) -> bool {
    // A command that repeats a workflow step with the same label and no extra
    // context would only waste tokens.
    let no_extra_context = command.description.trim().is_empty()
        && command.explanation.trim().is_empty()
        && command.notes.trim().is_empty()
        && command.tags.is_empty()
        && command.technologies.is_empty()
        && command.usage_count == 0
        && !command.favorite;
    no_extra_context
        && workflow.steps.iter().any(|step| {
            command
                .command
                .trim()
                .eq_ignore_ascii_case(step.command.trim())
                && command.name.trim().eq_ignore_ascii_case(step.name.trim())
        })
}

fn to_advised_command(candidate: CommandCandidate) -> AdvisedCommand {
    let command = candidate.command;
    AdvisedCommand {
        id: command.id,
        name: command.name,
        command: command.command,
        description: command.description,
        risk: command.risk,
        score: candidate.score,
        reasons: candidate.reasons,
        usage_count: command.usage_count,
        last_used_at: command.last_used_at,
    }
}

fn select_templates(
    templates: &[CommandTemplate],
    query: &BTreeSet<String>,
) -> Vec<AdvisedTemplate> {
    let mut scored: Vec<(f64, &CommandTemplate)> = templates
        .iter()
        .filter_map(|template| {
            let matched = shared_tokens(query, &template_text(template));
            if matched.is_empty() {
                None
            } else {
                Some((matched.len() as f64, template))
            }
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| b.1.favorite.cmp(&a.1.favorite))
            .then_with(|| b.1.usage_count.cmp(&a.1.usage_count))
            .then_with(|| b.1.last_used_at.cmp(&a.1.last_used_at))
            .then_with(|| a.1.id.cmp(&b.1.id))
    });
    scored
        .into_iter()
        .take(MAX_TEMPLATES)
        .map(|(score, template)| AdvisedTemplate {
            id: template.id.clone(),
            name: template.name.clone(),
            content: template.content.clone(),
            score,
            variables: template
                .variables
                .iter()
                .map(|variable| AdvisedVariable {
                    name: variable.name.clone(),
                    required: variable.required,
                    default: variable.default.clone(),
                })
                .collect(),
        })
        .collect()
}

struct Selection {
    workflow: Option<AdvisedWorkflow>,
    commands: Vec<AdvisedCommand>,
    templates: Vec<AdvisedTemplate>,
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

fn detected_key(command: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in command.trim().to_ascii_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn truncate_chars(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        text.to_string()
    } else {
        let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
        result.push('…');
        result
    }
}

fn quote_arg(value: &str) -> String {
    let text = truncate_chars(value.trim(), 80);
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn build_summary(selection: &Selection, task: &str) -> String {
    let task = truncate_chars(task.trim(), 80);
    let command_count = selection.commands.len();
    let template_count = selection.templates.len();
    if selection.workflow.is_none() && command_count == 0 && template_count == 0 {
        return format!("No saved commands, templates, or workflows matched \"{task}\".");
    }
    let mut parts = Vec::new();
    if let Some(workflow) = &selection.workflow {
        parts.push(format!(
            "workflow \"{}\" ({} steps)",
            workflow.name,
            workflow.steps.len()
        ));
    }
    if command_count > 0 {
        parts.push(format!(
            "{command_count} command{}",
            if command_count == 1 { "" } else { "s" }
        ));
    }
    if template_count > 0 {
        parts.push(format!(
            "{template_count} template{}",
            if template_count == 1 { "" } else { "s" }
        ));
    }
    format!("Found {} for \"{task}\".", parts.join(", "))
}

fn build_warnings(selection: &Selection, base_warnings: &[String]) -> Vec<String> {
    let mut warnings: Vec<String> = Vec::new();
    let mut push = |warning: String| {
        if !warnings.contains(&warning) {
            warnings.push(warning);
        }
    };
    for warning in base_warnings {
        push(warning.clone());
    }
    if selection.workflow.is_none()
        && selection.commands.is_empty()
        && selection.templates.is_empty()
    {
        push("no matching commands, templates, or workflows found".to_string());
    }
    if let Some(workflow) = &selection.workflow {
        for step in &workflow.steps {
            match step.risk {
                Risk::Elevated => push(format!(
                    "workflow \"{}\" step \"{}\" is elevated risk",
                    workflow.name, step.name
                )),
                Risk::Destructive => push(format!(
                    "workflow \"{}\" step \"{}\" is destructive risk",
                    workflow.name, step.name
                )),
                Risk::Unknown => push(format!(
                    "workflow \"{}\" step \"{}\" has unknown risk",
                    workflow.name, step.name
                )),
                Risk::Informational | Risk::Normal => {}
            }
        }
    }
    let now = time::now();
    for command in &selection.commands {
        match command.risk {
            Risk::Elevated => push(format!("command \"{}\" is elevated risk", command.name)),
            Risk::Destructive => push(format!("command \"{}\" is destructive risk", command.name)),
            Risk::Unknown => push(format!("command \"{}\" has unknown risk", command.name)),
            Risk::Informational | Risk::Normal => {}
        }
        if command.usage_count == 0 && !command.id.starts_with("detected:") {
            push(format!("command \"{}\" has never been used", command.name));
        } else if let Some(last_used) = command.last_used_at {
            if (now - last_used).num_days() > STALE_DAYS {
                push(format!(
                    "command \"{}\" was last used over {STALE_DAYS} days ago",
                    command.name
                ));
            }
        }
    }
    for template in &selection.templates {
        let missing: Vec<&str> = template
            .variables
            .iter()
            .filter(|variable| variable.required && variable.default.is_none())
            .map(|variable| variable.name.as_str())
            .collect();
        if !missing.is_empty() {
            push(format!(
                "template \"{}\" requires values for: {}",
                template.name,
                missing.join(", ")
            ));
        }
    }
    warnings
}

fn push_unique(target: &mut Vec<String>, value: String) {
    if !target.contains(&value) {
        target.push(value);
    }
}

fn build_suggested_next(
    selection: &Selection,
    query_tokens: &BTreeSet<String>,
    task: &str,
) -> Vec<String> {
    let mut next = Vec::new();
    if let Some(workflow) = &selection.workflow {
        push_unique(
            &mut next,
            format!("vaulta workflow show {}", short_id(&workflow.id)),
        );
    }
    for command in selection.commands.iter().take(2) {
        if command.id.starts_with("detected:") {
            push_unique(&mut next, "vaulta auto".to_string());
        } else {
            push_unique(&mut next, format!("vaulta show {}", short_id(&command.id)));
        }
    }
    if let Some(template) = selection.templates.first() {
        push_unique(
            &mut next,
            format!("vaulta template use {} --print", short_id(&template.id)),
        );
    }
    if query_tokens.len() > 3 {
        let narrower: Vec<&str> = query_tokens.iter().take(3).map(String::as_str).collect();
        push_unique(
            &mut next,
            format!("vaulta advise {} --json", quote_arg(&narrower.join(" "))),
        );
    }
    if next.is_empty() {
        push_unique(
            &mut next,
            format!("vaulta search {} --json", quote_arg(task)),
        );
    }
    next
}

fn assemble(
    selection: &Selection,
    task: &str,
    project: Option<&str>,
    base_warnings: &[String],
    query_tokens: &BTreeSet<String>,
    truncated: bool,
) -> AdviseBundle {
    AdviseBundle {
        schema: SCHEMA.to_string(),
        task: task.trim().to_string(),
        project: project.map(ToString::to_string),
        summary: build_summary(selection, task),
        workflow: selection.workflow.clone(),
        commands: selection.commands.clone(),
        templates: selection.templates.clone(),
        warnings: build_warnings(selection, base_warnings),
        suggested_next: build_suggested_next(selection, query_tokens, task),
        truncated,
        estimated_tokens: 0,
    }
}

/// Approximate tokens for a bundle: `ceil(chars / 4)` over compact JSON.
pub fn estimate_tokens(bundle: &AdviseBundle) -> usize {
    match serde_json::to_string(bundle) {
        Ok(serialized) => serialized.chars().count().div_ceil(4),
        Err(_) => 0,
    }
}

fn refresh_estimate(bundle: &mut AdviseBundle) -> usize {
    bundle.estimated_tokens = 0;
    let mut estimate = estimate_tokens(bundle);
    for _ in 0..4 {
        bundle.estimated_tokens = estimate as u64;
        let next = estimate_tokens(bundle);
        if next == estimate {
            break;
        }
        estimate = next;
    }
    bundle.estimated_tokens = estimate as u64;
    estimate
}

/// Pure builder: rank, assemble, then trim (templates, commands, workflow
/// steps, warnings, suggestions) until the token budget is met.
pub fn build_bundle(request: AdviseRequest<'_>) -> AdviseBundle {
    let task = request.task.trim();
    let budget = request.budget.max(1);
    let limit = request.limit.clamp(1, 50);
    let query_tokens = context_tokens(task, request.project, request.technology);

    let mut ranked = rank_commands(request.commands, request.project, &query_tokens);
    let top_command_tokens = ranked
        .first()
        .map(|candidate| token_set(&command_text(&candidate.command)))
        .unwrap_or_default();
    let workflow = select_workflow(request.workflows, &query_tokens, &top_command_tokens);
    if let Some(workflow) = &workflow {
        ranked.retain(|candidate| !is_pure_duplicate(&candidate.command, workflow));
    }
    ranked.truncate(limit);
    let commands: Vec<AdvisedCommand> = ranked.into_iter().map(to_advised_command).collect();
    let templates = select_templates(request.templates, &query_tokens);

    let mut selection = Selection {
        workflow,
        commands,
        templates,
    };
    let mut truncated = false;

    loop {
        let mut bundle = assemble(
            &selection,
            task,
            request.project,
            &request.base_warnings,
            &query_tokens,
            truncated,
        );
        if refresh_estimate(&mut bundle) <= budget {
            return bundle;
        }
        if selection.templates.pop().is_some() {
            truncated = true;
            continue;
        }
        if selection.commands.pop().is_some() {
            truncated = true;
            continue;
        }
        if let Some(workflow) = selection.workflow.as_mut() {
            workflow.steps.pop();
            if workflow.steps.is_empty() {
                selection.workflow = None;
            }
            truncated = true;
            continue;
        }
        // Final fallbacks: drop optional warnings, then extra suggestions.
        while !bundle.warnings.is_empty() {
            bundle.warnings.pop();
            truncated = true;
            if refresh_estimate(&mut bundle) <= budget {
                break;
            }
        }
        if refresh_estimate(&mut bundle) > budget {
            while bundle.suggested_next.len() > 1 {
                bundle.suggested_next.pop();
                truncated = true;
                if refresh_estimate(&mut bundle) <= budget {
                    break;
                }
            }
        }
        bundle.truncated = truncated;
        refresh_estimate(&mut bundle);
        return bundle;
    }
}

impl Vaulta {
    /// Read-only advice for a task. Never executes anything.
    pub fn advise(&self, options: &AdviseOptions) -> Result<AdviseBundle> {
        let task = options.task.trim();
        if task.is_empty() {
            return Err(VaultaError::invalid("advise task cannot be empty"));
        }
        let limit = options.limit.clamp(1, 50);
        let fetch = limit.saturating_mul(4).clamp(20, 100);
        let mut base_warnings = Vec::new();
        let workspace = options.cwd.as_deref().and_then(detect::detect);
        let effective_project = options
            .project
            .clone()
            .or_else(|| workspace.as_ref().map(|ctx| ctx.name.clone()));
        let effective_technology = options.technology.clone();
        let query = SearchQuery {
            text: task.to_string(),
            project: effective_project.clone(),
            technology: effective_technology.clone(),
            sort: SortBy::Relevance,
            limit: fetch,
            ..SearchQuery::default()
        };
        let mut response = self.search(&query)?;
        if response.hits.is_empty() && (query.project.is_some() || query.technology.is_some()) {
            // Distinguish a real project/technology mismatch from a genuine
            // no-match: retry broader filters and report what happened.
            let mut attempts: Vec<(SearchQuery, String)> = Vec::new();
            match (&effective_project, &effective_technology) {
                (Some(project), Some(tech)) => {
                    let mut project_only = query.clone();
                    project_only.technology = None;
                    attempts.push((
                        project_only,
                        format!(
                            "technology mismatch: no commands matched technology \"{tech}\" in project \"{project}\""
                        ),
                    ));
                    let mut unfiltered = query.clone();
                    unfiltered.project = None;
                    unfiltered.technology = None;
                    attempts.push((
                        unfiltered,
                        format!(
                            "project mismatch: no commands matched project \"{project}\"; showing matches from other projects"
                        ),
                    ));
                }
                (Some(project), None) => {
                    let mut unfiltered = query.clone();
                    unfiltered.project = None;
                    attempts.push((
                        unfiltered,
                        format!(
                            "project mismatch: no commands matched project \"{project}\"; showing matches from other projects"
                        ),
                    ));
                }
                (None, Some(tech)) => {
                    let mut unfiltered = query.clone();
                    unfiltered.technology = None;
                    attempts.push((
                        unfiltered,
                        format!(
                            "technology mismatch: no commands matched technology \"{tech}\"; showing other matches"
                        ),
                    ));
                }
                (None, None) => {}
            }
            for (candidate_query, warning) in attempts {
                let candidate = self.search(&candidate_query)?;
                if !candidate.hits.is_empty() {
                    base_warnings.push(warning);
                    response = candidate;
                    break;
                }
            }
        }
        let mut commands: Vec<CommandCandidate> = response
            .hits
            .into_iter()
            .map(|hit| CommandCandidate {
                command: hit.command,
                score: hit.score,
                reasons: hit.reasons,
            })
            .collect();
        // Surface matching detected workspace commands when not already saved.
        if let Some(ctx) = &workspace {
            let query_tokens = context_tokens(
                task,
                effective_project.as_deref(),
                effective_technology.as_deref(),
            );
            let existing_texts: BTreeSet<String> = commands
                .iter()
                .map(|c| c.command.command.trim().to_ascii_lowercase())
                .collect();
            let now = time::now();
            for detected in &ctx.commands {
                let key = detected.command.trim().to_ascii_lowercase();
                if existing_texts.contains(&key) {
                    continue;
                }
                let synthetic = Command {
                    id: format!("detected:{}", short_id(&detected_key(&detected.command))),
                    name: detected.name.clone(),
                    command: detected.command.clone(),
                    description: detected.description.clone(),
                    explanation: String::new(),
                    category: detected.category.clone(),
                    shell: None,
                    cwd: Some(ctx.root.to_string_lossy().to_string()),
                    env: Vec::new(),
                    example: String::new(),
                    notes: String::new(),
                    tags: detected.tags.clone(),
                    technologies: detected.technologies.clone(),
                    projects: vec![ctx.name.clone()],
                    risk: detected.risk,
                    source: CommandSource::Imported,
                    favorite: false,
                    usage_count: 0,
                    created_at: now,
                    updated_at: now,
                    last_used_at: None,
                };
                let task_tokens = token_set(task);
                let cmd_tokens = token_set(&command_text(&synthetic));
                let shared: Vec<String> = task_tokens
                    .iter()
                    .filter(|t| {
                        cmd_tokens.iter().any(|c| {
                            c == *t
                                || (t.len() >= 4
                                    && c.len() >= 4
                                    && (t.starts_with(c.as_str()) || c.starts_with(t.as_str())))
                        })
                    })
                    .cloned()
                    .collect();
                if shared.is_empty() && !query_tokens.is_empty() {
                    continue;
                }
                let score = (shared.len() as f64) * 0.4 + 0.1;
                let reason = if shared.is_empty() {
                    format!("detected in {}", detected.source)
                } else {
                    format!("detected in {} ({})", detected.source, shared.join(", "))
                };
                commands.push(CommandCandidate {
                    command: synthetic,
                    score,
                    reasons: vec![reason],
                });
            }
        }
        let templates = self.list_templates()?;
        let workflows = self.list_workflows()?;
        Ok(build_bundle(AdviseRequest {
            task,
            project: effective_project.as_deref(),
            technology: effective_technology.as_deref(),
            budget: options.budget,
            limit: options.limit,
            commands,
            templates: &templates,
            workflows: &workflows,
            base_warnings,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{CommandSource, TemplateVariable, WorkflowStep};

    fn timestamp(seconds: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(seconds, 0).expect("valid timestamp")
    }

    fn command(id: &str, name: &str, text: &str, description: &str) -> Command {
        Command {
            id: id.to_string(),
            name: name.to_string(),
            command: text.to_string(),
            description: description.to_string(),
            explanation: String::new(),
            category: "general".to_string(),
            shell: None,
            cwd: None,
            env: Vec::new(),
            example: String::new(),
            notes: String::new(),
            tags: Vec::new(),
            technologies: Vec::new(),
            projects: Vec::new(),
            risk: Risk::Normal,
            source: CommandSource::Manual,
            favorite: false,
            usage_count: 0,
            created_at: timestamp(1_700_000_000),
            updated_at: timestamp(1_700_000_000),
            last_used_at: None,
        }
    }

    fn template(
        id: &str,
        name: &str,
        content: &str,
        variables: Vec<TemplateVariable>,
    ) -> CommandTemplate {
        CommandTemplate {
            id: id.to_string(),
            name: name.to_string(),
            content: content.to_string(),
            description: String::new(),
            category: "general".to_string(),
            shell: None,
            variables,
            tags: Vec::new(),
            technologies: Vec::new(),
            favorite: false,
            usage_count: 0,
            created_at: timestamp(1_700_000_000),
            updated_at: timestamp(1_700_000_000),
            last_used_at: None,
        }
    }

    fn workflow(id: &str, name: &str, steps: &[(&str, &str)]) -> Workflow {
        Workflow {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            continue_on_error: false,
            created_at: timestamp(1_700_000_000),
            updated_at: timestamp(1_700_000_000),
            last_run_at: None,
            last_status: None,
            steps: steps
                .iter()
                .enumerate()
                .map(|(index, (name, command))| WorkflowStep {
                    id: format!("{id}-step-{index}"),
                    position: index as i64,
                    name: name.to_string(),
                    command: command.to_string(),
                    template_id: None,
                    description: String::new(),
                    cwd: None,
                    env: Vec::new(),
                    confirm: true,
                    continue_on_error: None,
                    risk: Risk::Normal,
                })
                .collect(),
        }
    }

    fn candidate(command: Command, score: f64) -> CommandCandidate {
        CommandCandidate {
            command,
            score,
            reasons: Vec::new(),
        }
    }

    #[test]
    fn tokenizer_is_lowercase_deterministic_and_drops_stopwords() {
        assert_eq!(
            tokenize("How to Rebuild Docker-Compose Containers!"),
            vec!["compose", "containers", "docker", "rebuild"]
        );
        assert_eq!(tokenize("a an is to of the"), Vec::<String>::new());
        assert_eq!(
            tokenize("rebuild_docker rebuild docker"),
            vec!["docker", "rebuild"]
        );
    }

    #[test]
    fn lexical_scoring_requires_real_overlap_and_prefers_project() {
        let mut docker = command(
            "b",
            "Rebuild stack",
            "docker compose up -d --build",
            "rebuild docker",
        );
        docker.projects = vec!["Techverse".to_string()];
        let other = command(
            "a",
            "Undo commit",
            "git reset --soft HEAD~1",
            "undo last commit",
        );
        let workflow_ok = workflow(
            "wf1",
            "Rebuild docker stack",
            &[("Up", "docker compose up -d --build")],
        );
        let workflow_unrelated =
            workflow("wf2", "Git undo", &[("Undo", "git reset --soft HEAD~1")]);
        let templates = vec![
            template(
                "t1",
                "Docker logs",
                "docker logs -f {{container}}",
                vec![TemplateVariable::new("container")],
            ),
            template(
                "t2",
                "Git show",
                "git show {{rev}}",
                vec![TemplateVariable::new("rev")],
            ),
        ];
        let bundle = build_bundle(AdviseRequest {
            task: "rebuild docker",
            project: Some("Techverse"),
            technology: None,
            budget: 1200,
            limit: 5,
            commands: vec![candidate(other, 1.0), candidate(docker, 1.0)],
            templates: &templates,
            workflows: &[workflow_unrelated, workflow_ok],
            base_warnings: Vec::new(),
        });

        assert_eq!(bundle.schema, SCHEMA);
        assert_eq!(bundle.project.as_deref(), Some("Techverse"));
        assert_eq!(bundle.commands[0].name, "Rebuild stack");
        assert!(bundle.commands[0].score > bundle.commands[1].score);
        assert!(bundle.commands[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("project: Techverse")));
        assert_eq!(
            bundle.workflow.as_ref().unwrap().name,
            "Rebuild docker stack"
        );
        assert_eq!(bundle.templates.len(), 1);
        assert_eq!(bundle.templates[0].name, "Docker logs");
        assert_eq!(bundle.templates[0].variables[0].name, "container");
        assert!(bundle.templates[0].variables[0].required);
        assert!(bundle
            .warnings
            .iter()
            .any(|warning| warning.contains("requires values for: container")));
        assert!(bundle
            .suggested_next
            .iter()
            .any(|item| item.contains("workflow show")));
        assert!(bundle
            .suggested_next
            .iter()
            .any(|item| item.starts_with("vaulta show ")));
        assert!(bundle
            .suggested_next
            .iter()
            .any(|item| item.contains("template use")));
        assert!(!bundle.truncated);
    }

    #[test]
    fn workflow_is_null_without_overlap_and_pure_duplicate_commands_are_dropped() {
        let standalone = workflow("wf1", "Smoke", &[("Version", "git --version")]);
        let dup = command("dup", "Version", "git --version", "");
        let unrelated = command("other", "Docker", "docker ps", "list containers");
        let bundle = build_bundle(AdviseRequest {
            task: "check version",
            project: None,
            technology: None,
            budget: 1200,
            limit: 5,
            commands: vec![candidate(dup, 2.0), candidate(unrelated, 1.0)],
            templates: &[],
            workflows: &[standalone],
            base_warnings: Vec::new(),
        });
        assert_eq!(bundle.workflow.as_ref().unwrap().name, "Smoke");
        // The duplicate command carries no extra context and repeats a step.
        assert!(bundle.commands.iter().all(|item| item.id != "dup"));
        assert!(bundle.commands.iter().any(|item| item.id == "other"));
    }

    #[test]
    fn budget_trims_templates_then_commands_and_keeps_schema() {
        let commands: Vec<CommandCandidate> = (0..5)
            .map(|index| {
                candidate(
                    command(
                        &format!("cmd-{index}"),
                        &format!("Docker rebuild {index}"),
                        "docker compose up -d --build --pull always",
                        "Rebuild the docker compose stack with a long descriptive note",
                    ),
                    10.0 - index as f64,
                )
            })
            .collect();
        let templates: Vec<CommandTemplate> = (0..3)
            .map(|index| {
                template(
                    &format!("tmpl-{index}"),
                    &format!("Docker template {index}"),
                    "docker logs -f {{container}} --tail {{lines}}",
                    vec![
                        TemplateVariable::new("container"),
                        TemplateVariable::new("lines"),
                    ],
                )
            })
            .collect();
        let workflows = vec![workflow(
            "wf-budget",
            "Docker rebuild",
            &[
                ("Build", "docker compose build"),
                ("Up", "docker compose up -d"),
                ("Logs", "docker compose logs -f"),
            ],
        )];

        let full = build_bundle(AdviseRequest {
            task: "rebuild docker",
            project: None,
            technology: None,
            budget: 10_000,
            limit: 5,
            commands: commands.clone(),
            templates: &templates,
            workflows: &workflows,
            base_warnings: Vec::new(),
        });
        assert!(!full.truncated);
        assert_eq!(full.commands.len(), 5);
        assert_eq!(full.templates.len(), 3);

        let trimmed = build_bundle(AdviseRequest {
            task: "rebuild docker",
            project: None,
            technology: None,
            budget: 220,
            limit: 5,
            commands,
            templates: &templates,
            workflows: &workflows,
            base_warnings: Vec::new(),
        });
        assert!(trimmed.truncated);
        assert!(trimmed.estimated_tokens <= 220);
        assert!(trimmed.templates.len() < full.templates.len());
        assert!(trimmed.commands.len() < full.commands.len());
        let serialized = serde_json::to_value(&trimmed).unwrap();
        for key in [
            "schema",
            "task",
            "project",
            "summary",
            "workflow",
            "commands",
            "templates",
            "warnings",
            "suggested_next",
            "truncated",
            "estimated_tokens",
        ] {
            assert!(serialized.get(key).is_some(), "missing {key}");
        }
    }

    #[test]
    fn unmatched_task_reports_no_match_and_suggested_next() {
        let bundle = build_bundle(AdviseRequest {
            task: "kubernetes helm deployment",
            project: None,
            technology: None,
            budget: 1200,
            limit: 5,
            commands: vec![],
            templates: &[],
            workflows: &[],
            base_warnings: Vec::new(),
        });
        assert!(bundle.workflow.is_none());
        assert!(bundle.commands.is_empty());
        assert!(bundle.templates.is_empty());
        assert!(bundle
            .warnings
            .iter()
            .any(|warning| warning.contains("no matching")));
        assert!(!bundle.suggested_next.is_empty());
    }
}
