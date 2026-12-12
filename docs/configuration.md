# Configuration

Vaulta reads one TOML file, validates it, and refuses unknown keys. The file is optional: defaults apply when it does not exist.

```bash
vaulta config path     # authoritative location on this machine
vaulta config init     # write documented defaults
vaulta config show     # effective configuration (after env overrides)
vaulta config get search.max_results
vaulta config set search.max_results 50
```

`config set` edits a single scalar in place, preserving comments and ordering, validates the result, and writes atomically. Lists (`capture.exclude_patterns`, `capture.exclude_directories`) are edited directly in the file. `config init --force` rewrites the file with documented defaults; without `--force` it refuses to overwrite.

## Schema

```toml
[general]
default_shell = "powershell"   # powershell | bash | zsh | fish | sh
default_view = "dashboard"     # dashboard | commands | search
confirm_execution = true       # ask before normal commands
show_suggestions = true

[database]
backup_on_upgrade = true       # pre-migration database copy

[search]
fuzzy_enabled = true
intent_enabled = true
semantic_enabled = false       # requires an embedding provider; otherwise falls back honestly
max_results = 20               # 1..500

[capture]
enabled = false                # shell hook also checks the capture.enabled marker
exclude_directories = []       # case-insensitive prefixes, slash-normalized
exclude_patterns = []          # regular expressions over the command text
redact_secrets = true
min_length = 3

[security]
require_confirmation_for_elevated = true
require_confirmation_for_destructive = true
allow_shell_execution = true

[ui]
theme = "auto"                 # auto | dark | light
show_usage_statistics = true
page_size = 50                 # 1..500
```

Validation rules (excerpt): shell must parse, `default_view` is one of the three values, result/page limits are in range, theme is one of `auto/dark/light`, exclude entries are non-empty, and unknown keys/fields are errors with the file path.

Default shell is platform-derived on first run (PowerShell on Windows, Bash elsewhere).

## Environment overrides

Applied after the file, before validation:

| variable | effect |
|---|---|
| `VAULTA_HOME` | put data, config, database, spool and backups under one directory |
| `VAULTA_DB` | explicit database file |
| `VAULTA_CONFIG` | explicit config file |
| `VAULTA_DEFAULT_SHELL` | overrides `general.default_shell` |
| `VAULTA_MAX_RESULTS` | overrides `search.max_results` |
| `VAULTA_THEME` | overrides `ui.theme` |
| `VAULTA_FUZZY` | `true/false/1/0/yes/no/on/off` |
| `VAULTA_CAPTURE` | `true/false/…` |
| `VAULTA_PASSPHRASE` | passphrase for export/import/sync (prefer `--passphrase` only when safe) |
| `VAULTA_SYNC_DIR` | default `--dir` for sync commands |
| `VAULTA_LOG` | tracing filter for diagnostics on stderr, e.g. `VAULTA_LOG=debug` |

`VAULTA_HOME` layout:

```text
$VAULTA_HOME/
  vaulta.db
  config.toml
  spool/
  backups/
  capture.enabled
  capture.paused
```

Without `VAULTA_HOME`, paths come from the `directories` crate's platform conventions. On Windows this is under `%APPDATA%\vaulta\vaulta\` (`data` for the database/spool, `config` for the TOML); on Linux XDG (`$XDG_DATA_HOME/vaulta/vaulta`, `$XDG_CONFIG_HOME/vaulta/vaulta/config.toml`); on macOS `~/Library/Application Support/dev.vaulta.vaulta`. Use `vaulta config path` and `vaulta doctor` rather than guessing.

## Capture semantics

`capture.enabled` in TOML is a preference; the authoritative runtime switch is `$VAULTA_HOME/capture.enabled` plus the absence of `capture.paused`. `vaulta capture enable/disable/pause/resume` keeps them in sync. Hooks check the markers directly, so toggling takes effect in already-open shells.

## Changing settings safely

- Configuration is loaded per process; a running TUI keeps its snapshot until restarted.
- Upgrades never rewrite your configuration.
- Invalid edits from an older version are tolerated by unknown-key rejection only when the key is valid; otherwise the CLI reports the file path and the parse error. Fix the file, or `vaulta config init --force` to restore documented defaults (you lose comments/lists).
- `vaulta doctor` revalidates the effective configuration and prints its path.
