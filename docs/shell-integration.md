# Shell integration

Vaulta supports PowerShell, Bash, Zsh and Fish. Integration is explicit, reversible and never required for the CLI/TUI to work.

## What `vaulta init` changes

1. Detects executables on `PATH` and proposes the matching profiles.
2. Appends (or refreshes) exactly one block:

```text
# >>> vaulta integration >>>
... generated script ...
# <<< vaulta integration <<<
```

3. Before writing, copies the profile to `<profile>.vaulta-backup-<timestamp>`.
4. Writes a temporary file and renames it, so a crash cannot truncate your profile.
5. Running it again is a no-op if the block is unchanged; it only replaces its own block otherwise.

Nothing outside the markers is touched. Uninstall removes the block and leaves the rest byte-for-byte (trailing blank lines are trimmed).

Default profile locations:

| shell | Windows | Linux / macOS |
|---|---|---|
| PowerShell | `Documents\PowerShell\Microsoft.PowerShell_profile.ps1` (falls back to `Documents\WindowsPowerShell\…` for 5.1) | `~/.config/powershell/profile.ps1` |
| Bash | `~/.bashrc` | `~/.bashrc` |
| Zsh | `~/.zshrc` | `~/.zshrc` |
| Fish | `%XDG_CONFIG_HOME%\fish\config.fish` | `~/.config/fish/config.fish` |

Override for testing or custom layouts with `vaulta init <shell> --profile PATH`. `vaulta init <shell> --print` emits the marked block without writing anything.

## Hook design

The hooks do **not** call the `vaulta` binary on every prompt. Each one:

- checks `$VAULTA_HOME/capture.enabled` and `capture.paused` (two cheap file tests),
- reads the just-executed command from the shell's own history/event API,
- skips Vaulta's own commands and duplicates,
- appends one line to `$VAULTA_HOME/spool/<shell>.spool`:

```text
<rfc3339 timestamp>|<shell>|<exit code>|<cwd base64>|<command base64>
```

base64 removes all quoting problems across four shells. Vaulta ingests files later (`capture list/review/promote`), renaming each file before reading so a concurrently writing shell cannot lose a line.

### PowerShell

A `prompt` wrapper calls `Get-History -Count 1` after each command, records `$LASTEXITCODE` and the current provider path, and appends via `Add-Content`. The original prompt function is preserved. Reloading the profile does not wrap twice.

Limitation: `$LASTEXITCODE` only reflects native executables, not cmdlets; PowerShell scripts also leave it stale. It is informational.

### Bash / Zsh

`__vaulta_capture` reads the last command with `fc -ln -1`, which works in both Bash and Zsh and never includes history numbers or timestamp prefixes (unlike `history 1`). Exit status is captured before anything else runs. Bash calls it from the prompt path; in Zsh it is available for `precmd_functions`.

### Fish

`fish_postexec` receives the command line as `$argv[1]`. `$status` is captured first. `string replace -a` strips newlines from base64 output.

## Capture lifecycle

```text
vaulta capture enable      create capture.enabled, remove paused marker, config capture.enabled=true
vaulta capture pause       create capture.paused (enabled stays on)
vaulta capture resume      remove capture.paused
vaulta capture disable     remove both markers, config capture.enabled=false
vaulta capture status      state + hooks + pending spool files + pending captures
```

Before a captured command is stored, Vaulta applies:

- `capture.min_length` (default 3),
- `capture.exclude_directories` (case-insensitive prefix match, slash-normalized),
- `capture.exclude_patterns` (regular expressions; invalid patterns are ignored at ingestion, and validated configuration is recommended),
- secret redaction (default on). Redacted entries are flagged and shown as `[redacted]`.

Repeated ingestion is idempotent: a hash of shell+command+cwd+timestamp prevents duplicates across repeated `capture list/review` calls.

Promotion (`capture promote`) creates a normal command with `source = captured`, suggested metadata, the shell, the project resolved from cwd (if any), and links the capture to the new command. Ignoring or deleting a capture never deletes saved commands.

## Privacy

- Capture is **off by default** and must be enabled explicitly.
- Nothing is uploaded; spool files and the database stay under `VAULTA_HOME`.
- Redaction is a safeguard, not a guarantee. Review captures before promoting them; exclude whole directories you never want recorded.
- `capture clear` deletes captured history only; `vaulta delete` touches saved commands only.
- Exports exclude captures unless `--include-captures` is passed; sync excludes them unless `--include-captures` is passed.

## Verification and troubleshooting

```bash
vaulta doctor                 # includes shell integration and clipboard checks
vaulta init bash --print      # inspect exactly what would be installed
bash -n ~/.bashrc             # syntax check after install
```

- **No commands captured:** is `vaulta capture status` enabled? Is the shell restarted? Does the profile contain the marker block?
- **PowerShell execution policy:** if the profile cannot load, `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned` is the usual fix; this is a PowerShell policy, not Vaulta's.
- **`vaulta` not found in a new shell:** add the cargo bin directory (`%USERPROFILE%\.cargo\bin` or `~/.cargo/bin`) to `PATH`.
- **Spool not ingested:** run `vaulta capture list`; it drains spool files. `capture.paused` prevents writing new records.
