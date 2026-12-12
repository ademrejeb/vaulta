# CLI reference

Global flags must be usable before or after a subcommand:

```text
vaulta [--json] [--quiet] [--no-color] [COMMAND]
```

- `--json` — machine-readable output on stdout; errors are JSON on stderr.
- `--quiet` — suppress decorative lines, keep results.
- `--no-color` — disable ANSI (also respects `NO_COLOR`).

IDs accept any unique prefix. Commands, templates and workflows also resolve by exact case-insensitive name.

Exit codes: `0` ok, `1` error, `2` usage/invalid input, `3` not found/ambiguous, `4` conflict, `5` safety refusal, `6` security/decryption, `7` storage/IO, `130` cancelled, child exit code for failed `run`.

## Commands

### add

```text
vaulta add [COMMAND] [--name] [--description] [--explanation] [--category]
           [--tags a,b] [--tech a,b] [--project a,b] [--shell] [--cwd]
           [--env KEY=VALUE]... [--example] [--notes] [--risk LEVEL] [--no-prompt]
```

Only `COMMAND` is required; without it the interactive flow asks for the command, name (suggested), description, project (current project prefilled), tags (suggested) and risk. JSON: `{ "command": Command, "duplicates": [...] }`. Similar existing commands are reported, never merged.

### show / edit / delete / list

```text
vaulta show <id|name> [--related]
vaulta edit <id|name> [--name] [--command] [--description] [--explanation]
            [--category] [--tags] [--tech] [--project] [--shell] [--cwd]
            [--example] [--notes] [--interactive]
vaulta delete <id> [--yes]
vaulta list [--project] [--tech] [--tag] [--shell] [--category] [--favorite] [--limit N]
```

`show` prints metadata, deterministic explanation (unless you wrote one), safety reasons, related commands and usage history. `list` JSON: `{ "commands": [...], "count": N }`. Editing command text re-classifies risk.

### favorite / unfavorite / copy

```text
vaulta favorite <id>
vaulta unfavorite <id>
vaulta copy <id>
```

`copy` writes to the system clipboard and records a `copy` usage event. If the clipboard is unavailable it prints the command and still succeeds.

### run

```text
vaulta run <id> [--yes] [--force] [--dry-run] [--shell SHELL]
```

Shows command, invocation kind (`direct` = no shell, `shell` = pipes/redirection/globs), cwd and risk reasons. Policy:

| risk | interactive | `--yes` |
|---|---|---|
| informational / normal | asks unless `confirm_execution = false` | runs |
| elevated / destructive / unknown | always asks | refused unless `--force` |

`--dry-run` plans and prints only. No shell interpolation is used for direct commands. A non-zero child exit is propagated.

### search

```text
vaulta search <words...> [--project] [--tech] [--tag] [--shell] [--favorite]
              [--sort relevance|recent|frequency|created] [--limit N] [--explain]
```

Returns hybrid results with score and snippet. `--explain` prints the contribution breakdown and matched intents. JSON: `SearchResponse` (`query`, `hits[]` with `command`, `score`, `breakdown`, `reasons`, `snippet`, `took_ms`, `engine`, `notes`). With only filters and no text, results are listed by the chosen sort (recent by default).

### suggest / stale

```text
vaulta suggest [--limit N]     # project-aware, non-intrusive recommendations
vaulta stale [--days 180] [--limit N]
```

`stale` lists commands unused for N days (never-used commands count from creation); it only suggests, never deletes. JSON: `{project, commands}` and `{days, count, commands}`.

### recent / stats / history

```text
vaulta recent [--limit N]
vaulta stats
vaulta history [--limit N] [--clear]
```

`stats` includes counts, total uses, pending captures, top technologies/tags, most-used and database size. `history` lists distinct queries with frequency; search history never modifies or executes anything.

## Templates

```text
vaulta template list [--tag]
vaulta template add [--name] [--content] [--description] [--category] [--shell]
                    [--variable NAME[:kind][?][=default]]... [--tags] [--tech] [--no-prompt]
vaulta template show <id|name>
vaulta template use <id|name> [--value NAME=VALUE]... [--print] [--run [--yes --force]]
vaulta template edit <id> [--name] [--content] [--description] [--category] [--shell]
                          [--variable ...]... [--tags] [--tech]
vaulta template delete <id> [--yes]
vaulta template clone <id> [--name]
```

Variables: `text`, `number`, `port`, `path`; suffix `?` makes it optional; `=default` prefills. Missing required values fail with exit 2 unless prompted. `use` displays the resolved command with risk; `--print` only resolves, `--run` executes under the normal confirmation policy, otherwise it offers copy/run in a TTY. Values are quoted for shell templates so they cannot become syntax.

## Workflows

```text
vaulta workflow list
vaulta workflow add [--name] [--description] [--continue-on-error]
                    [--step "NAME::COMMAND"]... [--no-prompt]
vaulta workflow show <id|name> [--last-run]
vaulta workflow run <id|name> [--yes] [--force] [--dry-run] [--no-confirm]
vaulta workflow edit <id> [--name] [--description] [--continue-on-error true|false]
                          [--step ...]...
vaulta workflow delete <id> [--yes]
vaulta workflow runs [--workflow ID] [--limit N]
```

A step stops the workflow on failure unless `--continue-on-error` (workflow) or the step override applies. `--yes` runs without prompts but is refused if any step is elevated/destructive/unknown unless `--force`. Runs persist exit codes and truncated output; JSON returns the `WorkflowRun` including steps.

## Projects

```text
vaulta project list
vaulta project add NAME [--description] [--dir PATH] [--tech a,b] [--tags a,b]
vaulta project show <id|name>
vaulta project use [NAME]     # omit or "none" clears
vaulta project current
vaulta project delete <id|name> [--yes]
```

Projects group commands, templates' metadata and suggestions. A directory association lets capture and `project_for_directory` resolve context; Vaulta never changes your cwd.

## Capture

```text
vaulta capture enable|disable|status|pause|resume
vaulta capture list [--all] [--limit N]
vaulta capture review
vaulta capture show <id>
vaulta capture promote <id> [--name]
vaulta capture ignore <id>
vaulta capture delete <id> [--yes]
vaulta capture clear [--yes]
```

`list`, `review` and `promote` ingest pending spool files first. Capture is disabled by default and controlled by a marker file plus `capture.enabled`; hooks are installed separately with `vaulta init`.

## Shell integration

```text
vaulta init [powershell|bash|zsh|fish] [--uninstall] [--print]
            [--profile PATH] [--all]
```

Interactive by default: detects executables and lets you multi-select shells. `--print` writes the marked script(s) without touching profiles. Installation is idempotent, backs up profiles and only edits the `# >>> vaulta integration >>>` block. `--profile` requires a shell argument.

## Configuration

```text
vaulta config init [--force]
vaulta config path
vaulta config show
vaulta config get <section.key>
vaulta config set <section.key> <value>
```

`init` refuses to overwrite without `--force`. `set` preserves comments/order for scalar keys and validates the resulting configuration before writing atomically.

## Portability

```text
vaulta export [-o FILE] [--encrypted] [--passphrase] [--include-captures]
              [--project NAME]... [--compact]
vaulta import FILE [--passphrase] [--dry-run] [--merge]
vaulta backup [-o FILE]
vaulta sync push|pull|status|sync --dir DIR [--passphrase] [--include-captures]
vaulta doctor [--repair]
```

- Export defaults to a timestamped file in the cwd and refuses to overwrite.
- Passphrase resolution: `--passphrase`, `VAULTA_PASSPHRASE`, or an interactive no-echo prompt (with confirmation when creating).
- Import is always a merge; `--merge` is accepted for script compatibility. `--dry-run` reports without writing.
- Sync requires the same passphrase on every device. Push writes `snapshots/<device>.vaulta.enc` under `--dir`; pull merges all other devices and reports conflicts/duplicates.
- `doctor` exits 1 when checks fail; `--repair` rebuilds the FTS index first.

## JSON shapes (top level)

| command | shape |
|---|---|
| `add` | `{command, duplicates}` |
| `show` | `{command, explanation?, risk_reasons, related, usage}` |
| `list` | `{commands, count}` |
| `search` | `SearchResponse` |
| `stats` | `Stats` |
| `template list` | `{templates, count}` |
| `template use` | `ResolvedCommand` |
| `workflow list` | `{workflows, count}` |
| `workflow run` | `WorkflowRun` |
| `workflow runs` | `{runs, count}` |
| `project list` | `{projects, count}` |
| `capture list` | `{captures, ingested, skipped, redacted}` |
| `export` | `{file, encrypted, commands, exported_commands, templates, workflows, projects, includes_captures, bytes}` |
| `import` | `{dry_run, source, report}` |
| `sync push` | `PushReport` |
| `sync pull` | `PullReport` |
| `sync status` | `SyncStatus` |
| `doctor` | `{ok, checks, repair}` |
| errors | `{error:{code,message,hint}}` on stderr |
