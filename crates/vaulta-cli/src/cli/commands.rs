//! Core command operations: add, show, edit, delete, list, favorite, copy, run,
//! search, recent, stats, history.

use std::path::PathBuf;

use serde_json::json;
use vaulta_core::execution::{self, ExecOptions, ExecResult};
use vaulta_core::models::{Command, CommandFilter, NewCommand, Risk, Shell, UsageAction};
use vaulta_core::search::{SearchQuery, SortBy};

use crate::args::{
    AddArgs, DeleteArgs, EditArgs, HistoryArgs, IdArgs, ListArgs, RecentArgs, RunArgs, SearchArgs,
    ShowArgs, StaleArgs, SuggestArgs,
};
use crate::cli::render;
use crate::cli::{parse_risk, parse_shell, parse_sort, App, CliError, CliResult};

fn split_csv(values: &[String]) -> Vec<String> {
    values
        .iter()
        .flat_map(|value| value.split(','))
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect()
}

fn new_command_from_args(args: &AddArgs, command: String) -> CliResult<NewCommand> {
    Ok(NewCommand {
        command,
        name: args.name.clone(),
        description: args.description.clone().unwrap_or_default(),
        explanation: args.explanation.clone().unwrap_or_default(),
        category: args.category.clone(),
        shell: args.shell.as_deref().map(parse_shell).transpose()?,
        cwd: args.cwd.clone(),
        env: args.env.clone(),
        example: args.example.clone().unwrap_or_default(),
        notes: args.notes.clone().unwrap_or_default(),
        tags: split_csv(&args.tags),
        technologies: split_csv(&args.technologies),
        projects: split_csv(&args.project),
        risk: args.risk.as_deref().map(parse_risk).transpose()?,
        source: vaulta_core::CommandSource::Manual,
    })
}

pub fn add(app: &App, args: AddArgs) -> CliResult<()> {
    let interactive = app.interactive() && !args.no_prompt;
    let mut text = args.command.clone().unwrap_or_default();
    if text.trim().is_empty() {
        if !interactive {
            return Err(CliError::Usage(
                "command text is required: vaulta add \"docker compose up -d\"".into(),
            ));
        }
        text = render::ask("Command", None)?;
        if text.trim().is_empty() {
            return Err(CliError::Usage("command cannot be empty".into()));
        }
    }

    let mut new = new_command_from_args(&args, text.clone())?;
    let suggestion = vaulta_core::suggest::suggest(&text, new.shell);
    if new.projects.is_empty() {
        if let Ok(cwd) = std::env::current_dir() {
            if let Ok(Some(project)) = app.vaulta.resolve_project_for_dir(&cwd) {
                new.projects.push(project);
            }
        } else if let Ok(Some(current)) = app.vaulta.current_project() {
            new.projects.push(current.name);
        }
    }
    if interactive {
        let default_name = new.name.clone().unwrap_or_else(|| suggestion.name.clone());
        let name = render::ask("Name", Some(&default_name))?;
        new.name = Some(if name.trim().is_empty() {
            default_name
        } else {
            name.trim().to_string()
        });

        new.description = render::ask_optional("Description (optional)", &new.description)?;

        let project = render::ask_optional(
            "Project (optional, comma-separated)",
            &new.projects.join(","),
        )?;
        new.projects = split_csv(&[project]);

        let default_tags = if new.tags.is_empty() {
            suggestion.tags.join(",")
        } else {
            new.tags.join(",")
        };
        let tags = render::ask_optional("Tags (comma-separated)", &default_tags)?;
        new.tags = split_csv(&[tags]);

        if new.risk.is_none() {
            let choice = render::ask_select(
                "Risk",
                &[
                    "auto (classified)".to_string(),
                    "informational".to_string(),
                    "normal".to_string(),
                    "elevated".to_string(),
                    "destructive".to_string(),
                    "unknown".to_string(),
                ],
                0,
            )?;
            new.risk = match choice {
                0 => None,
                1 => Some(Risk::Informational),
                2 => Some(Risk::Normal),
                3 => Some(Risk::Elevated),
                4 => Some(Risk::Destructive),
                _ => Some(Risk::Unknown),
            };
        }

        if !render::ask_confirm("Save this command?", true)? {
            return Err(CliError::Cancelled);
        }
    }

    let result = app.vaulta.add_command(new)?;
    if app.json {
        return app.print_json(&json!({
            "command": result.command,
            "duplicates": result.duplicates,
        }));
    }
    println!(
        "{} {}",
        app.style.green("saved"),
        render::command_line(&app.style, &result.command)
    );
    println!("{}", app.style.cyan(&result.command.command));
    duplicate_warning(app, &result.duplicates)?;
    Ok(())
}

fn duplicate_warning(app: &App, duplicates: &[vaulta_core::DuplicateCandidate]) -> CliResult<()> {
    if duplicates.is_empty() {
        return Ok(());
    }
    let first = &duplicates[0];
    println!(
        "\n{} a similar command already exists: {} ({:.0}% similar)",
        app.style.yellow("note:"),
        first.name,
        first.similarity * 100.0
    );
    println!("  {}", app.style.cyan(&first.command));
    if app.interactive() {
        let options = vec![
            "Keep both (nothing else to do)".to_string(),
            format!(
                "Show the existing command ({})",
                render::short_id(&first.command_id)
            ),
        ];
        if render::ask_select("What next?", &options, 0)? == 1 {
            let command = app.vaulta.get_command(&first.command_id)?;
            println!();
            render::render_command_detail(app, &command, false);
        }
    }
    Ok(())
}

pub fn show(app: &App, args: ShowArgs) -> CliResult<()> {
    let command = app.vaulta.get_command(&args.id)?;
    let related = if args.related {
        app.vaulta.related_commands(&command.id, 5)?
    } else {
        Vec::new()
    };
    let usage = app
        .vaulta
        .usage_history(&command.id, 10)
        .unwrap_or_default();
    if app.json {
        let explanation = if command.explanation.is_empty() {
            Some(vaulta_core::explain::explain(&command.command))
        } else {
            None
        };
        let assessment = vaulta_core::risk::classify(&command.command);
        return app.print_json(&json!({
            "command": command,
            "explanation": explanation,
            "risk_reasons": assessment.reasons,
            "related": related,
            "usage": usage,
        }));
    }
    render::render_command_detail(app, &command, true);
    if !related.is_empty() {
        println!("\n{}", app.style.bold("Related"));
        for item in related {
            println!(
                "  {} {}",
                app.style.dim(render::short_id(&item.id)),
                render::command_line(&app.style, &item)
            );
            println!("    {}", app.style.cyan(&item.command));
        }
    }
    if !usage.is_empty() {
        println!("\n{}", app.style.bold("Usage history"));
        for event in usage {
            println!(
                "  {} {} {}",
                event.used_at.format("%Y-%m-%d %H:%M"),
                event.action.as_str(),
                event.cwd.unwrap_or_default()
            );
        }
    }
    Ok(())
}

pub fn edit(app: &App, args: EditArgs) -> CliResult<()> {
    let mut command = app.vaulta.get_command(&args.id)?;
    let interactive = args.interactive || (app.interactive() && !has_edit_flags(&args));
    if app.json && !has_edit_flags(&args) {
        return Err(CliError::Usage(
            "edit with --json needs at least one field flag".into(),
        ));
    }
    if interactive {
        command.name = render::ask("Name", Some(&command.name))?;
        command.command = render::ask("Command", Some(&command.command))?;
        command.description = render::ask_optional("Description", &command.description)?;
        command.explanation = render::ask_optional("Explanation (optional)", &command.explanation)?;
        command.category = render::ask("Category", Some(&command.category))?;
        command.tags = split_csv(&[render::ask_optional("Tags", &command.tags.join(","))?]);
        command.technologies = split_csv(&[render::ask_optional(
            "Technologies",
            &command.technologies.join(","),
        )?]);
        command.projects = split_csv(&[render::ask_optional(
            "Projects",
            &command.projects.join(","),
        )?]);
        command.notes = render::ask_optional("Notes", &command.notes)?;
        if !render::ask_confirm("Save changes?", true)? {
            return Err(CliError::Cancelled);
        }
    } else {
        if let Some(name) = args.name {
            command.name = name;
        }
        if let Some(text) = args.command {
            command.command = text;
        }
        if let Some(description) = args.description {
            command.description = description;
        }
        if let Some(explanation) = args.explanation {
            command.explanation = explanation;
        }
        if let Some(category) = args.category {
            command.category = category;
        }
        if let Some(tags) = args.tags {
            command.tags = split_csv(&tags);
        }
        if let Some(technologies) = args.technologies {
            command.technologies = split_csv(&technologies);
        }
        if let Some(projects) = args.projects {
            command.projects = split_csv(&projects);
        }
        if let Some(shell) = args.shell.as_deref() {
            command.shell = if shell.is_empty() {
                None
            } else {
                Some(parse_shell(shell)?)
            };
        }
        if let Some(cwd) = args.cwd {
            command.cwd = if cwd.is_empty() { None } else { Some(cwd) };
        }
        if let Some(example) = args.example {
            command.example = example;
        }
        if let Some(notes) = args.notes {
            command.notes = notes;
        }
    }
    let saved = app.vaulta.save_command(command)?;
    if app.json {
        return app.print_json(&saved);
    }
    println!(
        "{} {}",
        app.style.green("updated"),
        render::command_line(&app.style, &saved)
    );
    Ok(())
}

fn has_edit_flags(args: &EditArgs) -> bool {
    args.name.is_some()
        || args.command.is_some()
        || args.description.is_some()
        || args.explanation.is_some()
        || args.category.is_some()
        || args.tags.is_some()
        || args.technologies.is_some()
        || args.projects.is_some()
        || args.shell.is_some()
        || args.cwd.is_some()
        || args.example.is_some()
        || args.notes.is_some()
}

pub fn delete(app: &App, args: DeleteArgs) -> CliResult<()> {
    let command = app.vaulta.get_command(&args.id)?;
    if !args.yes {
        if !app.interactive() {
            return Err(CliError::Usage(
                "deletion needs confirmation; re-run with --yes".into(),
            ));
        }
        println!("{}", app.style.cyan(&command.command));
        if !render::ask_confirm(&format!("Delete `{}`?", command.name), false)? {
            return Err(CliError::Cancelled);
        }
    }
    let deleted = app.vaulta.delete_command(&command.id)?;
    if app.json {
        return app.print_json(&json!({"deleted": deleted.id, "name": deleted.name}));
    }
    println!(
        "{} {}",
        app.style.green("deleted"),
        render::command_line(&app.style, &deleted)
    );
    Ok(())
}

pub fn list(app: &App, args: ListArgs) -> CliResult<()> {
    let filter = CommandFilter {
        project: args.project,
        technology: args.technology,
        tag: args.tag,
        shell: args.shell.as_deref().map(parse_shell).transpose()?,
        category: args.category,
        favorites_only: args.favorite,
        limit: Some(args.limit.clamp(1, 10_000)),
    };
    let commands = app.vaulta.list_commands(&filter)?;
    if app.json {
        return app.print_json(&json!({"commands": &commands, "count": commands.len()}));
    }
    if commands.is_empty() {
        println!("No commands match. Add one with `vaulta add \"<command>\"`.");
        return Ok(());
    }
    for (index, command) in commands.iter().enumerate() {
        println!(
            "{:>3}. {}",
            index + 1,
            render::command_line(&app.style, command)
        );
        println!("     {}", app.style.cyan(&command.command));
        let mut meta = Vec::new();
        if !command.technologies.is_empty() {
            meta.push(command.technologies.join(","));
        }
        if !command.projects.is_empty() {
            meta.push(format!("@{}", command.projects.join(",")));
        }
        if !command.tags.is_empty() {
            meta.push(format!("#{}", command.tags.join(", #")));
        }
        meta.push(format!("{} uses", command.usage_count));
        meta.push(format!("risk {}", app.style.risk(command.risk)));
        println!("     {}", app.style.dim(&meta.join("  ")));
    }
    println!("\n{} command(s)", commands.len());
    Ok(())
}

pub fn favorite(app: &App, args: IdArgs, favorite: bool) -> CliResult<()> {
    let command = app.vaulta.set_favorite(&args.id, favorite)?;
    if app.json {
        return app.print_json(&json!({"id": command.id, "favorite": command.favorite}));
    }
    println!(
        "{} {}",
        if favorite {
            app.style.green("favorited")
        } else {
            app.style.dim("unfavorited")
        },
        render::command_line(&app.style, &command)
    );
    Ok(())
}

pub fn copy(app: &App, args: IdArgs) -> CliResult<()> {
    let command = app.vaulta.get_command(&args.id)?;
    let outcome = set_clipboard(&command.command);
    app.vaulta.mark_used(
        &command.id,
        UsageAction::Copy,
        command.shell,
        command.cwd.clone(),
        None,
    )?;
    if app.json {
        return app.print_json(&json!({
            "id": command.id,
            "copied": outcome.is_ok(),
            "command": &command.command,
            "error": outcome.err(),
        }));
    }
    match outcome {
        Ok(()) => println!(
            "{} {}",
            app.style.green("copied"),
            render::command_line(&app.style, &command)
        ),
        Err(error) => {
            println!(
                "{} clipboard unavailable ({error}); copy the command manually:",
                app.style.yellow("note:")
            );
            println!("{}", app.style.cyan(&command.command));
        }
    }
    Ok(())
}

pub fn set_clipboard(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|error| error.to_string())?;
    clipboard
        .set_text(text.to_string())
        .map_err(|error| error.to_string())
}

#[derive(Debug, Clone)]
pub struct ExecuteRequest {
    pub text: String,
    pub shell: Option<Shell>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<String>,
    pub yes: bool,
    pub force: bool,
    pub dry_run: bool,
    /// Skip the "run this?" prompt even when the config asks for one (workflow
    /// steps have their own confirmation).
    pub skip_prompt: bool,
}

impl ExecuteRequest {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            shell: None,
            cwd: None,
            env: Vec::new(),
            yes: false,
            force: false,
            dry_run: false,
            skip_prompt: false,
        }
    }

    pub fn from_command(command: &Command) -> Self {
        Self {
            text: command.command.clone(),
            shell: command.shell,
            cwd: command.cwd.as_ref().map(PathBuf::from),
            env: command.env.clone(),
            ..Self::new("")
        }
    }
}

/// Show, confirm and execute. Returns `None` for a dry run.
pub fn execute(app: &App, request: &ExecuteRequest) -> CliResult<Option<ExecResult>> {
    let invocation = execution::plan(&request.text, request.shell)?;
    let assessment = vaulta_core::risk::classify(&request.text);
    let cwd = request
        .cwd
        .clone()
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));

    if !app.json {
        app.say("");
        app.say(format!(
            "{} {}",
            app.style.dim("command"),
            invocation.display()
        ));
        app.say(format!(
            "{} {} ({})",
            app.style.dim("mode   "),
            invocation.kind(),
            match &invocation {
                execution::Invocation::Direct { .. } => "no shell, no interpolation",
                execution::Invocation::Shell { shell, .. } => shell.display_name(),
            }
        ));
        app.say(format!("{} {}", app.style.dim("cwd    "), cwd.display()));
        app.say(format!(
            "{} {}",
            app.style.dim("risk   "),
            app.style.risk(assessment.risk)
        ));
        for reason in &assessment.reasons {
            app.say(format!("         - {reason}"));
        }
    }

    if request.dry_run {
        if !app.json {
            app.say(format!("\n{}", app.style.dim("dry run: nothing executed")));
        }
        return Ok(None);
    }

    let config = app.vaulta.config();
    let confirmation_required = match assessment.risk {
        Risk::Elevated => config.security.require_confirmation_for_elevated,
        Risk::Destructive => config.security.require_confirmation_for_destructive,
        Risk::Unknown => true,
        _ => config.general.confirm_execution,
    };
    if !request.skip_prompt {
        if request.yes {
            if assessment.risk.requires_confirmation() && !request.force {
                return Err(CliError::Safety(format!(
                    "{} commands cannot be approved with --yes alone; review it and pass --force",
                    assessment.risk
                )));
            }
        } else if confirmation_required {
            if !app.interactive() {
                return Err(CliError::Usage(
                    "execution needs confirmation in a non-interactive session; pass --yes (add --force for elevated, destructive or unknown commands)"
                        .into(),
                ));
            }
            if !render::ask_confirm("Run this command?", false)? {
                return Err(CliError::Cancelled);
            }
        }
    }

    let env = render::parse_env_values(&request.env)?;
    let options = ExecOptions {
        shell: request.shell,
        cwd: Some(cwd),
        env,
        timeout: None,
        cancel: None,
        max_output_bytes: 1024 * 1024,
    };
    let result = execution::execute(&invocation, &options)?;
    if !app.json {
        if !result.stdout.is_empty() {
            print!("{}", result.stdout);
            if !result.stdout.ends_with('\n') {
                println!();
            }
        }
        if !result.stderr.is_empty() {
            eprint!("{}", result.stderr);
            if !result.stderr.ends_with('\n') {
                eprintln!();
            }
        }
    }
    app.say(format!(
        "{} {} in {} ms",
        app.style.dim("result "),
        match result.exit_code {
            Some(code) => format!("exit {code}"),
            None => result.summary(),
        },
        result.duration_ms
    ));
    Ok(Some(result))
}

pub fn run(app: &App, args: RunArgs) -> CliResult<()> {
    let command = app.vaulta.get_command(&args.id)?;
    let mut request = ExecuteRequest::from_command(&command);
    request.yes = args.yes;
    request.force = args.force;
    request.dry_run = args.dry_run;
    if let Some(shell) = args.shell.as_deref() {
        request.shell = Some(parse_shell(shell)?);
    }
    let result = execute(app, &request)?;
    let Some(result) = result else {
        if app.json {
            return app.print_json(
                &json!({"dry_run": true, "id": command.id, "command": command.command}),
            );
        }
        return Ok(());
    };
    app.vaulta.mark_used(
        &command.id,
        UsageAction::Run,
        request.shell.or(command.shell),
        request.cwd.as_ref().map(|path| path.display().to_string()),
        result.exit_code,
    )?;
    if app.json {
        app.print_json(&json!({
            "id": command.id,
            "command": &result.command,
            "invocation": result.invocation_kind,
            "exit_code": result.exit_code,
            "success": result.success,
            "stdout": &result.stdout,
            "stderr": &result.stderr,
            "duration_ms": result.duration_ms,
        }))?;
    }
    if !result.success {
        return Err(CliError::CommandFailed {
            code: result.exit_code.unwrap_or(1).max(1),
            message: format!("command failed ({})", result.summary()),
        });
    }
    Ok(())
}

pub fn search(app: &App, args: SearchArgs) -> CliResult<()> {
    let text = args.query.join(" ").trim().to_string();
    let sort = parse_sort(&args.sort)?;
    let has_filters = args.project.is_some()
        || args.technology.is_some()
        || args.tag.is_some()
        || args.shell.is_some()
        || args.favorite;
    if text.is_empty() && !has_filters {
        return Err(CliError::Usage(
            "provide a query or a filter: vaulta search \"rebuild docker containers\"".into(),
        ));
    }
    let query = SearchQuery {
        text,
        project: args.project,
        technology: args.technology,
        tag: args.tag,
        shell: args.shell.as_deref().map(parse_shell).transpose()?,
        favorites_only: args.favorite,
        sort: if sort == SortBy::Relevance && args.query.is_empty() {
            SortBy::Recent
        } else {
            sort
        },
        limit: args.limit.clamp(1, 500),
    };
    let response = app.vaulta.search(&query)?;
    if app.json {
        return app.print_json(&response);
    }
    render::render_search(app, &response, args.explain);
    Ok(())
}

pub fn recent(app: &App, args: RecentArgs) -> CliResult<()> {
    let commands = app.vaulta.recent_commands(args.limit.clamp(1, 200))?;
    if app.json {
        return app.print_json(&json!({"commands": commands}));
    }
    if commands.is_empty() {
        println!("Nothing used yet. `vaulta run <id>` records usage.");
        return Ok(());
    }
    for (index, command) in commands.iter().enumerate() {
        println!(
            "{:>2}. {}  {}",
            index + 1,
            render::command_line(&app.style, command),
            app.style.dim(
                &command
                    .last_used_at
                    .map(vaulta_core::time::relative)
                    .unwrap_or_default()
            )
        );
        println!("    {}", app.style.cyan(&command.command));
    }
    Ok(())
}

pub fn suggest(app: &App, args: SuggestArgs) -> CliResult<()> {
    let dir = match &args.dir {
        Some(path) => PathBuf::from(path),
        None => std::env::current_dir().map_err(CliError::Io)?,
    };
    let bundle = app
        .vaulta
        .suggestions_for_dir(&dir, args.limit.clamp(1, 50))?;
    if app.json {
        return app.print_json(&bundle);
    }
    match &bundle.project {
        Some(project) => println!(
            "{} {}",
            app.style.dim("suggestions for"),
            app.style.bold(project)
        ),
        None => println!("{}", app.style.dim("suggestions (no project detected)")),
    }
    if bundle.commands.is_empty() && bundle.detected.is_empty() {
        println!(
            "Nothing to suggest yet. Run `vaulta auto` inside a project or `vaulta add \"<command>\"`."
        );
        return Ok(());
    }
    if !bundle.commands.is_empty() {
        for (index, command) in bundle.commands.iter().enumerate() {
            println!(
                "{:>2}. {}  {}",
                index + 1,
                render::command_line(&app.style, command),
                app.style.dim(&command.technologies.join(","))
            );
            println!("    {}", app.style.cyan(&command.command));
        }
    }
    if !bundle.detected.is_empty() {
        if !bundle.commands.is_empty() {
            println!();
        }
        println!(
            "{}",
            app.style.dim("detected in this workspace (not saved yet):")
        );
        for (index, cmd) in bundle.detected.iter().enumerate() {
            println!(
                "{:>2}. {} {}  {}",
                index + 1,
                app.style.bold(&cmd.name),
                app.style.dim(&format!("[{}]", cmd.source)),
                app.style.risk(cmd.risk)
            );
            println!("    {}", app.style.cyan(&cmd.command));
        }
        println!(
            "\n{}",
            app.style
                .dim("run `vaulta auto` to save this project and its commands")
        );
    }
    Ok(())
}

pub fn stale(app: &App, args: StaleArgs) -> CliResult<()> {
    let commands = app.vaulta.stale_commands(args.days)?;
    let total = commands.len();
    let commands: Vec<Command> = commands
        .into_iter()
        .take(args.limit.clamp(1, 500))
        .collect();
    if app.json {
        return app.print_json(&json!({
            "days": args.days,
            "count": total,
            "commands": &commands,
        }));
    }
    if commands.is_empty() {
        println!("Nothing looks stale (unused for {} days).", args.days);
        return Ok(());
    }
    println!(
        "{} command(s) unused for {} days — review, update or delete:",
        total, args.days
    );
    for command in &commands {
        let age = command
            .last_used_at
            .map(vaulta_core::time::relative)
            .unwrap_or_else(|| "never used".to_string());
        println!(
            "  {} {}  {}",
            app.style.dim(render::short_id(&command.id)),
            render::command_line(&app.style, command),
            app.style.dim(&age)
        );
        println!("    {}", app.style.cyan(&command.command));
    }
    println!(
        "\n{}",
        app.style
            .dim("Vaulta never deletes stale knowledge automatically.")
    );
    Ok(())
}

pub fn stats(app: &App) -> CliResult<()> {
    let stats = app.vaulta.stats()?;
    if app.json {
        return app.print_json(&stats);
    }
    let style = &app.style;
    println!("{}", style.bold("Vaulta"));
    println!(
        "  commands   {} ({} favorites)",
        stats.commands, stats.favorites
    );
    println!("  templates  {}", stats.templates);
    println!("  workflows  {}", stats.workflows);
    println!("  projects   {}", stats.projects);
    println!("  uses       {}", stats.total_uses);
    println!(
        "  pending    {} captured command(s) to review",
        stats.captured_pending
    );
    println!("  database   {}", format_bytes(stats.db_size_bytes));
    if !stats.top_technologies.is_empty() {
        println!("\n{}", style.bold("Top technologies"));
        for item in &stats.top_technologies {
            println!("  {:<14} {}", item.name, item.count);
        }
    }
    if !stats.most_used.is_empty() {
        println!("\n{}", style.bold("Most used"));
        for command in &stats.most_used {
            println!(
                "  {:<4} {}  {}",
                command.usage_count,
                render::command_line(style, command),
                style.dim(&render::truncate(&command.command, 60))
            );
        }
    }
    Ok(())
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

pub fn history(app: &App, args: HistoryArgs) -> CliResult<()> {
    if args.clear {
        let removed = app.vaulta.store().clear_search_history()?;
        if app.json {
            return app.print_json(&json!({"cleared": removed}));
        }
        println!("{} search history entries cleared", removed);
        return Ok(());
    }
    let entries = app.vaulta.search_history(args.limit)?;
    if app.json {
        return app.print_json(&json!({"searches": entries}));
    }
    render::render_history(app, &entries);
    Ok(())
}
