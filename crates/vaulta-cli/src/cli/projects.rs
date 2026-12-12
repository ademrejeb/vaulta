//! Project commands and the current-project context.

use serde_json::json;
use vaulta_core::models::{new_id, now};
use vaulta_core::CommandFilter;

use crate::args::{
    DeleteArgs, IdArgs, ProjectAddArgs, ProjectCommand, ProjectListArgs, ProjectUseArgs,
};
use crate::cli::render;
use crate::cli::{App, CliError, CliResult};

pub fn dispatch(app: &App, command: ProjectCommand) -> CliResult<()> {
    match command {
        ProjectCommand::List(args) => list(app, args),
        ProjectCommand::Add(args) => add(app, args),
        ProjectCommand::Show(args) => show(app, args),
        ProjectCommand::Use(args) => set_current(app, args),
        ProjectCommand::Current => current(app),
        ProjectCommand::Delete(args) => delete(app, args),
    }
}

fn list(app: &App, _args: ProjectListArgs) -> CliResult<()> {
    let projects = app.vaulta.list_projects()?;
    let commands = app.vaulta.list_commands(&CommandFilter::default())?;
    if app.json {
        return app.print_json(&json!({"projects": &projects, "count": projects.len()}));
    }
    if projects.is_empty() {
        println!("No projects yet. Create one with `vaulta project add <name>`.");
        return Ok(());
    }
    let current = app.vaulta.current_project()?;
    for (index, project) in projects.iter().enumerate() {
        let count = commands
            .iter()
            .filter(|command| {
                command
                    .projects
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&project.name))
            })
            .count();
        println!(
            "{:>2}. {} {}{}",
            index + 1,
            app.style.bold(&project.name),
            app.style.dim(&format!("({count} commands)")),
            if current
                .as_ref()
                .is_some_and(|active| active.name == project.name)
            {
                format!(" {}", app.style.green("← current"))
            } else {
                String::new()
            }
        );
        if let Some(directory) = &project.directory {
            println!("    {}", app.style.dim(directory));
        }
        if !project.technologies.is_empty() {
            println!("    {}", app.style.dim(&project.technologies.join(", ")));
        }
    }
    Ok(())
}

fn add(app: &App, args: ProjectAddArgs) -> CliResult<()> {
    let stamp = now();
    let project = if let Some(mut project) = app.vaulta.project_by_name(&args.name)? {
        if let Some(description) = args.description {
            project.description = description;
        }
        if let Some(dir) = args.dir {
            project.directory = Some(dir);
        }
        if !args.technologies.is_empty() {
            project.technologies = args.technologies;
        }
        if !args.tags.is_empty() {
            project.tags = args.tags;
        }
        project.updated_at = stamp;
        app.vaulta.store().update_project(&project)?;
        project
    } else {
        let project = vaulta_core::models::Project {
            id: new_id(),
            name: args.name,
            description: args.description.unwrap_or_default(),
            directory: args.dir,
            technologies: args.technologies,
            tags: args.tags,
            created_at: stamp,
            updated_at: stamp,
        };
        app.vaulta.store().upsert_project(&project)?;
        app.vaulta
            .project_by_name(&project.name)?
            .unwrap_or(project)
    };
    if app.json {
        return app.print_json(&project);
    }
    println!(
        "{} {}",
        app.style.green("project saved"),
        app.style.bold(&project.name)
    );
    if let Some(directory) = &project.directory {
        println!("{} {}", app.style.dim("directory"), directory);
    }
    Ok(())
}

fn show(app: &App, args: IdArgs) -> CliResult<()> {
    let project = match app.vaulta.project_by_name(&args.id)? {
        Some(project) => project,
        None => app.vaulta.store().get_project(&args.id)?.ok_or_else(|| {
            CliError::Vaulta(vaulta_core::VaultaError::not_found("project", &args.id))
        })?,
    };
    let commands = app.vaulta.list_commands(&CommandFilter {
        project: Some(project.name.clone()),
        limit: Some(200),
        ..CommandFilter::default()
    })?;
    if app.json {
        return app.print_json(&json!({"project": project, "commands": &commands}));
    }
    println!("{}", app.style.bold(&project.name));
    if !project.description.is_empty() {
        println!("{}", project.description);
    }
    if let Some(directory) = &project.directory {
        println!("{} {}", app.style.dim("directory"), directory);
    }
    if !project.technologies.is_empty() {
        println!(
            "{} {}",
            app.style.dim("tech     "),
            project.technologies.join(", ")
        );
    }
    if !project.tags.is_empty() {
        println!("{} {}", app.style.dim("tags     "), project.tags.join(", "));
    }
    println!(
        "\n{}",
        app.style.bold(&format!("Commands ({})", commands.len()))
    );
    for command in &commands {
        println!(
            "  {} {}",
            app.style.dim(render::short_id(&command.id)),
            render::command_line(&app.style, command)
        );
        println!("    {}", app.style.cyan(&command.command));
    }
    Ok(())
}

fn set_current(app: &App, args: ProjectUseArgs) -> CliResult<()> {
    let name = args
        .name
        .as_deref()
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("none"));
    let project = app.vaulta.set_current_project(name)?;
    if app.json {
        return app.print_json(&project);
    }
    match project {
        Some(project) => println!(
            "{} current project is {}",
            app.style.green("ok:"),
            app.style.bold(&project.name)
        ),
        None => println!("{} current project cleared", app.style.green("ok:")),
    }
    Ok(())
}

fn current(app: &App) -> CliResult<()> {
    let project = app.vaulta.current_project()?;
    if app.json {
        return app.print_json(&project);
    }
    match project {
        Some(project) => println!("{}", project.name),
        None => println!("No current project. Set one with `vaulta project use <name>`."),
    }
    Ok(())
}

fn delete(app: &App, args: DeleteArgs) -> CliResult<()> {
    let project = match app.vaulta.project_by_name(&args.id)? {
        Some(project) => project,
        None => app.vaulta.store().get_project(&args.id)?.ok_or_else(|| {
            CliError::Vaulta(vaulta_core::VaultaError::not_found("project", &args.id))
        })?,
    };
    if !args.yes {
        if !app.interactive() {
            return Err(CliError::Usage(
                "deletion needs confirmation; pass --yes".into(),
            ));
        }
        if !render::ask_confirm(
            &format!(
                "Delete project `{}`? Commands are kept but lose this association.",
                project.name
            ),
            false,
        )? {
            return Err(CliError::Cancelled);
        }
    }
    app.vaulta.store().delete_project(&project.id)?;
    app.vaulta
        .store()
        .record_tombstone("project", &project.id)?;
    if app.json {
        return app.print_json(&json!({"deleted": project.id, "name": project.name}));
    }
    println!("{} {}", app.style.green("deleted"), project.name);
    Ok(())
}
