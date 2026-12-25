//! `vaulta auto`: zero-entry workspace bootstrap.
//!
//! Auto-detects the current repository/project, registers it, saves discovered
//! commands (idempotently), and optionally imports/safely promotes existing
//! shell history. Never executes any discovered or imported command.

use std::path::PathBuf;

use serde_json::json;

use crate::args::AutoArgs;
use crate::cli::capture_cmds::{self, HistoryImportReport};
use crate::cli::render;
use crate::cli::{App, CliError, CliResult};

pub fn run(app: &App, args: AutoArgs) -> CliResult<()> {
    let dir = match &args.dir {
        Some(path) => PathBuf::from(path),
        None => std::env::current_dir().map_err(CliError::Io)?,
    };
    let import_history = args.history || args.promote_history;

    if args.dry_run {
        let context = app.vaulta.detect_workspace(&dir);
        let history_preview = if import_history {
            let entries = vaulta_shell::read_history(None, args.limit.clamp(1, 1000));
            Some(entries)
        } else {
            None
        };
        if app.json {
            return app.print_json(&json!({
                "dry_run": true,
                "dir": dir,
                "workspace": context,
                "history_candidates": history_preview,
            }));
        }
        match context {
            Some(ctx) => {
                println!(
                    "{} {} ({})",
                    app.style.bold("detected"),
                    app.style.bold(&ctx.name),
                    app.style.dim(&ctx.root.display().to_string())
                );
                if !ctx.technologies.is_empty() {
                    println!(
                        "  {} {}",
                        app.style.dim("tech   "),
                        ctx.technologies.join(", ")
                    );
                }
                if let Some(pm) = &ctx.package_manager {
                    println!("  {} {}", app.style.dim("pm     "), pm);
                }
                if !ctx.sources.is_empty() {
                    println!("  {} {}", app.style.dim("sources"), ctx.sources.join(", "));
                }
                println!(
                    "\n{}",
                    app.style
                        .bold(&format!("Commands ({})", ctx.commands.len()))
                );
                for cmd in &ctx.commands {
                    println!(
                        "  - {} [{}] {}",
                        app.style.bold(&cmd.name),
                        app.style.risk(cmd.risk),
                        app.style.dim(&format!("({})", cmd.source))
                    );
                    println!("    {}", app.style.cyan(&cmd.command));
                }
            }
            None => {
                println!(
                    "{} no git repo or project manifest found in {}",
                    app.style.yellow("note:"),
                    dir.display()
                );
            }
        }
        if let Some(entries) = history_preview {
            println!(
                "\n{}",
                app.style
                    .bold(&format!("Shell history candidates ({})", entries.len()))
            );
            for entry in entries.iter().take(15) {
                println!(
                    "  - {:>2}x [{}] {}",
                    entry.count,
                    entry.shell.as_str(),
                    app.style.cyan(&entry.command)
                );
            }
            if entries.len() > 15 {
                println!(
                    "  {}",
                    app.style
                        .dim(&format!("... and {} more", entries.len() - 15))
                );
            }
        }
        println!("\n{}", app.style.dim("dry run: nothing saved"));
        return Ok(());
    }

    let sync_result = if app.vaulta.detect_workspace(&dir).is_some() {
        Some(app.vaulta.sync_workspace(&dir, !args.no_save)?)
    } else {
        None
    };

    let history_report: Option<HistoryImportReport> = if import_history {
        Some(capture_cmds::import_history_entries(
            app,
            None,
            args.limit.clamp(1, 1000),
            args.promote_history,
            args.min_count.max(1),
        )?)
    } else {
        None
    };

    if sync_result.is_none() && history_report.is_none() {
        return Err(CliError::Usage(format!(
            "no git repo or project manifest found in {} (pass --history to bootstrap from shell history)",
            dir.display()
        )));
    }

    if app.json {
        return app.print_json(&json!({
            "workspace": sync_result,
            "history": history_report,
        }));
    }

    if let Some(result) = sync_result {
        println!(
            "{} project {} ({})",
            app.style.green(if result.project_created {
                "created"
            } else {
                "synced"
            }),
            app.style.bold(&result.project.name),
            app.style.dim(&result.context.root.display().to_string())
        );
        if !result.context.technologies.is_empty() {
            println!(
                "  {} {}",
                app.style.dim("tech    "),
                result.context.technologies.join(", ")
            );
        }
        println!(
            "  {} {} added, {} already saved",
            app.style.dim("commands"),
            result.commands_added.len(),
            result.commands_skipped
        );
        for cmd in result.commands_added.iter().take(12) {
            println!(
                "    {} {}  {}",
                app.style.dim(render::short_id(&cmd.id)),
                app.style.bold(&cmd.name),
                app.style.cyan(&cmd.command)
            );
        }
        if result.commands_added.len() > 12 {
            println!(
                "    {}",
                app.style.dim(&format!(
                    "... and {} more (run `vaulta list --project \"{}\"`)",
                    result.commands_added.len() - 12,
                    result.project.name
                ))
            );
        }
    }

    if let Some(report) = history_report {
        println!(
            "\n{} {} history command(s) imported ({} redacted, {} promoted, {} skipped)",
            app.style.green("history:"),
            report.stored,
            report.redacted,
            report.promoted,
            report.skipped
        );
        if report.held_for_review > 0 {
            println!(
                "  {}",
                app.style.dim(&format!(
                    "{} risky/redacted/rare entry(s) held for review (`vaulta capture review`)",
                    report.held_for_review
                ))
            );
        }
    }

    println!(
        "\n{}",
        app.style
            .dim("try: `vaulta suggest` or `vaulta advise \"run tests\"`")
    );
    Ok(())
}
