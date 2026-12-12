//! Human output and interactive prompts.

use vaulta_core::models::{
    Command, CommandTemplate, Risk, RunStatus, SearchHistoryEntry, Workflow, WorkflowRun,
    WorkflowStep,
};
use vaulta_core::search::SearchResponse;

use crate::cli::{CliError, CliResult};

#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub color: bool,
}

impl Style {
    pub fn new(color: bool) -> Self {
        Self { color }
    }

    fn wrap(&self, code: &str, text: &str) -> String {
        if self.color {
            format!("\u{1b}[{code}m{text}\u{1b}[0m")
        } else {
            text.to_string()
        }
    }

    pub fn bold(&self, text: &str) -> String {
        self.wrap("1", text)
    }
    pub fn dim(&self, text: &str) -> String {
        self.wrap("2", text)
    }
    pub fn cyan(&self, text: &str) -> String {
        self.wrap("36", text)
    }
    pub fn green(&self, text: &str) -> String {
        self.wrap("32", text)
    }
    pub fn yellow(&self, text: &str) -> String {
        self.wrap("33", text)
    }
    pub fn red(&self, text: &str) -> String {
        self.wrap("31", text)
    }

    pub fn risk(&self, risk: Risk) -> String {
        let label = risk.as_str();
        match risk {
            Risk::Informational => self.green(label),
            Risk::Normal => label.to_string(),
            Risk::Elevated => self.yellow(label),
            Risk::Destructive | Risk::Unknown => self.red(label),
        }
    }

    pub fn status(&self, status: RunStatus) -> String {
        match status {
            RunStatus::Success => self.green(status.as_str()),
            RunStatus::Failed => self.red(status.as_str()),
            RunStatus::Cancelled => self.yellow(status.as_str()),
            RunStatus::Running => self.cyan(status.as_str()),
            RunStatus::Pending | RunStatus::Skipped => self.dim(status.as_str()),
        }
    }
}

pub fn short_id(id: &str) -> &str {
    &id[..id.len().min(8)]
}

pub fn truncate(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let mut result: String = text.chars().take(width.saturating_sub(1)).collect();
    result.push('…');
    result
}

pub fn command_line(style: &Style, command: &Command) -> String {
    format!(
        "{} {} {}",
        style.dim(short_id(&command.id)),
        style.bold(&command.name),
        if command.favorite {
            style.yellow("*")
        } else {
            String::new()
        }
    )
    .trim_end()
    .to_string()
}

pub fn render_command_detail(app: &crate::cli::App, command: &Command, usage: bool) {
    let style = &app.style;
    println!("{}", style.bold(&command.name));
    println!("{}", style.cyan(&command.command));
    if !command.description.is_empty() {
        println!("{}", command.description);
    }
    println!();
    println!("{} {}", style.dim("id      "), command.id);
    println!("{} {}", style.dim("category"), command.category);
    if let Some(shell) = command.shell {
        println!("{} {}", style.dim("shell   "), shell.display_name());
    }
    if let Some(cwd) = &command.cwd {
        println!("{} {}", style.dim("cwd     "), cwd);
    }
    if !command.env.is_empty() {
        println!("{} {}", style.dim("env     "), command.env.join(", "));
    }
    if !command.tags.is_empty() {
        println!("{} {}", style.dim("tags    "), command.tags.join(", "));
    }
    if !command.technologies.is_empty() {
        println!(
            "{} {}",
            style.dim("tech    "),
            command.technologies.join(", ")
        );
    }
    if !command.projects.is_empty() {
        println!("{} {}", style.dim("projects"), command.projects.join(", "));
    }
    println!("{} {}", style.dim("risk    "), style.risk(command.risk));
    println!(
        "{} used {} time(s){}{}",
        style.dim("usage   "),
        command.usage_count,
        command
            .last_used_at
            .map(|value| format!(", last {}", vaulta_core::time::relative(value)))
            .unwrap_or_default(),
        if command.favorite { ", favorite" } else { "" }
    );
    println!(
        "{} {} ({}), updated {}",
        style.dim("created "),
        command.created_at.format("%Y-%m-%d"),
        command.source,
        vaulta_core::time::relative(command.updated_at)
    );
    if !command.example.is_empty() {
        println!("\n{} {}", style.dim("example"), command.example);
    }
    if !command.notes.is_empty() {
        println!("\n{}", command.notes);
    }
    if !command.explanation.is_empty() {
        println!("\n{}", style.bold("Explanation"));
        println!("{}", command.explanation);
    } else {
        let explanation = vaulta_core::explain::explain(&command.command);
        println!("\n{}", style.bold("What it does"));
        println!("{}", explanation.summary);
        for part in &explanation.parts {
            println!("  {:<28} {}", style.cyan(&part.segment), part.meaning);
        }
        if explanation.confidence == vaulta_core::explain::Confidence::Unavailable {
            println!(
                "  {}",
                style.dim("Vaulta cannot confidently explain this command; add your own notes.")
            );
        }
    }
    let assessment = vaulta_core::risk::classify(&command.command);
    if !assessment.reasons.is_empty() {
        println!("\n{}", style.bold("Safety"));
        for reason in assessment.reasons {
            println!("  - {reason}");
        }
    }
    if usage {
        if let Ok(events) = app.vaulta.usage_history(&command.id, 5) {
            if !events.is_empty() {
                println!("\n{}", style.bold("Recent usage"));
                for event in events {
                    println!(
                        "  {} {} {}",
                        event.used_at.format("%Y-%m-%d %H:%M"),
                        event.action.as_str(),
                        event.cwd.unwrap_or_default()
                    );
                }
            }
        }
    }
}

pub fn render_search(app: &crate::cli::App, response: &SearchResponse, explain: bool) {
    let style = &app.style;
    if response.hits.is_empty() {
        println!("No matches. Try different words, `vaulta list`, or remove filters.");
        return;
    }
    for (index, hit) in response.hits.iter().enumerate() {
        let command = &hit.command;
        let mut meta = vec![format!("{:.2}", hit.score)];
        if !command.technologies.is_empty() {
            meta.push(command.technologies.join(","));
        }
        if !command.projects.is_empty() {
            meta.push(format!("@{}", command.projects.join(",")));
        }
        if command.favorite {
            meta.push("*".to_string());
        }
        println!(
            "{:>2}. {}  {}",
            index + 1,
            command_line(style, command),
            style.dim(&meta.join("  "))
        );
        println!("    {}", style.cyan(&command.command));
        if !hit.snippet.is_empty() && hit.snippet.trim() != command.command.trim() {
            println!("    {}", style.dim(&truncate(&hit.snippet, 100)));
        }
        if explain && !hit.reasons.is_empty() {
            println!("    {}", style.dim(&hit.reasons.join(" · ")));
        }
    }
    println!(
        "\n{} results in {} ms ({})",
        response.hits.len(),
        response.took_ms,
        response.engine
    );
    for note in &response.notes {
        println!("{} {note}", style.yellow("note:"));
    }
}

pub fn render_templates(app: &crate::cli::App, templates: &[CommandTemplate]) {
    let style = &app.style;
    if templates.is_empty() {
        println!("No templates yet. Create one with `vaulta template add`.");
        return;
    }
    for template in templates {
        println!(
            "{:>2}. {}  {}",
            templates
                .iter()
                .position(|item| item.id == template.id)
                .unwrap_or(0)
                + 1,
            style.bold(&template.name),
            style.dim(short_id(&template.id))
        );
        println!("    {}", style.cyan(&template.content));
        let variables: Vec<&str> = template
            .variables
            .iter()
            .map(|variable| variable.name.as_str())
            .collect();
        if !variables.is_empty() {
            println!(
                "    {}",
                style.dim(&format!("variables: {}", variables.join(", ")))
            );
        }
    }
}

pub fn render_template_detail(template: &CommandTemplate, style: &Style) {
    println!("{}", style.bold(&template.name));
    println!("{}", style.cyan(&template.content));
    if !template.description.is_empty() {
        println!("{}", template.description);
    }
    println!("{} {}", style.dim("id      "), template.id);
    println!("{} {}", style.dim("category"), template.category);
    if let Some(shell) = template.shell {
        println!("{} {}", style.dim("shell   "), shell.display_name());
    }
    if !template.tags.is_empty() {
        println!("{} {}", style.dim("tags    "), template.tags.join(", "));
    }
    if template.favorite {
        println!("{} favorite", style.dim("state   "));
    }
    if !template.variables.is_empty() {
        println!("\n{}", style.bold("Variables"));
        for variable in &template.variables {
            let token = format!("{{{{{}}}}}", variable.name);
            println!(
                "  {:<18} {:<8} {}{}",
                token,
                variable.kind.as_str(),
                if variable.required {
                    "required"
                } else {
                    "optional"
                },
                variable
                    .default
                    .as_ref()
                    .map(|value| format!(" (default {value})"))
                    .unwrap_or_default()
            );
        }
    }
}

pub fn render_workflows(app: &crate::cli::App, workflows: &[Workflow]) {
    let style = &app.style;
    if workflows.is_empty() {
        println!("No workflows yet. Create one with `vaulta workflow add`.");
        return;
    }
    for (index, workflow) in workflows.iter().enumerate() {
        println!(
            "{:>2}. {}  {} steps  {}",
            index + 1,
            style.bold(&workflow.name),
            workflow.steps.len(),
            style.dim(short_id(&workflow.id))
        );
        if !workflow.description.is_empty() {
            println!("    {}", style.dim(&workflow.description));
        }
        if let Some(status) = workflow.last_status {
            println!("    last run {}", style.status(status));
        }
    }
}

pub fn render_workflow_detail(workflow: &Workflow, style: &Style) {
    println!("{}", style.bold(&workflow.name));
    if !workflow.description.is_empty() {
        println!("{}", workflow.description);
    }
    println!("{} {}", style.dim("id      "), workflow.id);
    println!(
        "{} {}",
        style.dim("on error"),
        if workflow.continue_on_error {
            "continue with later steps"
        } else {
            "stop"
        }
    );
    println!("\n{}", style.bold("Steps"));
    for (index, step) in workflow.ordered_steps().iter().enumerate() {
        println!(
            "{:>2}. {}{}  {}",
            index + 1,
            style.bold(&step.name),
            if step.confirm { "" } else { " (no confirm)" },
            style.dim(short_id(&step.id))
        );
        println!("    {}", style.cyan(&step.command));
        if let Some(cwd) = &step.cwd {
            println!("    {}", style.dim(&format!("cwd: {cwd}")));
        }
    }
    if let Some(last) = workflow.last_run_at {
        println!(
            "\nlast run {} {}",
            vaulta_core::time::relative(last),
            workflow
                .last_status
                .map(|status| status.to_string())
                .unwrap_or_default()
        );
    }
}

pub fn render_run(app: &crate::cli::App, run: &WorkflowRun, show_output: bool) {
    let style = &app.style;
    println!(
        "{} {} → {}",
        style.bold(&run.workflow_name),
        style.dim(short_id(&run.id)),
        style.status(run.status)
    );
    for step in &run.steps {
        println!(
            "  {} {}  {}",
            style.status(step.status),
            step.name,
            step.exit_code
                .map(|code| format!("exit {code}"))
                .unwrap_or_default()
        );
        if show_output {
            for line in step.stdout.lines().take(20) {
                println!("    {line}");
            }
            for line in step.stderr.lines().take(20) {
                println!("    {}", style.red(line));
            }
        }
    }
}

pub fn render_history(app: &crate::cli::App, entries: &[SearchHistoryEntry]) {
    let style = &app.style;
    if entries.is_empty() {
        println!("No search history yet.");
        return;
    }
    for (index, entry) in entries.iter().enumerate() {
        println!(
            "{:>2}. {}  {}",
            index + 1,
            entry.query,
            style.dim(&format!("{}x", entry.result_count))
        );
    }
}

pub fn step_preview(step: &WorkflowStep, index: usize, total: usize, style: &Style) -> String {
    format!(
        "[{}/{}] {}  {}  risk {}",
        index + 1,
        total,
        style.bold(&step.name),
        style.cyan(&step.command),
        style.risk(step.risk)
    )
}

// ---- prompts -----------------------------------------------------------

pub fn ask(prompt: &str, default: Option<&str>) -> CliResult<String> {
    let mut input = dialoguer::Input::<String>::new().with_prompt(prompt);
    if let Some(default) = default {
        input = input.default(default.to_string());
    }
    Ok(input.interact_text()?)
}

pub fn ask_optional(prompt: &str, current: &str) -> CliResult<String> {
    let value = ask(prompt, Some(current))?;
    Ok(value.trim().to_string())
}

pub fn ask_confirm(prompt: &str, default: bool) -> CliResult<bool> {
    Ok(dialoguer::Confirm::new()
        .with_prompt(prompt)
        .default(default)
        .interact()?)
}

pub fn ask_password(prompt: &str, confirm: bool) -> CliResult<String> {
    if confirm {
        dialoguer::Password::new()
            .with_prompt(prompt)
            .with_confirmation("Repeat passphrase", "passphrases do not match")
            .interact()
            .map_err(CliError::from)
    } else {
        dialoguer::Password::new()
            .with_prompt(prompt)
            .interact()
            .map_err(CliError::from)
    }
}

pub fn ask_select(prompt: &str, options: &[String], default: usize) -> CliResult<usize> {
    Ok(dialoguer::Select::new()
        .with_prompt(prompt)
        .items(options)
        .default(default)
        .interact()?)
}

pub fn ask_multi(prompt: &str, options: &[String], defaults: &[bool]) -> CliResult<Vec<usize>> {
    Ok(dialoguer::MultiSelect::new()
        .with_prompt(prompt)
        .items(options)
        .defaults(defaults)
        .interact()?)
}

pub fn parse_env_values(entries: &[String]) -> CliResult<Vec<(String, String)>> {
    vaulta_core::execution::parse_env(entries).map_err(CliError::from)
}

/// Ask for a passphrase when needed without ever echoing it.
pub fn resolve_passphrase(
    provided: Option<String>,
    interactive: bool,
    create: bool,
    purpose: &str,
) -> CliResult<String> {
    if let Some(value) = provided {
        if value.trim().is_empty() {
            return Err(CliError::Usage("passphrase cannot be empty".into()));
        }
        return Ok(value);
    }
    if !interactive {
        return Err(CliError::Usage(format!(
            "{purpose} needs a passphrase; pass --passphrase or set VAULTA_PASSPHRASE"
        )));
    }
    ask_password("Passphrase", create)
}
