//! `vaulta advise`: one compact, deterministic, read-only context bundle.

use vaulta_core::advise::{AdviseOptions, AdvisedTemplate, AdvisedVariable};

use crate::args::AdviseArgs;
use crate::cli::{App, CliError, CliResult};

pub fn run(app: &App, args: AdviseArgs) -> CliResult<()> {
    let task = args.task.join(" ").trim().to_string();
    if task.is_empty() {
        return Err(CliError::Usage(
            "provide a task: vaulta advise \"rebuild docker\"".into(),
        ));
    }
    let cwd = args
        .dir
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::current_dir().ok());
    let options = AdviseOptions {
        task,
        project: args.project,
        technology: args.technology,
        cwd,
        budget: args.budget,
        limit: args.limit,
    };
    let bundle = app.vaulta.advise(&options)?;
    if app.json {
        return app.print_json(&bundle);
    }
    render_human(app, &bundle);
    Ok(())
}

fn render_human(app: &App, bundle: &vaulta_core::advise::AdviseBundle) {
    let style = &app.style;
    let header = match &bundle.project {
        Some(project) => format!("{} @{}", bundle.task, project),
        None => bundle.task.clone(),
    };
    println!("{} {}", style.bold("advise:"), header);
    println!("{}", bundle.summary);

    if let Some(workflow) = &bundle.workflow {
        println!(
            "\n{} {} ({} steps, score {:.1})",
            style.bold("workflow"),
            workflow.name,
            workflow.steps.len(),
            workflow.score
        );
        for (index, step) in workflow.steps.iter().enumerate() {
            println!(
                "  {}. {} [{}]",
                index + 1,
                style.bold(&step.name),
                style.risk(step.risk)
            );
            println!("     {}", style.cyan(&step.command));
        }
    }

    if !bundle.commands.is_empty() {
        println!("\n{}", style.bold("commands"));
        for command in &bundle.commands {
            println!(
                "  - {} [{}] score {:.2}",
                style.bold(&command.name),
                style.risk(command.risk),
                command.score
            );
            println!("    {}", style.cyan(&command.command));
            if !command.description.is_empty() {
                println!("    {}", command.description);
            }
            if !command.reasons.is_empty() {
                println!("    {}", style.dim(&command.reasons.join("; ")));
            }
        }
    }

    if !bundle.templates.is_empty() {
        println!("\n{}", style.bold("templates"));
        for template in &bundle.templates {
            println!(
                "  - {} (score {:.1})",
                style.bold(&template.name),
                template.score
            );
            println!("    {}", style.cyan(&template.content));
            if !template.variables.is_empty() {
                println!("    {}", style.dim(&format_variables(template)));
            }
        }
    }

    if !bundle.warnings.is_empty() {
        println!("\n{}", style.bold("warnings"));
        for warning in &bundle.warnings {
            println!("  {} {}", style.yellow("!"), warning);
        }
    }

    if !bundle.suggested_next.is_empty() {
        println!("\n{}", style.bold("next"));
        for next in &bundle.suggested_next {
            println!("  {next}");
        }
    }

    if bundle.truncated {
        println!(
            "\n{}",
            style.dim(&format!(
                "truncated to ~{} tokens (budget)",
                bundle.estimated_tokens
            ))
        );
    }
}

fn format_variables(template: &AdvisedTemplate) -> String {
    template
        .variables
        .iter()
        .map(format_variable)
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_variable(variable: &AdvisedVariable) -> String {
    let mut details = Vec::new();
    details.push(if variable.required {
        "required".to_string()
    } else {
        "optional".to_string()
    });
    match &variable.default {
        Some(default) => details.push(format!("default {default}")),
        None if variable.required => details.push("missing".to_string()),
        None => {}
    }
    format!("{} ({})", variable.name, details.join(", "))
}
