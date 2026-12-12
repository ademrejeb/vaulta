# Contributing

Thanks for improving Vaulta. This is a Rust workspace with a small, deliberate surface area; the fastest merge path is a focused change with a test that fails without it.

## Setup

```bash
git clone <your-fork>/vaulta
cd vaulta
cargo build
cargo test --workspace
```

Requirements: stable Rust (see `rust-toolchain.toml`), no system SQLite (bundled), no services.

Useful during development:

```bash
VAULTA_HOME=$(mktemp -d) cargo run -p vaulta-cli -- add "docker ps" --name Containers
cargo run -p vaulta-cli -- search "list containers"
cargo run -p vaulta-cli --            # TUI
cargo run --release -p vaulta-cli --example bench_search
```

Never point experiments at your real `VAULTA_HOME`; set it explicitly for tests and manual checks. Tests already isolate with temp directories, and CLI tests invoke the real binary with a temp home.

## Quality gates

Before a PR:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features
cargo test --workspace
cargo build --release -p vaulta-cli
```

The project treats warnings as bugs; clippy must stay clean.

## Architectural rules

- `vaulta-core` must not depend on CLI, TUI, `rusqlite`, ratatui or clap.
- Interfaces (CLI/TUI) call the `Vaulta` service; they do not talk to SQLite directly except for explicitly exposed maintenance methods.
- New persistence methods go through the `VaultStore` trait and are implemented once in `vaulta-storage`.
- Search ranking must stay explainable: update `ScoreBreakdown` and reasons instead of adding hidden boosts.
- Never advertise a capability that is not implemented. Semantic search without a provider is a fallback and must say so; sync without a provider is not "done".
- Execution safety is a first-class feature. A change that makes it easier to run risky commands without confirmation will be rejected.

## Tests

- Add a unit test next to the logic for rules, parsing, ranking, redaction or crypto.
- Cross-cutting behavior (templates, workflows, capture, import/export, sync conflicts) belongs in `vaulta-sync/tests/`.
- CLI behavior (JSON shapes, exit codes, prompts) belongs in `vaulta-cli/tests/cli.rs`.
- TUI screens go in `vaulta-tui/tests/render.rs` (render every screen at 80×24 and 120×40); keyboard flows in `interaction.rs`.
- Security tests must prove the guard: wrong passphrase, tampering, redaction of the exact secret, refusal of risky execution without `--force`.
- Do not test incidental formatting, echoes or wiring. Test behavior a user would notice.

No test may modify the developer's shell profile, database or backup directory.

## Migrations

- Applied migrations are immutable. Add `000N_*.sql`, register it in `MIGRATIONS`, and include an upgrade test if data is transformed.
- Keep FTS synchronization inside the same transaction as the owning write.
- Preserve foreign keys and cascades; deletions that must propagate record a tombstone in the service layer.

## Style

- Boring, explicit Rust. No clever macros for one call site.
- Avoid cloning in hot paths; measure with the benchmark examples when touching search or storage.
- Comments explain *why* (policy, tradeoff, format), not *what*.
- Keep error messages actionable: what failed, where, and what to do.
- Human CLI text is part of the product; JSON output is a contract (see `docs/cli-reference.md`).

## Commit and PR

Small commits with imperative subjects, for example:

```text
feat(search): rank intent matches above fuzzy-only hits
fix(capture): do not lose spool lines written during ingestion
test(security): reject archives with unbounded KDF memory
```

A PR should state:

1. the problem and user-visible behavior,
2. the commands/tests run and their result,
3. limitations or follow-ups that the change does **not** cover.

## Reporting security issues

Do not open a public issue for vulnerabilities. Use a private advisory or contact the maintainers; include a reproduction, affected version and impact. See `docs/security.md`.
