//! Workflow commands and the interactive workflow runner.

use serde_json::json;
use vaulta_core::models::{new_id, now, RunStatus, Workflow, WorkflowStep};
use vaulta_core::service::{StepDecision, WorkflowObserver};
use vaulta_core::Risk;

use crate::args::{
    DeleteArgs, WorkflowAddArgs, WorkflowCommand, WorkflowEditArgs, WorkflowRunArgs,
    WorkflowRunsArgs, WorkflowShowArgs,
};
use crate::cli::render::{self, Style};
use crate::cli::{App, CliError, CliResult};

pub fn dispatch(app: &App, command: WorkflowCommand) -> CliResult<()> {
    match command {
        WorkflowCommand::List => list(app),
        WorkflowCommand::Add(args) => add(app, args),
        WorkflowCommand::Show(args) => show(app, args),
        WorkflowCommand::Run(args) => run(app, args),
        WorkflowCommand::Edit(args) => edit(app, args),
        WorkflowCommand::Delete(args) => delete(app, args),
        WorkflowCommand::Runs(args) => runs(app, args),
    }
}

fn list(app: &App) -> CliResult<()> {
    let workflows = app.vaulta.list_workflows()?;
    if app.json {
        return app.print_json(&json!({"workflows": &workflows, "count": workflows.len()}));
    }
    render::render_workflows(app, &workflows);
    Ok(())
}

fn parse_steps(specs: &[String]) -> CliResult<Vec<WorkflowStep>> {
    let mut steps = Vec::new();
    for (index, spec) in specs.iter().enumerate() {
        let (name, command) = match spec.split_once("::") {
            Some((name, command)) => (name.trim().to_string(), command.trim().to_string()),
            None => {
                let command = spec.trim().to_string();
                let name = command.chars().take(40).collect::<String>();
                (name, command)
            }
        };
        if command.is_empty() {
            return Err(CliError::Usage(format!(
                "step {} has no command",
                index + 1
            )));
        }
        steps.push(WorkflowStep {
            id: new_id(),
            position: index as i64,
            name,
            command,
            template_id: None,
            description: String::new(),
            cwd: None,
            env: Vec::new(),
            confirm: true,
            continue_on_error: None,
            risk: Risk::Normal,
        });
    }
    Ok(steps)
}

fn prompt_steps() -> CliResult<Vec<WorkflowStep>> {
    let mut steps: Vec<WorkflowStep> = Vec::new();
    loop {
        let default_name = format!("Step {}", steps.len() + 1);
        let name = render::ask("Step name", Some(&default_name))?;
        let command = render::ask("Command", None)?;
        if command.trim().is_empty() {
            return Err(CliError::Usage("step command cannot be empty".into()));
        }
        steps.push(WorkflowStep {
            id: new_id(),
            position: steps.len() as i64,
            name: if name.trim().is_empty() {
                default_name
            } else {
                name
            },
            command,
            template_id: None,
            description: String::new(),
            cwd: None,
            env: Vec::new(),
            confirm: true,
            continue_on_error: None,
            risk: Risk::Normal,
        });
        if !render::ask_confirm("Add another step?", true)? {
            break;
        }
    }
    Ok(steps)
}

fn add(app: &App, args: WorkflowAddArgs) -> CliResult<()> {
    let interactive = app.interactive() && !args.no_prompt && args.steps.is_empty();
    let mut workflow = Workflow {
        id: new_id(),
        name: args.name.unwrap_or_default(),
        description: args.description.unwrap_or_default(),
        continue_on_error: args.continue_on_error,
        created_at: now(),
        updated_at: now(),
        last_run_at: None,
        last_status: None,
        steps: Vec::new(),
    };
    if interactive {
        if workflow.name.trim().is_empty() {
            workflow.name = render::ask("Workflow name", None)?;
        }
        if workflow.description.is_empty() {
            workflow.description = render::ask_optional("Description (optional)", "")?;
        }
        workflow.continue_on_error = render::ask_confirm(
            "Continue with later steps when one fails?",
            workflow.continue_on_error,
        )?;
        workflow.steps = prompt_steps()?;
    } else {
        workflow.steps = parse_steps(&args.steps)?;
    }
    if workflow.name.trim().is_empty() {
        return Err(CliError::Usage(
            "workflow needs --name (or run interactively)".into(),
        ));
    }
    let saved = app.vaulta.add_workflow(workflow)?;
    if app.json {
        return app.print_json(&saved);
    }
    println!(
        "{} {} ({} steps)",
        app.style.green("workflow saved"),
        app.style.bold(&saved.name),
        saved.steps.len()
    );
    println!(
        "{}",
        app.style.dim(&format!(
            "preview with `vaulta workflow show {}`, run with `vaulta workflow run {}`",
            render::short_id(&saved.id),
            render::short_id(&saved.id)
        ))
    );
    Ok(())
}

fn show(app: &App, args: WorkflowShowArgs) -> CliResult<()> {
    let workflow = app.vaulta.get_workflow(&args.id)?;
    let last_run = if args.last_run {
        app.vaulta
            .workflow_runs(Some(&workflow.id), 1)?
            .into_iter()
            .next()
    } else {
        None
    };
    if app.json {
        return app.print_json(&json!({"workflow": workflow, "last_run": last_run}));
    }
    render::render_workflow_detail(&workflow, &app.style);
    if let Some(run) = last_run {
        println!();
        render::render_run(app, &run, true);
    }
    Ok(())
}

struct CliObserver {
    style: Style,
    yes: bool,
    no_confirm: bool,
    interactive: bool,
}

impl WorkflowObserver for CliObserver {
    fn workflow_started(&mut self, workflow: &Workflow) {
        println!(
            "{} {} ({} steps)",
            self.style.bold("workflow"),
            workflow.name,
            workflow.steps.len()
        );
    }

    fn step_started(&mut self, step: &WorkflowStep, index: usize, total: usize) {
        println!("{}", render::step_preview(step, index, total, &self.style));
    }

    fn confirm_step(&mut self, step: &WorkflowStep, _index: usize, risk: Risk) -> StepDecision {
        if self.yes {
            return StepDecision::Run;
        }
        if !self.interactive {
            return StepDecision::Cancel;
        }
        if (self.no_confirm || !step.confirm) && !risk.requires_confirmation() {
            return StepDecision::Run;
        }
        match render::ask_confirm(&format!("Run step `{}`?", step.name), false) {
            Ok(true) => StepDecision::Run,
            _ => StepDecision::Cancel,
        }
    }

    fn step_finished(&mut self, _step: &WorkflowStep, result: &vaulta_core::ExecResult) {
        println!(
            "    {} in {} ms",
            if result.success {
                self.style.green("ok")
            } else {
                self.style.red(&result.summary())
            },
            result.duration_ms
        );
        for line in result.stdout.lines().take(15) {
            println!("    {line}");
        }
        for line in result.stderr.lines().take(15) {
            println!("    {}", self.style.red(line));
        }
    }

    fn workflow_finished(&mut self, run: &vaulta_core::WorkflowRun) {
        println!(
            "{} {}",
            self.style.dim("finished"),
            self.style.status(run.status)
        );
    }
}

fn run(app: &App, args: WorkflowRunArgs) -> CliResult<()> {
    let workflow = app.vaulta.get_workflow(&args.id)?;
    let risky = workflow
        .steps
        .iter()
        .filter(|step| step.risk.requires_confirmation())
        .count();
    let interactive = app.interactive();

    if !interactive && !args.yes && !args.dry_run {
        return Err(CliError::Usage(
            "workflow execution needs confirmation in a non-interactive session; pass --yes".into(),
        ));
    }
    if args.yes && !args.force && risky > 0 {
        return Err(CliError::Safety(format!(
            "{risky} step(s) are elevated, destructive or unknown; --yes alone is not enough, review them and pass --force"
        )));
    }
    if args.dry_run {
        if app.json {
            return app.print_json(&json!({
                "dry_run": true,
                "workflow": &workflow,
                "risky_steps": risky,
            }));
        }
        println!(
            "{} {} ({} steps, dry run)",
            app.style.bold("workflow"),
            workflow.name,
            workflow.steps.len()
        );
        for (index, step) in workflow.ordered_steps().iter().enumerate() {
            println!(
                "{}",
                render::step_preview(step, index, workflow.steps.len(), &app.style)
            );
        }
        return Ok(());
    }

    let mut observer = CliObserver {
        style: app.style,
        yes: args.yes,
        no_confirm: args.no_confirm,
        interactive,
    };
    let run = app.vaulta.run_workflow(
        &workflow.id,
        &vaulta_core::WorkflowRunOptions::default(),
        &mut observer,
    )?;
    if app.json {
        app.print_json(&run)?;
    }
    if run.status == RunStatus::Failed {
        let code = run
            .steps
            .iter()
            .find(|step| step.status == RunStatus::Failed)
            .and_then(|step| step.exit_code)
            .unwrap_or(1)
            .max(1);
        return Err(CliError::CommandFailed {
            code,
            message: format!("workflow finished with status {}", run.status),
        });
    }
    if run.status == RunStatus::Cancelled {
        return Err(CliError::CommandFailed {
            code: 130,
            message: "workflow cancelled".into(),
        });
    }
    Ok(())
}

fn edit(app: &App, args: WorkflowEditArgs) -> CliResult<()> {
    let mut workflow = app.vaulta.get_workflow(&args.id)?;
    let no_flags = args.name.is_none()
        && args.description.is_none()
        && args.continue_on_error.is_none()
        && args.steps.is_empty();
    if no_flags {
        if !app.interactive() || app.json {
            return Err(CliError::Usage("edit needs at least one field flag".into()));
        }
        workflow.name = render::ask("Workflow name", Some(&workflow.name))?;
        workflow.description = render::ask_optional("Description", &workflow.description)?;
        workflow.continue_on_error = render::ask_confirm(
            "Continue with later steps when one fails?",
            workflow.continue_on_error,
        )?;
        if render::ask_confirm("Replace the steps?", false)? {
            workflow.steps = prompt_steps()?;
        }
    } else {
        if let Some(name) = args.name {
            workflow.name = name;
        }
        if let Some(description) = args.description {
            workflow.description = description;
        }
        if let Some(continue_on_error) = args.continue_on_error {
            workflow.continue_on_error = continue_on_error;
        }
        if !args.steps.is_empty() {
            workflow.steps = parse_steps(&args.steps)?;
        }
    }
    let saved = app.vaulta.save_workflow(workflow)?;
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
    let workflow = app.vaulta.get_workflow(&args.id)?;
    if !args.yes {
        if !app.interactive() {
            return Err(CliError::Usage(
                "deletion needs confirmation; pass --yes".into(),
            ));
        }
        if !render::ask_confirm(&format!("Delete workflow `{}`?", workflow.name), false)? {
            return Err(CliError::Cancelled);
        }
    }
    let deleted = app.vaulta.delete_workflow(&workflow.id)?;
    if app.json {
        return app.print_json(&json!({"deleted": deleted.id, "name": deleted.name}));
    }
    println!("{} {}", app.style.green("deleted"), deleted.name);
    Ok(())
}

fn runs(app: &App, args: WorkflowRunsArgs) -> CliResult<()> {
    let workflow_id = match &args.workflow {
        Some(id) => Some(app.vaulta.get_workflow(id)?.id),
        None => None,
    };
    let runs = app
        .vaulta
        .workflow_runs(workflow_id.as_deref(), args.limit.clamp(1, 200))?;
    if app.json {
        return app.print_json(&json!({"runs": &runs, "count": runs.len()}));
    }
    if runs.is_empty() {
        println!("No workflow runs recorded yet.");
        return Ok(());
    }
    for run in runs {
        render::render_run(app, &run, false);
        println!();
    }
    Ok(())
}
