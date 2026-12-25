# Vaulta

**Your personal command knowledge base.**

Vaulta remembers the terminal commands you actually use: it captures them (opt-in), organizes them by project and technology, finds them from fuzzy or natural-language descriptions, explains what they do, fills in reusable templates, and runs multi-step workflows with explicit confirmation at every risky step.

Rust · CLI + TUI · SQLite/FTS5 · local-first · open source · no account, no cloud, no telemetry.

---

## Why Vaulta exists

Every developer has a `notes.md` with commands that slowly rots. Shell history is one flat, unsearchable list that loses context after a reboot. Wikis are faster to abandon than to update. Meanwhile the commands that matter — the exact `pg_dump` invocation, the Compose rebuild, the `git reset --soft` for "undo but keep changes" — are remembered as vibes, not text.

Vaulta is a persistent, local memory layer for terminal operations:

- save a command in one keystroke of thought,
- find it by **what it does**, not the exact string you typed months ago,
- keep the metadata that gives it meaning: project, technology, tags, notes,
- reuse it with variables, or chain commands into workflows,
- understand its risk before running it,
- export, encrypt and carry your knowledge to another machine.

Everything works offline. The database is a single SQLite file you own.

## Features

| Area | What is implemented |
|---|---|
| Commands | CRUD, automatic technology/tag/risk inference, favorites, notes, usage counters, JSON output |
| Search | exact, SQLite FTS5 (prefix, ranked), fuzzy typo matching, deterministic intent phrases, optional semantic provider interface |
| Terminal UI | dashboard, command browser with search and preview, detail view, templates, workflows with live run log, projects, technologies, captures, settings, command palette, contextual help |
| Templates | `{{variables}}`, types/defaults/validation, interactive prompts, safe quoting, cloning, usage tracking |
| Workflows | ordered steps, per-step confirmation, continue-on-error policy, persisted run history with exit codes and output |
| Projects | directories, technologies, tags, current-project context, project-aware search and suggestions |
| Capture | PowerShell/Bash/Zsh/Fish hooks, opt-in markers, exclusion rules, secret redaction, review-and-promote flow |
| Safety | ordered risk rules with reasons, confirmation policy, direct argv execution, shell invocation only when needed, no auto-run |
| Portability | plain/encrypted archives (Argon2id + XChaCha20-Poly1305), merge import with conflicts and tombstones, encrypted filesystem sync |
| Diagnostics | `vaulta doctor`, integrity checks, FTS rebuild, timestamped backups |

## Install

### From source (all platforms)

```bash
git clone https://github.com/ademrejeb/vaulta
cd vaulta
cargo install --path crates/vaulta-cli --locked
```

Or use the platform helpers (they never edit profiles):

```bash
./scripts/install-deps.sh --with-git
./scripts/install.sh
./scripts/install.sh --from-release --version 0.1.2
```

```powershell
.\scripts\install.ps1 -InstallDependencies
.\scripts\install.ps1 -FromRelease -Version 0.1.2 -AddToPath
```

Full platform/dependency/Docker/Nix/uninstall guide:
[`docs/installation.md`](docs/installation.md). Shell, CI, Docker and agent
integration: [`docs/integration-guide.md`](docs/integration-guide.md).

Requires Rust stable (1.85+). SQLite is compiled in (`rusqlite` bundled); no system SQLite needed.

### Prebuilt binaries

Release automation builds Windows x64, Linux x64/ARM64, macOS Intel/Apple Silicon. Download the archive for your target from the releases page, extract `vaulta` (`vaulta.exe` on Windows), and put it on `PATH`.

### First-time setup

```bash
vaulta doctor        # database, config, paths, clipboard, hooks
vaulta init          # detect shells and install the integration (asks first)
vaulta               # opens the TUI
```

`vaulta init` backs up every profile it touches, writes only a marked block, and is idempotent. Remove it with `vaulta init <shell> --uninstall`.

### Two-minute quick start

```bash
# 1. save a command (only the command text is required)
vaulta add "docker compose up -d --build" --name "Rebuild stack" --project Techverse

# 2. find it with different words
vaulta search "rebuild docker containers"

# 3. reuse it
vaulta copy <id>
vaulta run <id>            # prints command, cwd, risk; asks before running

# 4. template
vaulta template add --name "Container logs" \
  --content "docker logs -f {{container}}" --variable container=api
vaulta template use "Container logs"

# 5. workflow
vaulta workflow add --name "Restart stack" \
  --step "Down::docker compose down" \
  --step "Build::docker compose up -d --build"
vaulta workflow run "Restart stack"

# 6. browse and search visually
vaulta
```

## CLI overview

Run `vaulta --help` or `vaulta <command> --help` for every flag.

```text
vaulta auto [--dir PATH] [--dry-run] [--no-save] [--history] [--promote-history]
vaulta add [COMMAND] [--name] [--description] [--tags] [--tech] [--project]
vaulta show <id|name> [--related]
vaulta edit <id|name> [--name] [--command] [--tags] ...
vaulta delete <id> --yes
vaulta list [--project] [--tech] [--tag] [--favorite] [--limit]
vaulta favorite|unfavorite <id>
vaulta copy <id>
vaulta run <id> [--yes] [--force] [--dry-run]
vaulta search <words...> [--project] [--tech] [--sort] [--explain]
vaulta advise "<task>" [--project] [--tech] [--dir PATH] [--budget N] [--limit N] [--json]
vaulta recent | suggest [--dir PATH] | stale | stats | history
vaulta template list|add|show|use|edit|delete|clone
vaulta workflow list|add|show|run|edit|delete|runs
vaulta project list|add|show|use|current|delete
vaulta capture enable|disable|status|pause|resume|list|review|promote|ignore|delete|clear|import-history
vaulta init [shell] [--uninstall] [--print] [--profile PATH] [--all]
vaulta config init|path|show|get|set
vaulta export [--encrypted] [--include-captures] [--project]
vaulta import FILE [--dry-run] [--passphrase]
vaulta sync push|pull|status|sync --dir DIR
vaulta backup | doctor [--repair]
vaulta                     # TUI
```

Machine-readable output is available everywhere with `--json`; human output is colorized only on a TTY (`--no-color`, `NO_COLOR` respected).

Exit codes: `0` ok · `1` error · `2` usage/invalid input · `3` not found · `4` conflict · `5` safety refusal · `6` crypto/security · `7` storage/IO · command failures propagate the child's code.

IDs may be abbreviated to any unique prefix; commands, templates and workflows can also be selected by exact name.

## TUI

```text
┌ Vaulta ──────────────────────────────────────────────────────────────┐
│ VAULTA  command knowledge base   @ Techverse   capture off           │
│ / search naturally: "undo last commit but keep changes"              │
└──────────────────────────────────────────────────────────────────────┘
│ 1 Overview       │  Rebuild stack                    0.91            │
│ 2 All commands   │  docker compose up -d --build                      │
│ 3 Favorites      │                                                    │
│ 4 Recent         │  What it does                                      │
│ 5 Templates      │  Creates and starts the services defined in your   │
│ 6 Workflows      │  Compose file.                                     │
│ 7 Projects       │  -d / --detach   runs in the background …         │
│ 8 Technologies   │                                                    │
│ 9 Captured       │  Safety                                            │
│ 0 Settings       │  - no elevated or destructive pattern detected     │
└──────────────────────────────────────────────────────────────────────┘
 ready
 j/k move · Enter open · / search · n new · c copy · r run · d delete …
```

Keyboard-first: `/` search (live, intent-aware), `Ctrl+K` command palette, `n` new command, `e`/`E` edit name/description, `d` delete with confirmation, `f` favorite, `c` copy, `r` run with risk dialog, `R` run workflow, `u` use template (fills variables), `p` promote capture, `i` ignore, `a` all/new captures, `s` ingest spool, `?` help, `q` quit. `Tab`/`1`–`9` change screen; `Esc` goes back.

Workflows run on a worker thread; the event loop stays responsive, steps stream into the log panel, and elevated/destructive/unknown steps open a confirmation dialog.

## Shell integration and capture

```bash
vaulta init                 # interactive: choose detected shells
vaulta init powershell      # Windows PowerShell (first-class)
vaulta init bash
vaulta init zsh
vaulta init fish
vaulta init bash --print    # inspect the exact script
vaulta init bash --uninstall
```

Hooks do **not** call `vaulta` on every prompt. They append one base64-encoded line to `$VAULTA_HOME/spool/<shell>.spool`; Vaulta ingests, redacts and deduplicates later:

```text
timestamp|shell|exit|cwd_base64|command_base64
```

Capture is **off by default**:

```bash
vaulta capture enable      # writes the marker + config
vaulta capture pause       # keep the setting, stop recording
vaulta capture resume
vaulta capture status
vaulta capture review      # ingest spool, promote/ignore/delete one by one
vaulta capture list        # ingest and list
vaulta capture promote <id> --name "Rust tests"
vaulta capture clear --yes # delete history, never saved commands
```

Before storage, commands are filtered by `capture.exclude_directories` / `capture.exclude_patterns` and scanned for secrets (cloud keys, GitHub/Slack/Stripe tokens, JWTs, bearer headers, password/key assignments, connection-string credentials, private key blocks, high-entropy tokens). Redaction is best effort, not a guarantee; redacted entries are marked. See [docs/security.md](docs/security.md).

Limitations, stated plainly: PowerShell's `$LASTEXITCODE` is only meaningful for native processes, not cmdlets; hooks only see commands executed after installation. To bootstrap from existing shell history (PowerShell PSReadLine, Bash, Zsh, Fish), run `vaulta capture import-history` or `vaulta auto --history` — imports are read-only, noise-filtered, and pass through secret redaction.

## Templates

```bash
vaulta template add --name "SSH" --content "ssh {{user}}@{{host}} -p {{port}}" \
  --variable user=deploy --variable host --variable port:port=22
vaulta template use SSH --value host=db.local
```

Variables support `text`, `number`, `port` and `path` types, defaults, required/optional (`name?`), regex validation and choices. Values are treated as data: templates rendered for a shell are single-quoted for that shell, and commands without shell metacharacters execute as direct argv.

## Workflows

```bash
vaulta workflow add --name "Django dev" \
  --step "Venv::source .venv/bin/activate" \
  --step "Deps::pip install -r requirements.txt" \
  --step "Migrate::python manage.py migrate" \
  --step "Serve::python manage.py runserver"

vaulta workflow show "Django dev"
vaulta workflow run "Django dev"          # previews every step, confirms each
vaulta workflow run "Django dev" --yes    # non-interactive; risky steps need --force
vaulta workflow runs --json
```

Runs and per-step output/exit codes are stored locally. A failed step stops later steps unless `continue_on_error` is enabled for the workflow or step. `--dry-run` prints the plan without executing. Interactive workflows can be created without YAML.

## Search

1. **Exact** — command text, name, tags, tokens.
2. **Full-text** — FTS5 with prefix terms and bm25 ordering.
3. **Fuzzy** — typo-tolerant matching over name/command/description, normalized 0–1.
4. **Intent** — deterministic phrases ("undo last commit but keep changes" → `git reset --soft`), reported as `intent: …`.
5. **Semantic (optional)** — a provider trait exists and is used only when configured. **No embedding model ships.** If `search.semantic_enabled = true` without a provider, the response says so and falls back to lexical + fuzzy.

Ranking combines exact, FTS, fuzzy, intent, metadata, usage, recency and favorites. `vaulta search … --explain` shows each contribution. Filters: `--project`, `--tech`, `--tag`, `--favorite`; sorts: relevance, recent, frequency, created. Search history is local and used only for suggestions.

## Export, import, sync

```bash
vaulta export --output vaulta.vaulta                    # JSON archive
vaulta export --encrypted --include-captures            # prompts for passphrase
vaulta import vaulta.vaulta --merge
vaulta import vaulta.vaulta --dry-run
```

- Archive format is versioned and validated before import.
- Encrypted archives use Argon2id (19 MiB, t=2) + XChaCha20-Poly1305, a random 24-byte nonce and authenticated magic/AAD. Wrong passphrase and tampering are reported distinctly.
- Merge is id-stable: newer `updated_at` wins; equal timestamps with different content become reported conflicts with the local copy kept; tombstones delete only older local data. Duplicates are reported, never silently merged.
- Captured shell history is **excluded by default**.
- Selective export by project is supported.

Sync is real, not a stub: `vaulta sync push --dir <dir> --passphrase …` writes an encrypted snapshot per device; `pull` decrypts every other device and merges with the same conflict policy; deletions propagate via tombstones. The shipped provider is a filesystem directory you replicate with your own tool (Syncthing, iCloud, a mount, a git repo). No Vaulta server, no plaintext in the cloud. A `SyncProvider` trait is the seam for WebDAV/S3/self-hosted providers.

## Configuration

```bash
vaulta config path
vaulta config init            # write documented defaults (comment-preserving edits afterwards)
vaulta config show
vaulta config get search.max_results
vaulta config set search.max_results 50
```

TOML, validated on load. Unknown keys are rejected. Additive `config set` edits preserve comments and ordering; lists are edited directly in the file. Environment overrides: `VAULTA_HOME`, `VAULTA_DB`, `VAULTA_CONFIG`, `VAULTA_DEFAULT_SHELL`, `VAULTA_MAX_RESULTS`, `VAULTA_THEME`, `VAULTA_FUZZY`, `VAULTA_CAPTURE`, `VAULTA_PASSPHRASE`, `VAULTA_SYNC_DIR`, `VAULTA_LOG`.

Paths follow platform conventions (`directories`): on Windows `%APPDATA%\vaulta\vaulta\data`; on Linux/macOS the XDG/ProjectDirs equivalents. `VAULTA_HOME` puts everything in one directory (tests use this). Full reference: [docs/configuration.md](docs/configuration.md).

## Data and safety

- Single SQLite database, WAL mode, foreign keys, versioned migrations, automatic pre-upgrade copy. `vaulta backup`, `vaulta doctor --repair`.
- Risk levels: informational, normal, elevated, destructive, unknown — with rule-by-rule reasons. `--yes` is not enough for elevated/destructive/unknown commands or workflow steps; they need `--force` (or an interactive confirmation in the TUI). Unknown tools and uninspectable shell payloads are not trusted.
- No automatic execution: search, startup, import and capture never execute anything.
- Commands without shell syntax run as direct argv; pipes/redirection/globs are identified and run through the configured shell. Vaulta never builds a command string by interpolating user input outside the template quoting rules.
- `vaulta init` never overwrites unmarked profile content; every change has a timestamped backup.
- Secrets are redacted before capture storage; encryption keys derive from your passphrase and are never logged or persisted.

Security details and threat model: [docs/security.md](docs/security.md).

## Development

```bash
cargo fmt --all
cargo clippy --workspace --all-targets --all-features
cargo test --workspace
cargo build --release -p vaulta-cli
```

Workspace layout and dependency direction: [docs/architecture.md](docs/architecture.md). Integration tests run the real binary with `VAULTA_HOME` pointed at temp directories, so they never touch your database or shell profiles.

Performance harness:

```bash
cargo run --release -p vaulta-cli --example bench_search
```

Measured results live in [docs/performance.md](docs/performance.md) — they are produced by that harness, not marketing numbers.

## Known limitations

- No embedding model is bundled; semantic search is an interface plus honest fallback.
- One sync provider ships (filesystem); no hosted service.
- The TUI creates commands quickly and manages captures/workflows, but template and workflow authoring is richer in the CLI.
- Shell hooks capture the command line, not a full terminal session; exit codes depend on each shell's APIs.
- Secret detection is best effort and can produce false positives/negatives.
- Clipboard depends on a desktop session; headless usage prints the command instead.
- Running a step and then cancelling waits for the current process (the TUI does not block, but the child is not killed).

## Roadmap

1. Local embedding provider (small ONNX model) behind the existing semantic interface.
2. WebDAV/S3 sync providers and device discovery on top of the same encrypted snapshot protocol.
3. Rich template/workflow editors in the TUI.
4. Shell completion generation for all subcommands.
5. Optional git-backed encrypted sync with automatic snapshot retention.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Small, tested changes are welcome: run `cargo fmt`, `cargo clippy`, `cargo test`. Security-relevant changes need a test proving the guard.

## Agent tooling

`vaulta capabilities` emits a schema-versioned, read-only manifest of safe
retrieval/inspection commands. It deliberately excludes `run`, capture, import,
edit and other mutating or host-executing operations. The manifest can be
imported into AI Agent Factory as typed CLI tools plus a usage skill; agents can
search and inspect saved knowledge, while a human decides when to execute a
command.

## License

MIT. See [LICENSE](LICENSE).

---

Vaulta is a knowledge system, not an unrestricted shell automation engine. It asks before doing anything irreversible — and it tells you why.
