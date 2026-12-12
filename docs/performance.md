# Performance

Measured with the repository's own harnesses on a Windows 11 x64 machine, Rust 1.97.1, release profile (`lto = "thin"`, `codegen-units = 1`), local SSD. Numbers are medians/percentiles of real runs — not estimates.

Reproduce:

```bash
cargo build --release -p vaulta-cli
cargo run --release -p vaulta-cli --example bench_search
cargo run --release -p vaulta-tui --example bench_startup
```

## CLI startup

30 consecutive spawns of the release binary against a small seeded database:

| command | median | min | max |
|---|---:|---:|---:|
| `vaulta --version` | 9.4 ms | 9.0 ms | 9.9 ms |
| `vaulta stats` | 12.6 ms | 12.1 ms | 14.1 ms |
| `vaulta list` | 12.3 ms | 11.9 ms | 14.6 ms |
| `vaulta search "docker compose"` | 14.8 ms | 14.4 ms | 16.1 ms |

Target was < 100 ms; actual startup is ~12 ms including SQLite open, configuration load and command execution for read commands.

## Search at 10,000 commands

Fixture: 10,000 commands round-robin over Docker/Git/Kubernetes/Rust/Node/PostgreSQL/systemd/PowerShell, deterministic tags, technologies, projects, usage counts and favorites. Ten representative queries (five with intent phrasing, five lexical), five rounds each (50 samples), limit 20.

| metric | value |
|---|---:|
| average | 38.15 ms |
| p50 | 37.28 ms |
| p95 | 51.37 ms |
| max | 53.49 ms |
| average results | 18.0 |
| prefix retrieval (`find_command_by_prefix`) | 2.15 ms/call |
| index build (10k inserts) | 14.4 s (1.4 ms/command) |

The 50 ms target is met on average and at p50; p95 is ~1 ms over on this machine. Retrieval is ~2 ms.

What made the difference, in order of impact:

1. Search candidates are now a **lean projection** (12 columns, no relations) with SQL-side filters; full command rows with tags/technologies/projects are batch-loaded only for the final page.
2. Fuzzy matching was the dominant scoring cost. It now runs for candidates that already have a lexical signal and falls back to a full scan only when lexical layers find fewer results than the limit (typo-only queries). A cheap trigram plausibility gate still applies in the fallback.
3. Relation loading for small sets uses `IN (...)` instead of scanning every relation table; single-command retrieval dropped from ~20 ms to ~2 ms.
4. A fixed-width RFC 3339 fast path avoids the general chrono parser for the timestamp shape Vaulta writes.
5. FTS5 prefix queries (`"term"* OR …`) with bm25 ordering stay ~1.6 ms for 120 hits.

## TUI startup

State construction (`App::new`) without a terminal, 20 runs: **0.35 ms average**, 0.33 ms p50, 0.60 ms max. The first frame adds ratatui drawing only; startup does not scan the command table — the dashboard uses aggregates. The real TUI was also launched under a terminal and renders the full layout; automated render/interaction tests cover every screen and modal.

## Insert cost

1.4 ms per command comes from one transaction per insert (relations + FTS synchronization) plus SQLite fsync policy. This is the price of crash-safe single-command writes; bulk import of an existing archive is a different path (one transaction per entity in merge) and is not benchmarked here. If bulk ingestion becomes a priority, batching migrations is the next lever.

## Notes

- Target values are engineering goals, not guarantees across every machine. Re-run the harness on your hardware.
- The benchmark fixture includes intent-prone data on purpose; a purely random corpus would score differently.
