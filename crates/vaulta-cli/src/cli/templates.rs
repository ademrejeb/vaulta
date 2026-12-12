//! Template commands.

use std::collections::BTreeMap;

use serde_json::json;
use vaulta_core::models::{humanize, new_id, now, CommandTemplate, TemplateVariable, VariableKind};

use crate::args::{
    DeleteArgs, IdArgs, TemplateAddArgs, TemplateCloneArgs, TemplateCommand, TemplateEditArgs,
    TemplateListArgs, TemplateUseArgs,
};
use crate::cli::render;
use crate::cli::{parse_shell, App, CliError, CliResult};

pub fn dispatch(app: &App, command: TemplateCommand) -> CliResult<()> {
    match command {
        TemplateCommand::List(args) => list(app, args),
        TemplateCommand::Add(args) => add(app, args),
        TemplateCommand::Show(args) => show(app, args),
        TemplateCommand::Use(args) => use_template(app, args),
        TemplateCommand::Edit(args) => edit(app, args),
        TemplateCommand::Delete(args) => delete(app, args),
        TemplateCommand::Clone(args) => clone(app, args),
    }
}

fn list(app: &App, args: TemplateListArgs) -> CliResult<()> {
    let mut templates = app.vaulta.list_templates()?;
    if let Some(tag) = &args.tag {
        let tag = tag.to_lowercase();
        templates.retain(|template| {
            template
                .tags
                .iter()
                .any(|value| value.to_lowercase() == tag)
        });
    }
    if app.json {
        return app.print_json(&json!({"templates": &templates, "count": templates.len()}));
    }
    render::render_templates(app, &templates);
    Ok(())
}

fn parse_variable_spec(spec: &str) -> CliResult<TemplateVariable> {
    let (head, default) = match spec.split_once('=') {
        Some((head, value)) => (head, Some(value.to_string())),
        None => (spec, None),
    };
    let (name, kind) = match head.split_once(':') {
        Some((name, kind)) => (name, kind.parse::<VariableKind>()?),
        None => (head, VariableKind::Text),
    };
    let required = !name.ends_with('?');
    let name = name.trim_end_matches('?').trim().to_string();
    if name.is_empty() {
        return Err(CliError::Usage(format!("invalid variable spec `{spec}`")));
    }
    Ok(TemplateVariable {
        label: humanize(&name),
        name,
        default,
        required,
        kind,
        pattern: None,
        choices: Vec::new(),
    })
}

fn variables_from_specs(specs: &[String]) -> CliResult<Vec<TemplateVariable>> {
    specs.iter().map(|spec| parse_variable_spec(spec)).collect()
}

fn prompt_variables(content: &str) -> CliResult<Vec<TemplateVariable>> {
    let names = vaulta_core::template::variable_names(content).map_err(CliError::from)?;
    let mut variables = Vec::new();
    for name in names {
        let kind_index = render::ask_select(
            &format!("Type of `{name}`"),
            &[
                "text".to_string(),
                "number".to_string(),
                "port".to_string(),
                "path".to_string(),
            ],
            0,
        )?;
        let kind = match kind_index {
            1 => VariableKind::Number,
            2 => VariableKind::Port,
            3 => VariableKind::Path,
            _ => VariableKind::Text,
        };
        let default = render::ask_optional(&format!("Default for `{name}` (optional)"), "")?;
        variables.push(TemplateVariable {
            label: humanize(&name),
            name,
            default: if default.is_empty() {
                None
            } else {
                Some(default)
            },
            required: true,
            kind,
            pattern: None,
            choices: Vec::new(),
        });
    }
    Ok(variables)
}

fn add(app: &App, args: TemplateAddArgs) -> CliResult<()> {
    let interactive = app.interactive() && !args.no_prompt;
    let mut name = args.name.clone().unwrap_or_default();
    let mut content = args.content.clone().unwrap_or_default();
    let mut description = args.description.clone().unwrap_or_default();
    if interactive && (name.is_empty() || content.is_empty()) {
        if name.is_empty() {
            name = render::ask("Template name", None)?;
        }
        if content.is_empty() {
            content = render::ask("Command template (use {{variable}})", None)?;
        }
        if description.is_empty() {
            description = render::ask_optional("Description (optional)", "")?;
        }
    }
    if name.trim().is_empty() || content.trim().is_empty() {
        return Err(CliError::Usage(
            "template needs --name and --content (or run interactively)".into(),
        ));
    }
    let variables = if !args.variables.is_empty() {
        variables_from_specs(&args.variables)?
    } else if interactive {
        prompt_variables(&content)?
    } else {
        Vec::new()
    };
    let stamp = now();
    let tag_suggestion = vaulta_core::suggest::suggest(
        &content,
        args.shell.as_deref().map(parse_shell).transpose()?,
    );
    let template = CommandTemplate {
        id: new_id(),
        name,
        content,
        description,
        category: args.category.unwrap_or(tag_suggestion.category),
        shell: args.shell.as_deref().map(parse_shell).transpose()?,
        variables,
        tags: if args.tags.is_empty() {
            tag_suggestion.tags
        } else {
            args.tags
        },
        technologies: if args.technologies.is_empty() {
            tag_suggestion.technologies
        } else {
            args.technologies
        },
        favorite: false,
        usage_count: 0,
        created_at: stamp,
        updated_at: stamp,
        last_used_at: None,
    };
    let saved = app.vaulta.add_template(template)?;
    if app.json {
        return app.print_json(&saved);
    }
    println!(
        "{} {}",
        app.style.green("template saved"),
        app.style.bold(&saved.name)
    );
    println!("{}", app.style.cyan(&saved.content));
    if !saved.variables.is_empty() {
        let names: Vec<String> = saved
            .variables
            .iter()
            .map(|variable| variable.name.clone())
            .collect();
        println!(
            "{}",
            app.style.dim(&format!("variables: {}", names.join(", ")))
        );
    }
    println!(
        "{}",
        app.style.dim(&format!(
            "use it with `vaulta template use {}`",
            render::short_id(&saved.id)
        ))
    );
    Ok(())
}

fn show(app: &App, args: IdArgs) -> CliResult<()> {
    let template = app.vaulta.get_template(&args.id)?;
    if app.json {
        return app.print_json(&template);
    }
    render::render_template_detail(&template, &app.style);
    Ok(())
}

fn parse_values(specs: &[String]) -> CliResult<BTreeMap<String, String>> {
    let mut values = BTreeMap::new();
    for spec in specs {
        let (name, value) = spec
            .split_once('=')
            .ok_or_else(|| CliError::Usage(format!("value `{spec}` must be NAME=VALUE")))?;
        values.insert(name.trim().to_string(), value.to_string());
    }
    Ok(values)
}

fn use_template(app: &App, args: TemplateUseArgs) -> CliResult<()> {
    let template = app.vaulta.get_template(&args.id)?;
    let mut values = parse_values(&args.values)?;
    for variable in &template.variables {
        if values.contains_key(&variable.name) {
            continue;
        }
        if let Some(default) = &variable.default {
            values.insert(variable.name.clone(), default.clone());
            continue;
        }
        if app.interactive() && !args.print && !args.run {
            let value = render::ask(&format!("{} ({})", variable.label, variable.name), None)?;
            values.insert(variable.name.clone(), value);
        } else {
            return Err(CliError::Usage(format!(
                "missing variable `{}`; pass --value {}=... or use interactively",
                variable.name, variable.name
            )));
        }
    }
    let resolved = app.vaulta.resolve_template(&template.id, values)?;
    app.vaulta.store().record_template_use(&template.id)?;
    if app.json {
        return app.print_json(&resolved);
    }
    println!("{}", app.style.bold(&resolved.name));
    println!("{}", app.style.cyan(&resolved.command));
    println!(
        "{} {}",
        app.style.dim("risk   "),
        app.style.risk(resolved.risk)
    );
    for reason in &resolved.risk_reasons {
        println!("         - {reason}");
    }
    if args.print {
        return Ok(());
    }
    if args.run {
        return run_resolved(app, &resolved, args.yes, args.force);
    }
    if !app.interactive() {
        return Ok(());
    }
    let choice = render::ask_select(
        "What next?",
        &[
            "Copy to clipboard".to_string(),
            "Run it".to_string(),
            "Nothing".to_string(),
        ],
        0,
    )?;
    match choice {
        0 => match crate::cli::commands::set_clipboard(&resolved.command) {
            Ok(()) => println!("{}", app.style.green("copied")),
            Err(error) => {
                println!("{} {}", app.style.yellow("clipboard unavailable:"), error);
                println!("{}", resolved.command);
            }
        },
        1 => run_resolved(app, &resolved, false, false)?,
        _ => {}
    }
    Ok(())
}

fn run_resolved(
    app: &App,
    resolved: &vaulta_core::ResolvedCommand,
    yes: bool,
    force: bool,
) -> CliResult<()> {
    let request = crate::cli::commands::ExecuteRequest {
        text: resolved.command.clone(),
        shell: resolved.shell,
        cwd: None,
        env: Vec::new(),
        yes,
        force,
        dry_run: false,
        skip_prompt: false,
    };
    let result = crate::cli::commands::execute(app, &request)?;
    if let Some(result) = result {
        if !result.success {
            return Err(CliError::CommandFailed {
                code: result.exit_code.unwrap_or(1).max(1),
                message: format!("command failed ({})", result.summary()),
            });
        }
    }
    Ok(())
}

fn edit(app: &App, args: TemplateEditArgs) -> CliResult<()> {
    let mut template = app.vaulta.get_template(&args.id)?;
    let no_flags = args.name.is_none()
        && args.content.is_none()
        && args.description.is_none()
        && args.category.is_none()
        && args.shell.is_none()
        && args.variables.is_empty()
        && args.tags.is_none()
        && args.technologies.is_none();
    if no_flags {
        if !app.interactive() || app.json {
            return Err(CliError::Usage("edit needs at least one field flag".into()));
        }
        template.name = render::ask("Template name", Some(&template.name))?;
        template.content = render::ask("Command template", Some(&template.content))?;
        template.description = render::ask_optional("Description", &template.description)?;
        template.category = render::ask("Category", Some(&template.category))?;
        template.variables = prompt_variables(&template.content)?;
    } else {
        if let Some(name) = args.name {
            template.name = name;
        }
        if let Some(content) = args.content {
            template.content = content;
        }
        if let Some(description) = args.description {
            template.description = description;
        }
        if let Some(category) = args.category {
            template.category = category;
        }
        if let Some(shell) = args.shell.as_deref() {
            template.shell = if shell.is_empty() {
                None
            } else {
                Some(parse_shell(shell)?)
            };
        }
        if !args.variables.is_empty() {
            template.variables = variables_from_specs(&args.variables)?;
        } else {
            // The content may have gained variables; infer placeholders that have
            // no definition, keeping user-defined defaults intact.
            let names =
                vaulta_core::template::variable_names(&template.content).map_err(CliError::from)?;
            let mut variables = std::mem::take(&mut template.variables);
            variables.retain(|variable| names.contains(&variable.name));
            for name in names {
                if !variables.iter().any(|variable| variable.name == name) {
                    variables.push(TemplateVariable::new(name));
                }
            }
            template.variables = variables;
        }
        if let Some(tags) = args.tags {
            template.tags = tags;
        }
        if let Some(technologies) = args.technologies {
            template.technologies = technologies;
        }
    }
    let saved = app.vaulta.save_template(template)?;
    if app.json {
        return app.print_json(&saved);
    }
    println!(
        "{} {}",
        app.style.green("updated"),
        app.style.bold(&saved.name)
    );
    Ok(())
}

fn delete(app: &App, args: DeleteArgs) -> CliResult<()> {
    let template = app.vaulta.get_template(&args.id)?;
    if !args.yes {
        if !app.interactive() {
            return Err(CliError::Usage(
                "deletion needs confirmation; pass --yes".into(),
            ));
        }
        if !render::ask_confirm(&format!("Delete template `{}`?", template.name), false)? {
            return Err(CliError::Cancelled);
        }
    }
    let deleted = app.vaulta.delete_template(&template.id)?;
    if app.json {
        return app.print_json(&json!({"deleted": deleted.id, "name": deleted.name}));
    }
    println!("{} {}", app.style.green("deleted"), deleted.name);
    Ok(())
}

fn clone(app: &App, args: TemplateCloneArgs) -> CliResult<()> {
    let template = app.vaulta.clone_template(&args.id, args.name)?;
    if app.json {
        return app.print_json(&template);
    }
    println!(
        "{} {} ({})",
        app.style.green("cloned"),
        template.name,
        render::short_id(&template.id)
    );
    Ok(())
}
