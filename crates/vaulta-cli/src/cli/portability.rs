//! Export, import, encrypted sync and database backups.

use std::path::PathBuf;

use chrono::Utc;
use serde_json::json;
use vaulta_sync::archive::{self, Archive};
use vaulta_sync::merge::{import_snapshot, ImportOptions, ImportReport};

use crate::args::{BackupArgs, ExportArgs, ImportArgs, SyncArgs, SyncCommand};
use crate::cli::render;
use crate::cli::{App, CliError, CliResult};

pub fn export(app: &App, args: ExportArgs) -> CliResult<()> {
    let mut snapshot = app.vaulta.snapshot(args.include_captures)?;
    let included_commands = snapshot.commands.len();
    if !args.projects.is_empty() {
        archive::filter_by_projects(&mut snapshot, &args.projects);
    }
    let passphrase = if args.encrypted {
        Some(render::resolve_passphrase(
            args.passphrase.clone(),
            app.interactive(),
            true,
            "encrypted export",
        )?)
    } else {
        if args.passphrase.is_some() {
            return Err(CliError::Usage(
                "--passphrase is only used with --encrypted".into(),
            ));
        }
        None
    };

    let archive = Archive::new(snapshot);
    let mut bytes = archive::to_json(&archive, !args.compact)?;
    if let Some(passphrase) = &passphrase {
        bytes = vaulta_security::encrypt(&bytes, passphrase)?;
    }

    let path = match &args.output {
        Some(path) => PathBuf::from(path),
        None => {
            let stamp = Utc::now().format("%Y%m%d-%H%M%S");
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(format!("vaulta-export-{stamp}.vaulta"))
        }
    };
    if path.exists() {
        return Err(CliError::Usage(format!(
            "{} already exists; choose another path with --output",
            path.display()
        )));
    }
    archive::write(&path, &bytes)?;

    let summary = json!({
        "file": &path,
        "encrypted": passphrase.is_some(),
        "commands": included_commands,
        "exported_commands": archive.snapshot.commands.len(),
        "templates": archive.snapshot.templates.len(),
        "workflows": archive.snapshot.workflows.len(),
        "projects": archive.snapshot.projects.len(),
        "captures_included": args.include_captures,
        "bytes": bytes.len(),
        "sha256_hint": "use your OS tools to verify the file",
    });
    if app.json {
        return app.print_json(&summary);
    }
    println!(
        "{} {} ({} commands, {} bytes{})",
        app.style.green("exported"),
        path.display(),
        archive.snapshot.commands.len(),
        bytes.len(),
        if passphrase.is_some() {
            ", encrypted"
        } else {
            ""
        }
    );
    if !args.include_captures {
        println!(
            "{} captured shell history is excluded by default (--include-captures).",
            app.style.dim("note:")
        );
    }
    if let Some(passphrase) = &passphrase {
        let _ = passphrase;
        println!(
            "{} the same passphrase decrypts it on the other machine; there is no recovery.",
            app.style.dim("note:")
        );
    }
    Ok(())
}

pub fn import(app: &App, args: ImportArgs) -> CliResult<()> {
    let path = PathBuf::from(&args.file);
    let bytes = std::fs::read(&path)
        .map_err(|error| CliError::Usage(format!("cannot read {}: {error}", path.display())))?;
    let passphrase = if vaulta_security::is_encrypted(&bytes) {
        Some(render::resolve_passphrase(
            args.passphrase.clone(),
            app.interactive(),
            false,
            "encrypted import",
        )?)
    } else {
        None
    };
    let archive = archive::from_bytes(&bytes, passphrase.as_deref())?;
    let report = import_snapshot(
        app.vaulta.store(),
        &archive.snapshot,
        &ImportOptions {
            dry_run: args.dry_run,
        },
    )?;
    if app.json {
        return app.print_json(&json!({
            "dry_run": args.dry_run,
            "source": {
                "device_id": archive.snapshot.device_id,
                "created_at": archive.snapshot.created_at,
                "file": &path,
                "encrypted": passphrase.is_some(),
            },
            "report": report,
        }));
    }
    print_import_report(app, &report, args.dry_run);
    Ok(())
}

fn print_import_report(app: &App, report: &ImportReport, dry_run: bool) {
    let style = &app.style;
    println!(
        "{} from device {}",
        if dry_run {
            style.yellow("dry run")
        } else {
            style.green("imported")
        },
        style.dim(&report.source_device)
    );
    println!(
        "  commands   +{} ~{} skipped {}",
        report.added_commands, report.updated_commands, report.skipped_commands
    );
    println!(
        "  templates  +{} ~{}",
        report.added_templates, report.updated_templates
    );
    println!(
        "  workflows  +{} ~{}",
        report.added_workflows, report.updated_workflows
    );
    println!(
        "  projects   +{} ~{}",
        report.added_projects, report.updated_projects
    );
    if report.added_captures > 0 {
        println!("  captures   +{}", report.added_captures);
    }
    if report.deleted_entities > 0 {
        println!("  deletions  {}", report.deleted_entities);
    }
    if !report.duplicates.is_empty() {
        println!("\n{}", style.yellow("possible duplicates (not merged)"));
        for duplicate in report.duplicates.iter().take(10) {
            println!(
                "  {} ({:.0}% similar) {}",
                duplicate.name,
                duplicate.similarity * 100.0,
                style.dim(render::short_id(&duplicate.command_id))
            );
        }
    }
    if !report.conflicts.is_empty() {
        println!("\n{}", style.yellow("conflicts (local copy kept)"));
        for conflict in report.conflicts.iter().take(20) {
            println!(
                "  {} `{}` {:?}",
                conflict.entity, conflict.name, conflict.resolution
            );
        }
    }
    for warning in &report.warnings {
        println!("{} {warning}", style.yellow("warning:"));
    }
}

fn sync_options(app: &App, args: &SyncArgs) -> CliResult<vaulta_sync::SyncOptions> {
    let passphrase =
        render::resolve_passphrase(args.passphrase.clone(), app.interactive(), false, "sync")?;
    let mut options = vaulta_sync::SyncOptions::new(&args.dir, passphrase);
    options.include_captures = args.include_captures;
    Ok(options)
}

pub fn sync(app: &App, command: SyncCommand) -> CliResult<()> {
    match command {
        SyncCommand::Push(args) => {
            let options = sync_options(app, &args)?;
            let report = vaulta_sync::push(app.vaulta.store(), &options)?;
            if app.json {
                return app.print_json(&report);
            }
            println!(
                "{} {} ({} commands, {} bytes encrypted)",
                app.style.green("pushed"),
                report.key,
                report.commands,
                report.encrypted_bytes
            );
            println!(
                "{} the passphrase never leaves this machine; snapshots are encrypted locally.",
                app.style.dim("note:")
            );
            Ok(())
        }
        SyncCommand::Pull(args) => {
            let options = sync_options(app, &args)?;
            let report = vaulta_sync::pull(app.vaulta.store(), &options)?;
            if app.json {
                return app.print_json(&report);
            }
            if report.devices.is_empty() {
                println!("No other devices found in {}.", args.dir);
                return Ok(());
            }
            println!(
                "{} snapshot(s) from {}",
                report.devices.len(),
                report.devices.join(", ")
            );
            print_import_report(app, &report.import, false);
            Ok(())
        }
        SyncCommand::Status(args) => {
            let options = sync_options(app, &args)?;
            let status = vaulta_sync::status(app.vaulta.store(), &options)?;
            if app.json {
                return app.print_json(&status);
            }
            println!("{}", app.style.bold("Vaulta sync"));
            println!("  device   {}", status.device_id);
            println!("  provider {} ({})", status.provider, status.directory);
            println!(
                "  remotes  {}",
                if status.remote_devices.is_empty() {
                    "none yet".to_string()
                } else {
                    status.remote_devices.join(", ")
                }
            );
            println!(
                "  last push {}",
                status.last_push.unwrap_or_else(|| "never".into())
            );
            println!(
                "  last pull {}",
                status.last_pull.unwrap_or_else(|| "never".into())
            );
            Ok(())
        }
        SyncCommand::Sync(args) => {
            let options = sync_options(app, &args)?;
            let (pushed, pulled) = vaulta_sync::sync(app.vaulta.store(), &options)?;
            if app.json {
                return app.print_json(&json!({"push": pushed, "pull": pulled}));
            }
            println!(
                "{} {} ({} commands)",
                app.style.green("pushed"),
                pushed.key,
                pushed.commands
            );
            if pulled.devices.is_empty() {
                println!("No other devices to pull from.");
            } else {
                print_import_report(app, &pulled.import, false);
            }
            Ok(())
        }
    }
}

pub fn backup(app: &App, args: BackupArgs) -> CliResult<()> {
    let path = match args.output {
        Some(path) => PathBuf::from(path),
        None => app.vaulta.paths().backup_path("manual"),
    };
    app.vaulta.store().backup_to(&path)?;
    if app.json {
        return app.print_json(&json!({"backup": path}));
    }
    println!("{} {}", app.style.green("backed up"), path.display());
    Ok(())
}
