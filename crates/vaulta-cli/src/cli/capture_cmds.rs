//! Capture commands: opt-in state, spool ingestion, review and promotion.

use serde::Serialize;
use serde_json::json;
use vaulta_core::models::{CaptureStatus, CapturedEntry, Risk, Shell};
use vaulta_core::CaptureInput;

use crate::args::{
    CaptureClearArgs, CaptureCommand, CaptureImportHistoryArgs, CaptureListArgs,
    CapturePromoteArgs, DeleteArgs, IdArgs,
};
use crate::cli::render;
use crate::cli::{parse_shell, App, CliError, CliResult};

pub fn dispatch(app: &App, command: CaptureCommand) -> CliResult<()> {
    match command {
        CaptureCommand::Enable => enable(app),
        CaptureCommand::Disable => disable(app),
        CaptureCommand::Status => status(app),
        CaptureCommand::Pause => pause(app, true),
        CaptureCommand::Resume => pause(app, false),
        CaptureCommand::List(args) => list(app, args),
        CaptureCommand::Review => review(app),
        CaptureCommand::Show(args) => show(app, args),
        CaptureCommand::Promote(args) => promote(app, args),
        CaptureCommand::Ignore(args) => ignore(app, args),
        CaptureCommand::Delete(args) => delete(app, args),
        CaptureCommand::Clear(args) => clear(app, args),
        CaptureCommand::ImportHistory(args) => import_history_cmd(app, args),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct HistoryImportReport {
    pub scanned: usize,
    pub stored: usize,
    pub redacted: usize,
    pub skipped: usize,
    pub promoted: usize,
    pub held_for_review: usize,
}

/// Read-only import from existing shell history files.
///
/// Every entry passes through Vaulta's exclusion rules and secret redactor.
/// When `auto_promote` is true, only frequent safe (normal/informational) and
/// non-redacted commands are promoted; everything else waits for review.
pub fn import_history_entries(
    app: &App,
    shell: Option<Shell>,
    limit: usize,
    auto_promote: bool,
    min_count: usize,
) -> CliResult<HistoryImportReport> {
    let entries = vaulta_shell::read_history(shell, limit.clamp(1, 2000));
    let mut report = HistoryImportReport {
        scanned: entries.len(),
        stored: 0,
        redacted: 0,
        skipped: 0,
        promoted: 0,
        held_for_review: 0,
    };
    let mut existing_commands: std::collections::BTreeSet<String> = if auto_promote {
        app.vaulta
            .list_commands(&vaulta_core::CommandFilter::default())?
            .into_iter()
            .map(|c| c.command.trim().to_ascii_lowercase())
            .collect()
    } else {
        Default::default()
    };

    for entry in entries {
        let outcome = app.vaulta.ingest_capture(CaptureInput {
            command: entry.command.clone(),
            shell: entry.shell,
            cwd: None,
            executed_at: entry.executed_at,
            exit_code: None,
        })?;
        if outcome.stored {
            report.stored += 1;
            if outcome.redacted {
                report.redacted += 1;
            }
        } else {
            report.skipped += 1;
            continue;
        }
        if !auto_promote {
            continue;
        }
        let risk = vaulta_core::risk::classify(&entry.command).risk;
        let is_safe = matches!(risk, Risk::Informational | Risk::Normal);
        let key = entry.command.trim().to_ascii_lowercase();
        let already_saved = existing_commands.contains(&key);
        if !outcome.redacted && is_safe && entry.count >= min_count && !already_saved {
            // Find the capture we just stored by exact match in recent New entries.
            if let Ok(new_captures) = app.vaulta.list_captures(Some(CaptureStatus::New), 500) {
                if let Some(found) = new_captures
                    .into_iter()
                    .find(|c| c.command == entry.command && c.shell == entry.shell && !c.redacted)
                {
                    if app.vaulta.promote_capture(&found.id, None).is_ok() {
                        existing_commands.insert(key);
                        report.promoted += 1;
                        continue;
                    }
                }
            }
        }
        report.held_for_review += 1;
    }
    Ok(report)
}

fn import_history_cmd(app: &App, args: CaptureImportHistoryArgs) -> CliResult<()> {
    let shell = args.shell.as_deref().map(parse_shell).transpose()?;
    let report = import_history_entries(
        app,
        shell,
        args.limit.clamp(1, 2000),
        args.promote,
        args.min_count.max(1),
    )?;
    if app.json {
        return app.print_json(&report);
    }
    println!(
        "{} scanned {} history command(s): {} stored, {} redacted, {} promoted, {} skipped",
        app.style.green("ok:"),
        report.scanned,
        report.stored,
        report.redacted,
        report.promoted,
        report.skipped
    );
    if report.held_for_review > 0 {
        println!(
            "{} {} risky/redacted/rare entry(s) held for review (`vaulta capture review`).",
            app.style.dim("note:"),
            report.held_for_review
        );
    } else if report.stored > 0 && !args.promote {
        println!(
            "{} review with `vaulta capture review` (or pass `--promote` for safe frequent ones).",
            app.style.dim("next:")
        );
    }
    Ok(())
}

fn enable(app: &App) -> CliResult<()> {
    let paths = app.vaulta.paths();
    paths.ensure()?;
    std::fs::write(&paths.capture_enabled_marker, b"enabled\n")?;
    let _ = std::fs::remove_file(&paths.capture_paused_marker);
    crate::cli::admin::set_config_value(app, "capture.enabled", "true")?;
    if app.json {
        return app.print_json(&json!({
            "capture": true,
            "paused": false,
            "hooks": installed_hooks(),
        }));
    }
    println!("{} capture enabled", app.style.green("ok:"));
    let hooks = installed_hooks();
    if hooks.is_empty() {
        println!(
            "{} no shell integration found. Run `vaulta init` so commands can be captured.",
            app.style.yellow("note:")
        );
    } else {
        println!(
            "{} hooks installed for: {}",
            app.style.dim("info:"),
            hooks.join(", ")
        );
    }
    println!(
        "{} only commands executed after enabling are recorded; review with `vaulta capture review`.",
        app.style.dim("info:")
    );
    Ok(())
}

fn disable(app: &App) -> CliResult<()> {
    let paths = app.vaulta.paths();
    let _ = std::fs::remove_file(&paths.capture_enabled_marker);
    let _ = std::fs::remove_file(&paths.capture_paused_marker);
    crate::cli::admin::set_config_value(app, "capture.enabled", "false")?;
    if app.json {
        return app.print_json(&json!({"capture": false}));
    }
    println!("{} capture disabled", app.style.green("ok:"));
    Ok(())
}

fn pause(app: &App, paused: bool) -> CliResult<()> {
    let paths = app.vaulta.paths();
    paths.ensure()?;
    if paused {
        std::fs::write(&paths.capture_paused_marker, b"paused\n")?;
    } else {
        let _ = std::fs::remove_file(&paths.capture_paused_marker);
    }
    if app.json {
        return app.print_json(&json!({"paused": paused, "enabled": paths.capture_enabled()}));
    }
    println!(
        "{} capture {}",
        app.style.green("ok:"),
        if paused { "paused" } else { "resumed" }
    );
    Ok(())
}

fn installed_hooks() -> Vec<String> {
    vaulta_shell::detected_shells()
        .into_iter()
        .filter(|detected| vaulta_shell::is_installed(&detected.profile))
        .map(|detected| detected.shell.as_str().to_string())
        .collect()
}

fn status(app: &App) -> CliResult<()> {
    let paths = app.vaulta.paths();
    let hooks = installed_hooks();
    let pending_files = vaulta_shell::pending_spool_files(&paths.spool_dir);
    let pending_captures = app
        .vaulta
        .list_captures(Some(CaptureStatus::New), 1_000_000)?
        .len();
    let enabled = paths.capture_enabled();
    if app.json {
        return app.print_json(&json!({
            "enabled": enabled,
            "paused": paths.capture_paused_marker.exists(),
            "hooks": hooks,
            "pending_spool_files": pending_files,
            "pending_captures": pending_captures,
            "redact_secrets": app.vaulta.config().capture.redact_secrets,
            "exclude_patterns": app.vaulta.config().capture.exclude_patterns,
            "exclude_directories": app.vaulta.config().capture.exclude_directories,
        }));
    }
    let style = &app.style;
    println!(
        "{} {}",
        style.dim("enabled  "),
        if enabled {
            style.green("yes")
        } else {
            "no".to_string()
        }
    );
    println!(
        "{} {}",
        style.dim("paused   "),
        if paths.capture_paused_marker.exists() {
            "yes"
        } else {
            "no"
        }
    );
    println!(
        "{} {}",
        style.dim("hooks    "),
        if hooks.is_empty() {
            "none (run `vaulta init`)".to_string()
        } else {
            hooks.join(", ")
        }
    );
    println!("{} {pending_files} pending file(s)", style.dim("spool    "));
    println!(
        "{} {pending_captures} capture(s) to review",
        style.dim("awaiting ")
    );
    println!(
        "{} {}",
        style.dim("redaction"),
        if app.vaulta.config().capture.redact_secrets {
            "on (best effort)"
        } else {
            "off"
        }
    );
    if !enabled {
        println!(
            "\n{}",
            style.dim("Capture is opt-in: `vaulta capture enable`.")
        );
    }
    Ok(())
}

pub struct IngestSummary {
    pub stored: usize,
    pub redacted: usize,
    pub skipped: usize,
}

pub fn ingest_pending(app: &App) -> CliResult<IngestSummary> {
    let paths = app.vaulta.paths();
    let records = vaulta_shell::drain_spool(&paths.spool_dir)?;
    let mut summary = IngestSummary {
        stored: 0,
        redacted: 0,
        skipped: 0,
    };
    for record in records {
        let outcome = app.vaulta.ingest_capture(CaptureInput {
            command: record.command,
            shell: record.shell,
            cwd: record.cwd,
            executed_at: Some(record.executed_at),
            exit_code: record.exit_code,
        })?;
        if outcome.stored {
            summary.stored += 1;
            if outcome.redacted {
                summary.redacted += 1;
            }
        } else {
            summary.skipped += 1;
        }
    }
    Ok(summary)
}

fn list(app: &App, args: CaptureListArgs) -> CliResult<()> {
    let summary = ingest_pending(app)?;
    let status = if args.all {
        None
    } else {
        Some(CaptureStatus::New)
    };
    let captures = app
        .vaulta
        .list_captures(status, args.limit.clamp(1, 5000))?;
    if app.json {
        return app.print_json(&json!({
            "captures": &captures,
            "ingested": summary.stored,
            "skipped": summary.skipped,
            "redacted": summary.redacted,
        }));
    }
    if summary.stored > 0 {
        app.say(format!(
            "{} {} captured command(s) ingested{}",
            app.style.green("ok:"),
            summary.stored,
            if summary.redacted > 0 {
                format!(", {} redacted", summary.redacted)
            } else {
                String::new()
            }
        ));
    }
    if captures.is_empty() {
        println!("No captured commands waiting. Capture is opt-in: `vaulta capture status`.");
        return Ok(());
    }
    for (index, capture) in captures.iter().enumerate() {
        render_capture(app, capture, index + 1);
    }
    println!("\n{} capture(s)", captures.len());
    Ok(())
}

fn render_capture(app: &App, capture: &CapturedEntry, index: usize) {
    let style = &app.style;
    println!(
        "{:>3}. {} {} {} {}",
        index,
        style.dim(render::short_id(&capture.id)),
        style.dim(capture.shell.as_str()),
        style.dim(&capture.executed_at.format("%Y-%m-%d %H:%M").to_string()),
        if capture.redacted {
            style.yellow("[redacted]")
        } else {
            String::new()
        }
    );
    println!("     {}", style.cyan(&capture.command));
    let risk = vaulta_core::risk::classify(&capture.command).risk;
    println!(
        "     {}",
        style.dim(&format!(
            "risk {}  status {}  cwd {}",
            risk,
            capture.status,
            capture.cwd.clone().unwrap_or_else(|| "-".into())
        ))
    );
}

fn show(app: &App, args: IdArgs) -> CliResult<()> {
    let capture = app.vaulta.get_capture(&args.id)?;
    if app.json {
        return app.print_json(&capture);
    }
    render_capture(app, &capture, 1);
    let assessment = vaulta_core::risk::classify(&capture.command);
    println!("\n{}", app.style.bold("Safety"));
    for reason in assessment.reasons {
        println!("  - {reason}");
    }
    Ok(())
}

fn promote(app: &App, args: CapturePromoteArgs) -> CliResult<()> {
    let capture = app.vaulta.get_capture(&args.id)?;
    let name = match args.name {
        Some(name) => name,
        None if app.interactive() => {
            let suggestion = vaulta_core::suggest::suggest(&capture.command, Some(capture.shell));
            render::ask("Name for the saved command", Some(&suggestion.name))?
        }
        None => String::new(),
    };
    let command = app.vaulta.promote_capture(
        &capture.id,
        if name.trim().is_empty() {
            None
        } else {
            Some(name)
        },
    )?;
    if app.json {
        return app.print_json(&command);
    }
    println!(
        "{} {}",
        app.style.green("promoted"),
        render::command_line(&app.style, &command)
    );
    println!("{}", app.style.cyan(&command.command));
    Ok(())
}

fn ignore(app: &App, args: IdArgs) -> CliResult<()> {
    app.vaulta.ignore_capture(&args.id)?;
    if app.json {
        return app.print_json(&json!({"ignored": args.id}));
    }
    println!(
        "{} ignored {}",
        app.style.green("ok:"),
        render::short_id(&args.id)
    );
    Ok(())
}

fn delete(app: &App, args: DeleteArgs) -> CliResult<()> {
    if !args.yes {
        if !app.interactive() {
            return Err(CliError::Usage(
                "deletion needs confirmation; pass --yes".into(),
            ));
        }
        if !render::ask_confirm("Delete this captured command?", false)? {
            return Err(CliError::Cancelled);
        }
    }
    app.vaulta.delete_capture(&args.id)?;
    if app.json {
        return app.print_json(&json!({"deleted": args.id}));
    }
    println!("{} deleted", app.style.green("ok:"));
    Ok(())
}

fn clear(app: &App, args: CaptureClearArgs) -> CliResult<()> {
    if !args.yes {
        if !app.interactive() {
            return Err(CliError::Usage(
                "clearing history needs confirmation; pass --yes".into(),
            ));
        }
        if !render::ask_confirm(
            "Delete ALL captured shell history? Saved commands are untouched.",
            false,
        )? {
            return Err(CliError::Cancelled);
        }
    }
    let removed = app.vaulta.clear_captures()?;
    if app.json {
        return app.print_json(&json!({"cleared": removed}));
    }
    println!(
        "{} {} captured command(s) deleted",
        app.style.green("ok:"),
        removed
    );
    Ok(())
}

fn review(app: &App) -> CliResult<()> {
    let summary = ingest_pending(app)?;
    if summary.stored > 0 {
        println!(
            "{} {} command(s) ingested{}",
            app.style.green("ok:"),
            summary.stored,
            if summary.redacted > 0 {
                format!(" ({} redacted)", summary.redacted)
            } else {
                String::new()
            }
        );
    }
    let captures = app.vaulta.list_captures(Some(CaptureStatus::New), 100)?;
    if captures.is_empty() {
        println!("Nothing to review.");
        return Ok(());
    }
    if !app.interactive() {
        println!(
            "{} interactive review needs a terminal. Use `vaulta capture list` then \
             `vaulta capture promote <id>`.",
            app.style.yellow("note:")
        );
        return Ok(());
    }
    let mut promoted = 0;
    let mut ignored = 0;
    for capture in captures {
        println!();
        render_capture(app, &capture, promoted + ignored + 1);
        let choice = render::ask_select(
            "Action",
            &[
                "Promote to knowledge base".to_string(),
                "Ignore".to_string(),
                "Delete this capture".to_string(),
                "Leave for later (stop review)".to_string(),
            ],
            0,
        )?;
        match choice {
            0 => {
                let suggestion =
                    vaulta_core::suggest::suggest(&capture.command, Some(capture.shell));
                let name = render::ask("Name", Some(&suggestion.name))?;
                let command = app.vaulta.promote_capture(
                    &capture.id,
                    if name.trim().is_empty() {
                        None
                    } else {
                        Some(name)
                    },
                )?;
                println!(
                    "{} {}",
                    app.style.green("saved"),
                    render::command_line(&app.style, &command)
                );
                promoted += 1;
            }
            1 => {
                app.vaulta.ignore_capture(&capture.id)?;
                ignored += 1;
            }
            2 => {
                app.vaulta.delete_capture(&capture.id)?;
            }
            _ => break,
        }
    }
    println!(
        "\n{} promoted, {} ignored, {} left for later",
        promoted,
        ignored,
        app.vaulta
            .list_captures(Some(CaptureStatus::New), 1000)?
            .len()
    );
    Ok(())
}
