//! Read-only bootstrap import from existing shell history files.
//!
//! Never modifies history files, never executes anything, and filters trivial
//! navigation noise before Vaulta's exclusion rules and secret redactor run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use vaulta_core::models::{now, Shell};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub command: String,
    pub shell: Shell,
    pub count: usize,
    pub executed_at: Option<DateTime<Utc>>,
}

/// Default history file paths for a shell on the current machine.
pub fn history_paths(shell: Shell) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);

    match shell {
        Shell::Powershell => {
            if let Some(appdata) = std::env::var_os("APPDATA") {
                paths.push(
                    PathBuf::from(appdata)
                        .join("Microsoft")
                        .join("Windows")
                        .join("PowerShell")
                        .join("PSReadLine")
                        .join("ConsoleHost_history.txt"),
                );
            }
            if let Some(home) = &home {
                paths.push(
                    home.join(".local")
                        .join("share")
                        .join("powershell")
                        .join("PSReadLine")
                        .join("ConsoleHost_history.txt"),
                );
            }
        }
        Shell::Bash => {
            if let Some(home) = &home {
                paths.push(home.join(".bash_history"));
            }
        }
        Shell::Zsh => {
            if let Some(home) = &home {
                paths.push(home.join(".zsh_history"));
            }
        }
        Shell::Fish => {
            if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
                paths.push(PathBuf::from(data_home).join("fish").join("fish_history"));
            } else if let Some(home) = &home {
                paths.push(
                    home.join(".local")
                        .join("share")
                        .join("fish")
                        .join("fish_history"),
                );
            }
        }
        Shell::Sh => {}
    }
    paths
}

/// Read, filter and deduplicate existing shell history (read-only).
/// Sorted by frequency descending, then recency descending.
pub fn read_history(shell: Option<Shell>, limit: usize) -> Vec<HistoryEntry> {
    let shells: Vec<Shell> = match shell {
        Some(shell) => vec![shell],
        None => vec![Shell::Powershell, Shell::Bash, Shell::Zsh, Shell::Fish],
    };
    let mut aggregated: BTreeMap<(&'static str, String), HistoryEntry> = BTreeMap::new();
    for target in shells {
        for path in history_paths(target) {
            if !path.is_file() {
                continue;
            }
            for (command, executed_at) in read_history_file(&path, target) {
                if is_noise(&command) {
                    continue;
                }
                let slot = aggregated
                    .entry((target.as_str(), command.clone()))
                    .or_insert_with(|| HistoryEntry {
                        command,
                        shell: target,
                        count: 0,
                        executed_at: None,
                    });
                slot.count += 1;
                if executed_at > slot.executed_at {
                    slot.executed_at = executed_at;
                }
            }
        }
    }
    let mut entries: Vec<HistoryEntry> = aggregated.into_values().collect();
    entries.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| b.executed_at.cmp(&a.executed_at))
            .then_with(|| a.command.cmp(&b.command))
    });
    if limit > 0 {
        entries.truncate(limit);
    }
    entries
}

/// Parse one history file into `(command, optional_timestamp)` tuples.
pub fn read_history_file(path: &Path, shell: Shell) -> Vec<(String, Option<DateTime<Utc>>)> {
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    parse_history(&text, shell)
}

pub fn parse_history(text: &str, shell: Shell) -> Vec<(String, Option<DateTime<Utc>>)> {
    match shell {
        Shell::Fish => parse_fish_history(text),
        Shell::Zsh => parse_zsh_history(text),
        Shell::Powershell | Shell::Bash | Shell::Sh => parse_plain_history(text),
    }
}

fn parse_plain_history(text: &str) -> Vec<(String, Option<DateTime<Utc>>)> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let cmd = raw.trim();
        if cmd.is_empty() || cmd.starts_with('#') {
            continue;
        }
        // Skip incomplete line continuations.
        if cmd.ends_with('`') || cmd.ends_with('\\') {
            continue;
        }
        out.push((cmd.to_string(), None));
    }
    out
}

fn parse_zsh_history(text: &str) -> Vec<(String, Option<DateTime<Utc>>)> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        // Extended zsh history format: `: 1700000000:0;git status`
        if let Some(rest) = line.strip_prefix(": ") {
            if let Some((meta, cmd)) = rest.split_once(';') {
                let ts = meta
                    .split(':')
                    .next()
                    .and_then(|s| s.trim().parse::<i64>().ok())
                    .and_then(|secs| DateTime::from_timestamp(secs, 0));
                let cmd = cmd.trim();
                if !cmd.is_empty() && !cmd.ends_with('\\') {
                    out.push((cmd.to_string(), ts));
                }
                continue;
            }
        }
        if !line.ends_with('\\') {
            out.push((line.to_string(), None));
        }
    }
    out
}

fn parse_fish_history(text: &str) -> Vec<(String, Option<DateTime<Utc>>)> {
    let mut out = Vec::new();
    let mut pending_cmd: Option<String> = None;
    let mut pending_ts: Option<DateTime<Utc>> = None;
    for raw in text.lines() {
        let trimmed = raw.trim();
        if let Some(cmd) = trimmed.strip_prefix("- cmd: ") {
            if let Some(prev) = pending_cmd.take() {
                out.push((prev, pending_ts.take()));
            }
            let cleaned = cmd.trim().replace("\\n", "\n");
            if !cleaned.is_empty() && !cleaned.contains('\n') {
                pending_cmd = Some(cleaned);
            }
        } else if let Some(when) = trimmed.strip_prefix("when: ") {
            pending_ts = when
                .trim()
                .parse::<i64>()
                .ok()
                .and_then(|secs| DateTime::from_timestamp(secs, 0));
        }
    }
    if let Some(prev) = pending_cmd {
        out.push((prev, pending_ts));
    }
    out
}

/// Filter trivial navigation/built-in commands so imported history is high signal.
pub fn is_noise(command: &str) -> bool {
    let trimmed = command.trim();
    if trimmed.len() < 4 || trimmed.len() > 500 {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let first = lower.split_whitespace().next().unwrap_or("");
    if first == "vaulta" || first == "vaulta.exe" {
        return true;
    }
    matches!(
        first,
        "cd" | "pwd"
            | "ls"
            | "ll"
            | "la"
            | "dir"
            | "cls"
            | "clear"
            | "exit"
            | "quit"
            | "history"
            | "echo"
            | "true"
            | "false"
            | "pushd"
            | "popd"
    )
}

/// Timestamp fallback when a history format does not record time.
pub fn effective_timestamp(entry: &HistoryEntry) -> DateTime<Utc> {
    entry.executed_at.unwrap_or_else(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_zsh_extended_and_plain_lines() {
        let input = ": 1700000000:0;docker compose up -d\ngit status\n";
        let entries = parse_history(input, Shell::Zsh);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "docker compose up -d");
        assert!(entries[0].1.is_some());
        assert_eq!(entries[1].0, "git status");
        assert!(entries[1].1.is_none());
    }

    #[test]
    fn parses_fish_history_entries() {
        let input =
            "- cmd: cargo test --workspace\n  when: 1700000000\n- cmd: cd ..\n  when: 1700000001\n";
        let entries = parse_history(input, Shell::Fish);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "cargo test --workspace");
        assert!(entries[0].1.is_some());
    }

    #[test]
    fn filters_trivial_noise_and_vaulta_self_commands() {
        assert!(is_noise("ls"));
        assert!(is_noise("cd src"));
        assert!(is_noise("cls"));
        assert!(is_noise("vaulta suggest"));
        assert!(!is_noise("docker compose up -d"));
        assert!(!is_noise("cargo test --workspace"));
    }

    #[test]
    fn plain_history_skips_comments_and_continuations() {
        let input = "# comment\ncargo build --release\nfoo `\n\ngit diff\n";
        let entries = parse_history(input, Shell::Powershell);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].0, "cargo build --release");
        assert_eq!(entries[1].0, "git diff");
    }
}
