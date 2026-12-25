//! Shell integration: generated hooks, idempotent installation into profiles,
//! and a spool format both shells and Vaulta agree on.
//!
//! The hooks never call the `vaulta` binary on the prompt path. They append one
//! base64 line per captured command to a per-shell spool file, which Vaulta
//! ingests (`vaulta capture review`) and then deletes. That keeps the prompt fast
//! and avoids quoting bugs in four different languages.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

pub use vaulta_core::models::Shell;

pub mod history;
pub use history::{history_paths, read_history, read_history_file, HistoryEntry};

use vaulta_core::models::now;
use vaulta_core::paths::Paths;

pub const MARKER_START: &str = "# >>> vaulta integration >>>";
pub const MARKER_END: &str = "# <<< vaulta integration <<<";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedShell {
    pub shell: Shell,
    pub executable: Option<PathBuf>,
    pub profile: PathBuf,
    pub profile_exists: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstallStatus {
    Created,
    Updated,
    Unchanged,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstallReport {
    pub shell: Shell,
    pub profile: PathBuf,
    pub backup: Option<PathBuf>,
    pub status: InstallStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpoolRecord {
    pub command: String,
    pub shell: Shell,
    pub cwd: Option<String>,
    pub executed_at: DateTime<Utc>,
    pub exit_code: Option<i32>,
}

/// Find an executable on PATH without spawning a shell.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT;.PS1".to_string())
            .split(';')
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty())
            .collect()
    } else {
        vec![String::new()]
    };
    for directory in std::env::split_paths(&path) {
        let direct = directory.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if cfg!(windows) {
            for extension in &extensions {
                let candidate = directory.join(format!("{name}{extension}"));
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }
    None
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

pub fn profile_path(shell: Shell) -> PathBuf {
    let home = home_dir().unwrap_or_else(|| PathBuf::from("."));
    match shell {
        Shell::Powershell => {
            if cfg!(windows) {
                let documents = home.join("Documents");
                let preferred = documents.join("PowerShell");
                let legacy = documents.join("WindowsPowerShell");
                if preferred.is_dir() || !legacy.is_dir() {
                    preferred.join("Microsoft.PowerShell_profile.ps1")
                } else {
                    legacy.join("Microsoft.PowerShell_profile.ps1")
                }
            } else {
                std::env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| home.join(".config"))
                    .join("powershell")
                    .join("profile.ps1")
            }
        }
        Shell::Bash => home.join(".bashrc"),
        Shell::Zsh => home.join(".zshrc"),
        Shell::Fish => std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| home.join(".config"))
            .join("fish")
            .join("config.fish"),
        Shell::Sh => home.join(".profile"),
    }
}

/// Detect every supported shell with an installed executable.
pub fn detected_shells() -> Vec<DetectedShell> {
    let mut result = Vec::new();
    for shell in Shell::ALL {
        let executable = match shell {
            Shell::Powershell => find_on_path("pwsh").or_else(|| find_on_path("powershell")),
            Shell::Bash => find_on_path("bash"),
            Shell::Zsh => find_on_path("zsh"),
            Shell::Fish => find_on_path("fish"),
            Shell::Sh => find_on_path("sh"),
        };
        let profile = profile_path(shell);
        result.push(DetectedShell {
            shell,
            executable,
            profile_exists: profile.is_file(),
            profile,
        });
    }
    result
}

/// Generated integration script (without markers).
pub fn integration_script(shell: Shell, paths: &Paths) -> String {
    let base = paths.base.display().to_string();
    match shell {
        Shell::Powershell => powershell_script(&base),
        Shell::Bash | Shell::Sh => posix_script(&base, "bash"),
        Shell::Zsh => posix_script(&base, "zsh"),
        Shell::Fish => fish_script(&base),
    }
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn sh_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn powershell_script(base: &str) -> String {
    format!(
        r#"# Vaulta shell integration (PowerShell). Generated by `vaulta init`.
# Capture is opt-in: `vaulta capture enable`. Uninstall: `vaulta init powershell --uninstall`.
$global:VaultaHome = {home}
$global:VaultaSpool = Join-Path $global:VaultaHome 'spool'
$global:VaultaCaptureFlag = Join-Path $global:VaultaHome 'capture.enabled'
$global:VaultaPauseFlag = Join-Path $global:VaultaHome 'capture.paused'

if (-not (Test-Path Variable:\VaultaOriginalPrompt)) {{
    $global:VaultaOriginalPrompt = $function:prompt
}}
if (-not (Test-Path Variable:\VaultaLastCaptured)) {{ $global:VaultaLastCaptured = '' }}

function global:__vaulta_capture {{
    try {{
        if (-not (Test-Path -LiteralPath $global:VaultaCaptureFlag)) {{ return }}
        if (Test-Path -LiteralPath $global:VaultaPauseFlag) {{ return }}
        $entry = Get-History -Count 1 -ErrorAction SilentlyContinue
        if (-not $entry) {{ return }}
        $cmd = $entry.CommandLine
        if ([string]::IsNullOrWhiteSpace($cmd)) {{ return }}
        if ($cmd -match '^\s*vaulta(\s|$)') {{ return }}
        if ($cmd -eq $global:VaultaLastCaptured) {{ return }}
        $global:VaultaLastCaptured = $cmd
        $exit = 0
        if ($null -ne $global:LASTEXITCODE) {{ $exit = $global:LASTEXITCODE }}
        $cwd = (Get-Location).ProviderPath
        $cmdB64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($cmd))
        $cwdB64 = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes($cwd))
        $timestamp = [DateTime]::UtcNow.ToString('o')
        if (-not (Test-Path -LiteralPath $global:VaultaSpool)) {{
            New-Item -ItemType Directory -Force -Path $global:VaultaSpool | Out-Null
        }}
        Add-Content -LiteralPath (Join-Path $global:VaultaSpool 'powershell.spool') `
            -Value "$timestamp|powershell|$exit|$cwdB64|$cmdB64" -Encoding UTF8 -ErrorAction SilentlyContinue
    }} catch {{ }}
}}

function global:prompt {{
    __vaulta_capture
    if ($null -ne $global:VaultaOriginalPrompt) {{
        & $global:VaultaOriginalPrompt
    }} else {{
        "PS $($executionContext.SessionState.Path.CurrentLocation)$('>' * ($nestedPromptLevel + 1)) "
    }}
}}
"#,
        home = ps_quote(base)
    )
}

fn posix_script(base: &str, flavor: &str) -> String {
    // `fc -ln -1` is available in Bash and Zsh and never includes history
    // numbers or timestamps, unlike `history 1`.
    let history_line = "local line; line=$(fc -ln -1 2>/dev/null)";
    let strip_number = r##"line="${line#"${line%%[![:space:]]*}"}""##;

    let template = r#"# Vaulta shell integration (__FLAVOR__). Generated by `vaulta init`.
# Capture is opt-in: `vaulta capture enable`. Uninstall: `vaulta init __FLAVOR__ --uninstall`.
VAULTA_HOME=__HOME__
export VAULTA_HOME
__vaulta_b64() {
    printf '%s' "$1" | base64 | tr -d '\n'
}
__vaulta_capture() {
    local exit_code=$?
    [ -f "$VAULTA_HOME/capture.enabled" ] || return 0
    [ -f "$VAULTA_HOME/capture.paused" ] && return 0
    __HISTORY__
    [ -n "$line" ] || return 0
    __STRIP__
    case "$line" in vaulta|vaulta\ *|__vaulta_capture*) return 0;; esac
    [ "$line" = "${VAULTA_LAST_CAPTURED:-}" ] && return 0
    export VAULTA_LAST_CAPTURED="$line"
    local cwd="$PWD"
    local cmd_b64 cwd_b64 stamp
    cmd_b64=$(__vaulta_b64 "$line")
    cwd_b64=$(__vaulta_b64 "$cwd")
    stamp=$(date -u +%Y-%m-%dT%H:%M:%S.000Z)
    mkdir -p "$VAULTA_HOME/spool" 2>/dev/null
    printf '%s|__FLAVOR__|%s|%s|%s\n' "$stamp" "$exit_code" "$cwd_b64" "$cmd_b64" \
        >> "$VAULTA_HOME/spool/__FLAVOR__.spool" 2>/dev/null
    return 0
}
"#;
    template
        .replace("__FLAVOR__", flavor)
        .replace("__HOME__", &sh_quote(base))
        .replace("__HISTORY__", history_line)
        .replace("__STRIP__", strip_number)
}

fn fish_script(base: &str) -> String {
    format!(
        r#"# Vaulta shell integration (fish). Generated by `vaulta init`.
# Capture is opt-in: `vaulta capture enable`. Uninstall: `vaulta init fish --uninstall`.
set -gx VAULTA_HOME {home}

function __vaulta_b64
    printf '%s' $argv[1] | base64 | string replace -a '\n' ''
end

function __vaulta_capture --on-event fish_postexec
    set -l exit_code $status
    test -f "$VAULTA_HOME/capture.enabled"; or return
    test -f "$VAULTA_HOME/capture.paused"; and return
    set -l line $argv[1]
    string match -qr '^\s*vaulta(\s|$)' -- $line; and return
    if set -q VAULTA_LAST_CAPTURED; and test "$line" = "$VAULTA_LAST_CAPTURED"
        return
    end
    set -gx VAULTA_LAST_CAPTURED $line
    mkdir -p "$VAULTA_HOME/spool" 2>/dev/null
    set -l stamp (date -u +%Y-%m-%dT%H:%M:%S.000Z)
    set -l cmd_b64 (__vaulta_b64 $line)
    set -l cwd_b64 (__vaulta_b64 $PWD)
    printf '%s|fish|%s|%s|%s\n' $stamp $exit_code $cwd_b64 $cmd_b64 >> "$VAULTA_HOME/spool/fish.spool"
end
"#,
        home = sh_quote(base)
    )
}

/// Wrap the script in idempotent markers.
pub fn marked_block(shell: Shell, paths: &Paths) -> String {
    format!(
        "{MARKER_START}\n{}# installed by `vaulta init` on {}\n{MARKER_END}\n",
        integration_script(shell, paths),
        now().format("%Y-%m-%d")
    )
}

/// Install (or refresh) the integration block in a shell profile.
///
/// A backup is written before any change. Only the marked block is ever
/// touched; the rest of the user's profile is preserved byte-for-byte.
pub fn install(
    shell: Shell,
    paths: &Paths,
    profile: Option<&Path>,
) -> vaulta_core::Result<InstallReport> {
    let profile = profile
        .map(Path::to_path_buf)
        .unwrap_or_else(|| profile_path(shell));
    let block = marked_block(shell, paths);
    let existing = std::fs::read_to_string(&profile).unwrap_or_default();
    let status = if existing.contains(MARKER_START) && existing.contains(MARKER_END) {
        let updated = replace_block(&existing, &block);
        if updated == existing {
            InstallStatus::Unchanged
        } else {
            write_with_backup(&profile, &updated)?;
            InstallStatus::Updated
        }
    } else if existing.trim().is_empty() {
        std::fs::create_dir_all(profile.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(&profile, &block)?;
        InstallStatus::Created
    } else {
        let mut updated = existing.clone();
        if !updated.ends_with('\n') {
            updated.push('\n');
        }
        updated.push('\n');
        updated.push_str(&block);
        write_with_backup(&profile, &updated)?;
        InstallStatus::Updated
    };
    let backup = list_backups(&profile).into_iter().next();
    Ok(InstallReport {
        shell,
        profile,
        backup,
        status,
    })
}

/// Remove the marked block, leaving everything else untouched.
pub fn uninstall(shell: Shell, profile: Option<&Path>) -> vaulta_core::Result<InstallReport> {
    let profile = profile
        .map(Path::to_path_buf)
        .unwrap_or_else(|| profile_path(shell));
    let existing = std::fs::read_to_string(&profile).unwrap_or_default();
    if !existing.contains(MARKER_START) {
        return Ok(InstallReport {
            shell,
            profile,
            backup: None,
            status: InstallStatus::Unchanged,
        });
    }
    let mut updated = String::new();
    let mut inside = false;
    for line in existing.lines() {
        if line.trim() == MARKER_START {
            inside = true;
            continue;
        }
        if inside && line.trim() == MARKER_END {
            inside = false;
            continue;
        }
        if !inside {
            updated.push_str(line);
            updated.push('\n');
        }
    }
    let trimmed = updated.trim_end();
    let updated = if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}\n")
    };
    write_with_backup(&profile, &updated)?;
    let backup = list_backups(&profile).into_iter().next();
    Ok(InstallReport {
        shell,
        profile,
        backup,
        status: InstallStatus::Updated,
    })
}

fn replace_block(existing: &str, block: &str) -> String {
    let start = existing.find(MARKER_START);
    let end = existing.find(MARKER_END);
    match (start, end) {
        (Some(start), Some(end)) if end > start => {
            let end = end + MARKER_END.len();
            let trailing = existing[end..].trim_start_matches('\n');
            let mut updated = String::new();
            updated.push_str(&existing[..start]);
            updated.push_str(block);
            updated.push_str(trailing);
            updated
        }
        _ => existing.to_string(),
    }
}

fn write_with_backup(path: &Path, content: &str) -> vaulta_core::Result<()> {
    if path.exists() {
        let stamp = Utc::now().format("%Y%m%d-%H%M%S");
        let backup = PathBuf::from(format!("{}.vaulta-backup-{stamp}", path.display()));
        std::fs::copy(path, &backup)?;
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Write next to the file, then rename, so a crash cannot truncate a profile.
    let temporary = path.with_extension("vaulta-tmp");
    std::fs::write(&temporary, content)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

pub fn list_backups(profile: &Path) -> Vec<PathBuf> {
    let Some(parent) = profile.parent() else {
        return Vec::new();
    };
    let Some(name) = profile.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    let prefix = format!("{name}.vaulta-backup-");
    let mut backups: Vec<PathBuf> = std::fs::read_dir(parent)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| name.starts_with(&prefix))
                })
                .collect()
        })
        .unwrap_or_default();
    backups.sort();
    backups.reverse();
    backups
}

/// True when the profile currently contains a Vaulta block.
pub fn is_installed(profile: &Path) -> bool {
    std::fs::read_to_string(profile)
        .map(|content| content.contains(MARKER_START))
        .unwrap_or(false)
}

/// Ingest and remove every pending spool file. Renaming before reading avoids
/// losing lines that a shell appends while Vaulta reads.
pub fn drain_spool(spool_dir: &Path) -> vaulta_core::Result<Vec<SpoolRecord>> {
    let mut records = Vec::new();
    let entries = match std::fs::read_dir(spool_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(records),
        Err(error) => return Err(error.into()),
    };
    let mut index = 0u64;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|value| value.to_str()) != Some("spool") {
            continue;
        }
        let processing = path.with_extension(format!("processing-{}-{index}", std::process::id()));
        index += 1;
        if std::fs::rename(&path, &processing).is_err() {
            continue;
        }
        if let Ok(content) = std::fs::read_to_string(&processing) {
            for line in content.lines() {
                if let Some(record) = parse_spool_line(line) {
                    records.push(record);
                }
            }
        }
        let _ = std::fs::remove_file(&processing);
    }
    records.sort_by_key(|record| record.executed_at);
    Ok(records)
}

pub fn parse_spool_line(line: &str) -> Option<SpoolRecord> {
    let mut parts = line.splitn(5, '|');
    let timestamp = parts.next()?;
    let shell = parts.next()?.parse::<Shell>().ok()?;
    let exit = parts.next()?.trim().parse::<i32>().ok();
    let cwd_b64 = parts.next()?;
    let cmd_b64 = parts.next()?;
    let command = decode_base64(cmd_b64)?;
    if command.trim().is_empty() {
        return None;
    }
    let cwd = decode_base64(cwd_b64).filter(|value| !value.trim().is_empty());
    let executed_at = DateTime::parse_from_rfc3339(timestamp)
        .ok()
        .map(|value| value.with_timezone(&Utc))
        .unwrap_or_else(now);
    Some(SpoolRecord {
        command,
        shell,
        cwd,
        executed_at,
        exit_code: exit,
    })
}

fn decode_base64(value: &str) -> Option<String> {
    use base64::Engine;
    let engine = base64::engine::general_purpose::STANDARD;
    let bytes = engine.decode(value.trim()).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Encode a record in the spool format (used by tests and `vaulta capture record`).
pub fn encode_spool_record(record: &SpoolRecord) -> String {
    use base64::Engine;
    let engine = base64::engine::general_purpose::STANDARD;
    let cwd = record.cwd.clone().unwrap_or_default();
    format!(
        "{}|{}|{}|{}|{}",
        record.executed_at.to_rfc3339(),
        record.shell.as_str(),
        record.exit_code.unwrap_or(0),
        engine.encode(cwd.as_bytes()),
        engine.encode(record.command.as_bytes())
    )
}

/// Count pending spool records without consuming them.
pub fn pending_spool_files(spool_dir: &Path) -> usize {
    std::fs::read_dir(spool_dir)
        .map(|entries| {
            entries
                .flatten()
                .filter(|entry| {
                    entry.path().extension().and_then(|value| value.to_str()) == Some("spool")
                })
                .count()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_paths() -> (tempfile::TempDir, Paths) {
        let temp = tempfile::tempdir().unwrap();
        let paths = Paths::for_base(temp.path()).unwrap();
        paths.ensure().unwrap();
        (temp, paths)
    }

    #[test]
    fn installation_is_idempotent_and_preserves_user_config() {
        let (_temp, paths) = temp_paths();
        let home = tempfile::tempdir().unwrap();
        let profile = home.path().join("profile.ps1");
        std::fs::write(&profile, "Set-Alias ll Get-ChildItem\n").unwrap();

        let first = install(Shell::Powershell, &paths, Some(&profile)).unwrap();
        assert_eq!(first.status, InstallStatus::Updated);
        let content = std::fs::read_to_string(&profile).unwrap();
        assert!(content.contains("Set-Alias ll Get-ChildItem"));
        assert!(content.contains(MARKER_START));

        let second = install(Shell::Powershell, &paths, Some(&profile)).unwrap();
        assert_eq!(second.status, InstallStatus::Unchanged);
        assert_eq!(std::fs::read_to_string(&profile).unwrap(), content);
        assert!(content.matches(MARKER_START).count() == 1);
    }

    #[test]
    fn uninstall_removes_only_the_block() {
        let (_temp, paths) = temp_paths();
        let home = tempfile::tempdir().unwrap();
        let profile = home.path().join(".zshrc");
        std::fs::write(&profile, "export EDITOR=vim\n").unwrap();
        install(Shell::Zsh, &paths, Some(&profile)).unwrap();
        let report = uninstall(Shell::Zsh, Some(&profile)).unwrap();
        assert_eq!(report.status, InstallStatus::Updated);
        let content = std::fs::read_to_string(&profile).unwrap();
        assert_eq!(content, "export EDITOR=vim\n");
    }

    #[test]
    fn blocked_install_creates_a_backup() {
        let (_temp, paths) = temp_paths();
        let home = tempfile::tempdir().unwrap();
        let profile = home.path().join(".bashrc");
        std::fs::write(&profile, "alias gs='git status'\n").unwrap();
        let report = install(Shell::Bash, &paths, Some(&profile)).unwrap();
        assert!(report.backup.is_some());
        assert!(report.backup.unwrap().exists());
    }

    #[test]
    fn generated_scripts_reference_the_home_and_markers_are_wrapped() {
        let (_temp, paths) = temp_paths();
        for shell in Shell::ALL {
            let script = integration_script(shell, &paths);
            assert!(script.contains(&paths.base.display().to_string()));
            assert!(script.contains("capture.enabled"));
            assert!(!script.contains(MARKER_START));
            let block = marked_block(shell, &paths);
            assert!(block.starts_with(MARKER_START));
            assert!(block.trim_end().ends_with(MARKER_END));
        }
    }

    #[test]
    fn spool_round_trip() {
        let record = SpoolRecord {
            command: "docker compose up -d".into(),
            shell: Shell::Bash,
            cwd: Some("/work/app".into()),
            executed_at: now(),
            exit_code: Some(0),
        };
        let line = encode_spool_record(&record);
        let parsed = parse_spool_line(&line).unwrap();
        assert_eq!(parsed.command, record.command);
        assert_eq!(parsed.cwd, record.cwd);
        assert_eq!(parsed.shell, Shell::Bash);
    }

    #[test]
    fn drain_consumes_files_and_ignores_garbage() {
        let (temp, paths) = temp_paths();
        let record = SpoolRecord {
            command: "git status".into(),
            shell: Shell::Zsh,
            cwd: None,
            executed_at: now(),
            exit_code: Some(0),
        };
        std::fs::write(
            paths.spool_dir.join("zsh.spool"),
            format!("{}\nnot a record\n", encode_spool_record(&record)),
        )
        .unwrap();
        let records = drain_spool(&paths.spool_dir).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].command, "git status");
        assert_eq!(pending_spool_files(&paths.spool_dir), 0);
        assert!(temp.path().exists());
    }

    #[test]
    fn unreadable_base64_is_skipped() {
        assert!(parse_spool_line("2026-01-01T00:00:00Z|bash|0|!!!|$$$").is_none());
    }
}
