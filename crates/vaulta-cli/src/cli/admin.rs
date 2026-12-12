//! Shell integration install, configuration editing and diagnostics.

use std::path::Path;

use serde_json::json;
use vaulta_core::config::Config;
use vaulta_core::models::Shell;
use vaulta_core::paths::Paths;

use crate::args::{Command, ConfigCommand, DoctorArgs, InitArgs};
use crate::cli::render;
use crate::cli::{parse_shell, App, CliError, CliResult};

pub fn print_config_path() -> CliResult<()> {
    let paths = Paths::resolve()?;
    println!("{}", paths.config_path.display());
    Ok(())
}

pub fn config_init(force: bool) -> CliResult<()> {
    let paths = Paths::resolve()?;
    paths.ensure()?;
    if paths.config_path.exists() && !force {
        return Err(CliError::Usage(format!(
            "{} already exists; pass --force to rewrite it with defaults",
            paths.config_path.display()
        )));
    }
    let text = Config::default()
        .to_documented_toml()
        .map_err(CliError::Vaulta)?;
    write_atomic(&paths.config_path, &text)?;
    println!("wrote {}", paths.config_path.display());
    Ok(())
}

pub fn init_print(command: &Command) -> CliResult<()> {
    let args = match command {
        Command::Init(args) => args,
        _ => return Err(CliError::Usage("internal: expected init".into())),
    };
    let paths = Paths::resolve()?;
    let requested = args.shell.as_deref().map(parse_shell).transpose()?;
    let shells: Vec<Shell> = match requested {
        Some(shell) => vec![shell],
        None => Shell::ALL.to_vec(),
    };
    for (index, shell) in shells.iter().enumerate() {
        if index > 0 {
            println!();
        }
        println!(
            "# ---- {} ({}) ----",
            shell.display_name(),
            vaulta_shell::profile_path(*shell).display()
        );
        print!("{}", vaulta_shell::marked_block(*shell, &paths));
    }
    Ok(())
}

pub fn init(app: &App, args: InitArgs) -> CliResult<()> {
    let paths = app.vaulta.paths();
    paths.ensure()?;
    let requested = args.shell.as_deref().map(parse_shell).transpose()?;
    if args.profile.is_some() && requested.is_none() {
        return Err(CliError::Usage(
            "--profile needs a shell argument, for example `vaulta init powershell --profile <path>`"
                .into(),
        ));
    }
    if args.print {
        return init_print(&Command::Init(args));
    }

    let detected = vaulta_shell::detected_shells();
    let targets: Vec<Shell> = if let Some(shell) = requested {
        vec![shell]
    } else if args.all || !app.interactive() {
        let available: Vec<Shell> = detected
            .iter()
            .filter(|entry| entry.executable.is_some())
            .map(|entry| entry.shell)
            .collect();
        if available.is_empty() {
            vec![Shell::default_for_platform()]
        } else {
            available
        }
    } else {
        let available: Vec<&vaulta_shell::DetectedShell> = detected
            .iter()
            .filter(|entry| entry.executable.is_some())
            .collect();
        if available.is_empty() {
            vec![Shell::default_for_platform()]
        } else {
            let labels: Vec<String> = available
                .iter()
                .map(|entry| {
                    format!(
                        "{} ({}){}",
                        entry.shell.display_name(),
                        entry.profile.display(),
                        if entry.profile_exists {
                            ""
                        } else {
                            " [new file]"
                        }
                    )
                })
                .collect();
            let defaults: Vec<bool> = available.iter().map(|_entry| true).collect();
            let picked = render::ask_multi("Install Vaulta integration for", &labels, &defaults)?;
            picked
                .into_iter()
                .filter_map(|index| available.get(index).map(|entry| entry.shell))
                .collect()
        }
    };

    let mut reports = Vec::new();
    for shell in targets {
        if args.uninstall {
            let report = vaulta_shell::uninstall(shell, args.profile.as_deref().map(Path::new))?;
            if !app.json {
                println!(
                    "{} {} ({})",
                    app.style.dim("removed"),
                    shell.display_name(),
                    report.profile.display()
                );
            }
            reports.push(json!({
                "shell": shell.as_str(),
                "profile": report.profile,
                "status": report.status,
                "backup": report.backup,
                "uninstalled": true,
            }));
        } else {
            let report =
                vaulta_shell::install(shell, paths, args.profile.as_deref().map(Path::new))?;
            if !app.json {
                println!(
                    "{} {} → {} ({})",
                    app.style.green("installed"),
                    shell.display_name(),
                    report.profile.display(),
                    status_label(report.status)
                );
                if let Some(backup) = &report.backup {
                    println!("  {} {}", app.style.dim("backup"), backup.display());
                }
            }
            reports.push(json!({
                "shell": shell.as_str(),
                "profile": report.profile,
                "status": report.status,
                "backup": report.backup,
                "uninstalled": false,
            }));
        }
    }

    if app.json {
        return app.print_json(&json!({"integrations": reports}));
    }

    if args.uninstall {
        println!(
            "\n{} profiles are otherwise untouched; backups remain next to them.",
            app.style.dim("note:")
        );
        return Ok(());
    }
    println!(
        "\n{} capture is still off by default. Enable it explicitly with `vaulta capture enable`.",
        app.style.dim("next:")
    );
    println!(
        "{} restart your shell (or open a new terminal) to load the integration.",
        app.style.dim("next:")
    );
    if vaulta_shell::find_on_path("vaulta").is_none() {
        println!(
            "{} `vaulta` is not on PATH. Add the directory containing the binary, then reopen the terminal.",
            app.style.yellow("warning:")
        );
    }
    println!(
        "{} uninstall with `vaulta init <shell> --uninstall`.",
        app.style.dim("info:")
    );
    Ok(())
}

fn status_label(status: vaulta_shell::InstallStatus) -> &'static str {
    match status {
        vaulta_shell::InstallStatus::Created => "created",
        vaulta_shell::InstallStatus::Updated => "updated",
        vaulta_shell::InstallStatus::Unchanged => "unchanged",
    }
}

pub fn config(app: &App, command: ConfigCommand) -> CliResult<()> {
    match command {
        ConfigCommand::Init(args) => {
            let paths = app.vaulta.paths();
            if paths.config_path.exists() && !args.force {
                return Err(CliError::Usage(format!(
                    "{} already exists; pass --force to rewrite it with defaults",
                    paths.config_path.display()
                )));
            }
            let text = Config::default()
                .to_documented_toml()
                .map_err(CliError::Vaulta)?;
            write_atomic(&paths.config_path, &text)?;
            if app.json {
                return app.print_json(&json!({"written": paths.config_path}));
            }
            println!("wrote {}", paths.config_path.display());
            Ok(())
        }
        ConfigCommand::Path => print_config_path(),
        ConfigCommand::Show => {
            let config = Config::load(&app.vaulta.paths().config_path)?;
            if app.json {
                return app.print_json(&config);
            }
            print!("{}", config.to_documented_toml().map_err(CliError::Vaulta)?);
            Ok(())
        }
        ConfigCommand::Get { key } => {
            let config = Config::load(&app.vaulta.paths().config_path)?;
            let value = config_value(&config, &key)?;
            if app.json {
                return app.print_json(&json!({"key": key, "value": value}));
            }
            match value {
                toml::Value::String(text) => println!("{text}"),
                other => println!("{other}"),
            }
            Ok(())
        }
        ConfigCommand::Set { key, value } => {
            set_config_value(app, &key, &value)?;
            if app.json {
                return app.print_json(&json!({"key": key, "value": value}));
            }
            println!("{} {} = {}", app.style.green("updated"), key, value);
            println!(
                "{} running terminals pick up capture changes immediately; the TUI reads settings at startup.",
                app.style.dim("note:")
            );
            Ok(())
        }
    }
}

fn config_value(config: &Config, key: &str) -> CliResult<toml::Value> {
    let value = toml::Value::try_from(config)
        .map_err(|error| CliError::Message(format!("cannot serialize configuration: {error}")))?;
    let mut current = &value;
    for part in key.split('.') {
        current = current
            .get(part)
            .ok_or_else(|| CliError::Usage(format!("unknown configuration key `{key}`")))?;
    }
    Ok(current.clone())
}

/// Update a scalar key in the TOML file while preserving comments and order.
pub(crate) fn set_config_value(app: &App, key: &str, value: &str) -> CliResult<()> {
    let paths = app.vaulta.paths();
    let existing = if paths.config_path.exists() {
        std::fs::read_to_string(&paths.config_path)?
    } else {
        Config::default()
            .to_documented_toml()
            .map_err(CliError::Vaulta)?
    };
    let literal = literal_for(key, value)?;
    let updated = update_toml_key(&existing, key, &literal)?;
    let parsed: Config = toml::from_str(&updated)
        .map_err(|error| CliError::Usage(format!("`{key} = {value}` is invalid: {error}")))?;
    parsed.validate().map_err(CliError::Vaulta)?;
    write_atomic(&paths.config_path, &updated)?;
    // The shell hooks read marker files, not the TOML. Keep them in sync when
    // the preference is changed through `config set`.
    if key == "capture.enabled" {
        paths.ensure()?;
        if parsed.capture.enabled {
            std::fs::write(&paths.capture_enabled_marker, b"enabled\n")?;
        } else {
            let _ = std::fs::remove_file(&paths.capture_enabled_marker);
            let _ = std::fs::remove_file(&paths.capture_paused_marker);
        }
    }
    Ok(())
}

fn literal_for(key: &str, value: &str) -> CliResult<String> {
    let boolean = |value: &str| -> CliResult<String> {
        match value.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok("true".into()),
            "false" | "0" | "no" | "off" => Ok("false".into()),
            _ => Err(CliError::Usage(format!("{key} expects true or false"))),
        }
    };
    let number = |value: &str| -> CliResult<String> {
        value
            .parse::<u64>()
            .map(|number| number.to_string())
            .map_err(|_| CliError::Usage(format!("{key} expects a positive integer")))
    };
    match key {
        "general.default_shell" => {
            let shell = parse_shell(value)?;
            Ok(toml::Value::String(shell.as_str().to_string()).to_string())
        }
        "general.default_view" => {
            if !matches!(value, "dashboard" | "commands" | "search") {
                return Err(CliError::Usage(
                    "general.default_view must be dashboard, commands or search".into(),
                ));
            }
            Ok(toml::Value::String(value.to_string()).to_string())
        }
        "general.confirm_execution"
        | "general.show_suggestions"
        | "database.backup_on_upgrade"
        | "search.fuzzy_enabled"
        | "search.intent_enabled"
        | "search.semantic_enabled"
        | "capture.enabled"
        | "capture.redact_secrets"
        | "security.require_confirmation_for_elevated"
        | "security.require_confirmation_for_destructive"
        | "security.allow_shell_execution"
        | "ui.show_usage_statistics" => boolean(value),
        "search.max_results" | "ui.page_size" | "capture.min_length" => number(value),
        "ui.theme" => {
            if !matches!(value, "auto" | "dark" | "light") {
                return Err(CliError::Usage("ui.theme must be auto, dark or light".into()));
            }
            Ok(toml::Value::String(value.to_string()).to_string())
        }
        other => Err(CliError::Usage(format!(
            "unknown configuration key `{other}`; examples: general.default_shell, search.max_results, ui.theme. Edit the TOML file directly for lists."
        ))),
    }
}

/// Insert or replace a scalar in a `[section]` table while preserving the rest of
/// the file, including comments.
fn update_toml_key(text: &str, dotted: &str, literal: &str) -> CliResult<String> {
    let parts: Vec<&str> = dotted.split('.').collect();
    if parts.len() != 2 {
        return Err(CliError::Usage(format!("`{dotted}` must be section.key")));
    }
    let (section, key) = (parts[0], parts[1]);
    let mut lines: Vec<String> = text.lines().map(ToString::to_string).collect();
    let header = format!("[{section}]");
    let mut section_index = None;
    for (index, line) in lines.iter().enumerate() {
        if line.trim() == header {
            section_index = Some(index);
            break;
        }
    }
    match section_index {
        Some(start) => {
            let mut end = lines.len();
            for (index, line) in lines.iter().enumerate().skip(start + 1) {
                let trimmed = line.trim();
                if trimmed.starts_with('[') && trimmed.ends_with(']') {
                    end = index;
                    break;
                }
            }
            let mut key_line = None;
            for (index, line) in lines.iter().enumerate().take(end).skip(start + 1) {
                let trimmed = line.trim_start();
                if let Some(rest) = trimmed.strip_prefix(key) {
                    if rest.trim_start().starts_with('=') {
                        key_line = Some(index);
                        break;
                    }
                }
            }
            match key_line {
                Some(index) => lines[index] = format!("{key} = {literal}"),
                None => {
                    // Insert before trailing blank lines of the section.
                    let mut insert_at = end;
                    while insert_at > start + 1 && lines[insert_at - 1].trim().is_empty() {
                        insert_at -= 1;
                    }
                    lines.insert(insert_at, format!("{key} = {literal}"));
                }
            }
        }
        None => {
            if !lines.last().is_some_and(|line| line.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(header);
            lines.push(format!("{key} = {literal}"));
        }
    }
    let mut output = lines.join("\n");
    if !output.ends_with('\n') {
        output.push('\n');
    }
    Ok(output)
}

fn write_atomic(path: &Path, content: &str) -> CliResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("toml.tmp");
    std::fs::write(&temporary, content)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

pub fn doctor(app: &App, args: DoctorArgs) -> CliResult<()> {
    let mut repair_note = None;
    if args.repair {
        app.vaulta.store().optimize()?;
        repair_note = Some("rebuilt the full-text index and ran ANALYZE".to_string());
    }
    let mut checks = app.vaulta.doctor()?;

    let hooks: Vec<String> = vaulta_shell::detected_shells()
        .into_iter()
        .filter(|detected| vaulta_shell::is_installed(&detected.profile))
        .map(|detected| detected.shell.as_str().to_string())
        .collect();
    checks.push(vaulta_core::DoctorCheck {
        name: "shell integration".into(),
        ok: !hooks.is_empty(),
        detail: if hooks.is_empty() {
            "no hooks installed; run `vaulta init` (capture stays opt-in)".into()
        } else {
            format!("installed for {}", hooks.join(", "))
        },
    });
    let clipboard = arboard::Clipboard::new()
        .map(|_| ())
        .map_err(|error| error.to_string());
    checks.push(vaulta_core::DoctorCheck {
        name: "clipboard".into(),
        ok: clipboard.is_ok(),
        detail: clipboard.err().unwrap_or_else(|| "available".to_string()),
    });
    checks.push(vaulta_core::DoctorCheck {
        name: "device id".into(),
        ok: true,
        detail: app
            .vaulta
            .device_id()
            .unwrap_or_else(|_| "unavailable".into()),
    });

    let healthy = checks.iter().all(|check| check.ok);
    if app.json {
        app.print_json(&json!({
            "ok": healthy,
            "checks": &checks,
            "repair": repair_note,
        }))?;
    } else {
        println!("{}", app.style.bold("vaulta doctor"));
        for check in &checks {
            println!(
                "  {} {:<24} {}",
                if check.ok {
                    app.style.green("ok")
                } else {
                    app.style.red("!!")
                },
                check.name,
                app.style.dim(&check.detail)
            );
        }
        if let Some(note) = &repair_note {
            println!("\n{} {}", app.style.green("repair:"), note);
        }
        println!(
            "\n{}",
            app.style
                .dim(&format!("database {}", app.vaulta.store().path()))
        );
    }
    if !healthy {
        return Err(CliError::CommandFailed {
            code: 1,
            message: "doctor found problems (see checks above)".into(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_update_preserves_comments_and_other_keys() {
        let text = "# top\n[general]\n# shell\ndefault_shell = \"bash\"\nshow_suggestions = true\n\n[search]\nmax_results = 20\n";
        let updated = update_toml_key(text, "search.max_results", "50").unwrap();
        assert!(updated.contains("# top"));
        assert!(updated.contains("max_results = 50"));
        assert!(updated.contains("default_shell = \"bash\""));
        assert!(updated.contains("# shell"));
    }

    #[test]
    fn missing_key_is_inserted_in_its_section() {
        let text = "[capture]\nmin_length = 3\n\n[ui]\ntheme = \"auto\"\n";
        let updated = update_toml_key(text, "capture.enabled", "true").unwrap();
        assert!(updated.contains("enabled = true"));
        assert!(updated.contains("[ui]"));
        let parsed: Config = toml::from_str(&updated).unwrap();
        assert!(parsed.capture.enabled);
    }

    #[test]
    fn missing_section_is_appended() {
        let text = "[general]\ndefault_shell = \"bash\"\n";
        let updated = update_toml_key(text, "ui.theme", "\"dark\"").unwrap();
        let parsed: Config = toml::from_str(&updated).unwrap();
        assert_eq!(parsed.ui.theme, "dark");
        assert_eq!(parsed.general.default_shell, "bash");
    }

    #[test]
    fn typed_literals_are_validated() {
        assert!(literal_for("search.max_results", "50").is_ok());
        assert!(literal_for("search.max_results", "lots").is_err());
        assert!(literal_for("general.default_shell", "nonsense").is_err());
        assert_eq!(
            literal_for("general.default_shell", "pwsh").unwrap(),
            "\"powershell\""
        );
    }
}
