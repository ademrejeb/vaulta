# Architecture

Vaulta is a Cargo workspace with a strict dependency direction: domain logic never depends on an interface, and persistence/search are traits the interface composes.

```mermaid
flowchart LR
  cli[vaulta-cli] --> core[vaulta-core]
  cli --> storage[vaulta-storage]
  cli --> search[vaulta-search]
  cli --> security[vaulta-security]
  cli --> shell[vaulta-shell]
  cli --> sync[vaulta-sync]
  cli --> tui[vaulta-tui]
  tui --> core
  tui --> shell
  storage --> core
  search --> core
  sync --> core
  sync --> security
  core --> security
```

## Crates

| crate | responsibility | notable rule |
|---|---|---|
| `vaulta-core` | models, validation, risk classifier, explanations, template engine, duplicate detection, config, paths, `VaultStore` and `SearchEngine` traits, `Vaulta` service facade, execution planning/running | no CLI/TUI/database dependencies |
| `vaulta-storage` | SQLite open/migrations, repositories, FTS5 synchronization, backups, integrity checks | one transaction per write; relations + FTS in the same transaction |
| `vaulta-search` | exact/FTS/fuzzy/intent/semantic orchestration, weighting, explainable score breakdown | never claims semantic without a provider |
| `vaulta-security` | secret redaction rules, Argon2id + XChaCha20-Poly1305 envelope | no I/O of keys, no logging of secrets |
| `vaulta-shell` | integration scripts, idempotent profile installation, spool parse/drain | only ever edits its marked block |
| `vaulta-sync` | versioned archives, merge/conflicts/tombstones, provider trait, filesystem provider | encrypted before reaching a provider |
| `vaulta-tui` | ratatui screens, event loop, background execution | UI thread never blocks on a child process |
| `vaulta-cli` | clap surface, human/JSON rendering, prompts, wiring | human output is a view over the same services |

## Domain model

`Command` is the central entity: content plus optional name/description/explanation/category, shell, cwd, env, example, notes, tags, technologies, projects, risk, source, favorite, usage counters and timestamps. Templates, workflows, projects, captures and usage events are separate aggregates.

Required fields are intentionally minimal: command content only. `vaulta add` derives a readable name, category, technologies, tags and a risk level; users can override everything.

State transitions that matter:

- `save_command` reclassifies risk when command text changes — an edit cannot leave a dangerous command labelled "normal".
- deleting a command/template/workflow/project records a tombstone so sync propagates the deletion.
- promote capture creates a command with `source = captured`, keeps the capture row and links both ids.

## Service layer

`Vaulta` owns `Arc<dyn VaultStore>` and `Arc<dyn SearchEngine>` plus loaded `Config`/`Paths`. Every operation the CLI and TUI perform goes through it: CRUD, search, templates, workflows, captures, projects, diagnostics, snapshots.

The trait is object-safe and `Send + Sync`; the SQLite implementation serializes access with a `Mutex<Connection>`. WAL mode means reads remain fast; writes are transactional. Workflow workers may call the store while the UI reads.

## Storage schema

Versioned migrations in `vaulta-storage/src/migrations/`, applied in a transaction and recorded in `schema_migrations`. Key tables:

```text
commands, command_tags, command_technologies, command_projects
templates, template_variables, template_tags, template_technologies
workflows, workflow_steps, workflow_runs, workflow_run_steps
projects, project_tags, project_technologies
tags, technologies
command_usage, captured_history, search_history
settings, tombstones, schema_migrations, commands_fts
```

- Foreign keys are enforced per connection.
- Relations are normalized; command reads batch-load tags/technologies/projects in three queries, never N+1.
- `commands_fts` is a regular FTS5 table (`unicode61 remove_diacritics 2`) refreshed inside the same transaction as the command row. `vaulta doctor --repair` rebuilds it, then runs `ANALYZE`/`PRAGMA optimize`.
- Before an irreversible upgrade, the pre-migration database is copied next to the original (`*.pre-vN.bak`).

## Search pipeline

1. Load filtered candidates from the store.
2. Query FTS5 (`"term"* OR …`), map rank position to a bounded full-text score.
3. Exact scoring over command text, name and query-word coverage.
4. Fuzzy token matching (normalized against a perfect match; typos still hit).
5. Intent signals from a deterministic phrase lexicon; each match is reported.
6. Metadata/usage/recency/favorite contributions.
7. Optional semantic provider over the strongest lexical candidates only.
8. Drop hits with no real lexical signal, sort (`relevance|recent|frequency|created`), truncate.

Every hit carries its `ScoreBreakdown` and reasons, so ranking is inspectable rather than magic.

No async runtime is used deliberately: SQLite is synchronous and child processes are managed with worker threads plus channels. Adding Tokio would increase binary size and startup cost without changing the concurrency shape.

## Execution model

`execution::plan` decides between:

- **Direct argv** — no shell, no interpolation, safe for simple commands.
- **Shell** — only when the command contains operators that require one (pipe, redirection, glob, substitution, multi-line), using the configured shell.

Before execution the CLI/TUI show the exact command, cwd, invocation kind and risk reasons. Policy: informational/normal follow `confirm_execution`; elevated/destructive/unknown always require confirmation, and non-interactive runs need `--force` for those. No path executes automatically.

Workflow runs iterate ordered steps, ask the observer for a decision per step, capture stdout/stderr and exit codes, stop on failure unless configured otherwise, and persist a `workflow_runs` row plus steps.

## Interfaces

- **CLI**: clap derive, global `--json/--quiet/--no-color`, exit codes mapped from typed errors, prompts via `dialoguer`, clipboard via `arboard`.
- **TUI**: crossterm events + ratatui, 80 ms poll tick, screens in `ui.rs`, key/action logic in `events.rs`, all child processes on worker threads with an mpsc channel. Workflow confirmations are modal and answered over a channel the worker blocks on.
- **Rendering tests** use ratatui's `TestBackend`; interaction tests drive the same `on_key` handlers as the event loop, without a terminal.

## Extension points

- `SemanticProvider` (`vaulta-search`) for local or remote embeddings.
- `SyncProvider` (`vaulta-sync`) for WebDAV/S3/self-hosted transports.
- New risk rules: one ordered block in `vaulta-core/src/risk.rs` plus tests.
- New explanations: one match arm in `vaulta-core/src/explain.rs` plus tests.
- Migrations: append a new file + constant; never edit an applied migration.

## Testing strategy

- Unit tests beside each module: risk, templates, redaction, crypto, fuzzy, intent, config, storage helpers.
- Integration tests in `vaulta-sync/tests`: service + SQLite + search end to end, templates, workflows, captures, export/import conflicts, sync push/pull/deletions.
- CLI tests in `vaulta-cli/tests`: real binary, temporary `VAULTA_HOME`, JSON shapes, exit codes.
- TUI tests in `vaulta-tui/tests`: full buffer renders at two sizes, every screen, modals/palette, plus keyboard flows.

No test writes to the developer's database or profiles; `VAULTA_HOME` overrides all paths.
