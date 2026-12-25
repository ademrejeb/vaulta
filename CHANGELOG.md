# Changelog

All notable changes to Vaulta are documented here. The format follows Keep a Changelog; versions follow SemVer for the CLI and on-disk formats.

## [0.2.0] - 2026-12-25

### Added

- **Automatic workspace detection**: `vaulta` inspects the current repository/project (`Cargo.toml`, `package.json` with `npm`/`pnpm`/`yarn`/`bun` detection, `docker-compose.yml`/`compose.yml` with per-service logs and DB detection, `Makefile`, `justfile`, `pyproject.toml`/`manage.py`, `go.mod`, `prisma/schema.prisma`) without manual setup.
- **`vaulta auto`**: one-command workspace bootstrap (`--dry-run`, `--no-save`, `--dir`, `--history`, `--promote-history`) that registers the project, saves discovered commands idempotently, and optionally imports shell history.
- **Read-only shell history import**: `vaulta capture import-history` reads PowerShell PSReadLine, Bash, Zsh (extended format), and Fish history, filters navigation noise, redacts secrets, and optionally auto-promotes frequent safe commands.
- **Zero-entry defaults**: `vaulta suggest` and `vaulta advise` auto-detect the current directory's project and surface matching detected commands even on an empty database; `vaulta add` auto-attaches the cwd project; TUI header/dashboard shows the detected workspace and adds `Ctrl+K → Auto-detect & save workspace`.
- **Parent-directory project resolution**: subdirectories automatically match their parent registered project.

## [0.1.2] - 2026-12-12

### Fixed

- Build the Intel macOS release archive on the current macOS runner.

## [0.1.1] - 2026-12-12

### Fixed

- Release packaging uses current macOS runners, checksummed archives and cross-platform installers.

## [0.1.0] — 2026-12-11

First complete release: CLI, TUI, local knowledge base, search, templates, workflows, capture, portability, encrypted sync.

### Added

- Dependency installers, checksummed release installers, Docker image/compose, Nix flake and platform integration docs.

- Read-only `vaulta capabilities` manifest for agent tooling and AI Agent Factory import.

- **Commands**: add/show/edit/delete/list, favorites, usage counters, automatic technology/category/tag inference, deterministic explanations, risk classification with reasons, duplicate detection (reported, never merged), related commands, stale-command suggestions, project context.
- **Search**: exact matching, FTS5 with prefix queries and bm25 ordering, normalized fuzzy matching, deterministic intent phrases, optional `SemanticProvider` interface with honest lexical fallback, explainable weighted ranking, local search history, filters and four sort orders.
- **TUI**: dashboard, command browser with preview/detail, live search, favorites, recent, templates with variable prompting, workflows with background execution and per-risk confirmation, projects, technologies, capture review, settings, command palette, context help, responsive layout, keyboard navigation.
- **Templates**: `{{variable}}` parsing, text/number/port/path validation, defaults, optional variables, regex/choices support, interactive prompts, shell-aware quoting, cloning and usage tracking.
- **Workflows**: ordered steps, per-step and workflow-level continue-on-error, confirmation policy, persisted runs with exit codes/stdout/stderr, dry-run previews, interactive creation, CLI and TUI execution.
- **Projects**: names, descriptions, directories, technologies, tags, current project, directory-to-project resolution, project-aware suggestions and filters.
- **Shell integration**: PowerShell, Bash, Zsh and Fish scripts; idempotent marker-block installation with backups; `--print`, `--profile`, uninstall; no-op when unchanged.
- **Capture**: opt-in enable/disable/pause/resume, base64 spool ingestion without prompt-time process spawning, directory/pattern exclusions, secret redaction, review/promote/ignore/delete/clear, duplicate hashing.
- **Safety**: ordered risk rules (informational/normal/elevated/destructive/unknown), direct argv execution, explicit shell detection, `--yes`/`--force` policy, no auto-execution, reflected in CLI and TUI.
- **Security**: Argon2id + XChaCha20-Poly1305 authenticated archives, versioned envelope, KDF bounds, tamper/wrong-passphrase detection, redaction rules for cloud tokens, JWTs, headers, credentials and private keys.
- **Portability**: versioned JSON archives, encrypted exports, selective project export, merge import with conflict reporting and tombstones, dry-run imports, timestamped backups, integrity checks, FTS repair.
- **Sync**: provider trait, filesystem provider, per-device encrypted snapshots, pull/merge with conflicts, deletion propagation, status.
- **Configuration**: TOML with validation, comment-preserving `config set`, environment overrides, `VAULTA_HOME` isolation, platform paths.
- **Diagnostics**: `vaulta doctor` (database, FTS, config, paths, capture, device, shell integration, clipboard), exit codes, JSON errors with hints.
- **Quality**: 163 unit/integration/CLI/TUI tests; benchmarks for CLI startup, 10k-command search, retrieval, TUI state startup; release CI matrix and install scripts.

### Known limitations at release

- No embedding model ships; semantic search is an interface + fallback.
- Filesystem is the only sync provider.
- Template/workflow authoring is richer in the CLI than in the TUI.
- PowerShell `$LASTEXITCODE` does not reflect cmdlet failures.
- Cancelling during a step does not kill the running child process.
- No formal third-party security audit.
