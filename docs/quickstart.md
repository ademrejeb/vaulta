# Quick start (under two minutes)

## 1. Install

```bash
cargo install --path crates/vaulta-cli --locked
```

Or unpack a release binary and put `vaulta`/`vaulta.exe` on `PATH`. Verify:

```bash
vaulta --version
vaulta doctor
```

## 2. Save your first command

```bash
vaulta add "docker compose up -d --build" --name "Rebuild stack"
```

`vaulta add` without arguments (and without flags) opens a short interactive form. Only the command text is required; name, tags and technology are suggested.

## 3. Find it the way you actually think

```bash
vaulta search "rebuild docker containers"
vaulta search "undo last git commit but keep changes"
vaulta search "check which ports are occupied"
```

Add `--explain` to see why results ranked where they did.

## 4. Reuse it

```bash
vaulta copy <id>     # clipboard
vaulta run <id>      # shows command, cwd and risk, then asks
```

`vaulta run` refuses `--yes` alone for elevated/destructive/unknown commands; add `--force` only when you mean it.

## 5. Make it reusable

```bash
vaulta template add \
  --name "Container logs" \
  --content "docker logs -f {{container}}" \
  --variable container=api

vaulta template use "Container logs"
```

Vaulta fills `container` from its default, resolves the command, and offers copy or run.

## 6. Chain a workflow

```bash
vaulta workflow add --name "Restart stack" \
  --step "Down::docker compose down" \
  --step "Build::docker compose up -d --build" \
  --step "Status::docker compose ps"

vaulta workflow run "Restart stack"
```

Each step is previewed; risky steps ask again. Run history is stored locally (`vaulta workflow runs`).

## 7. Browse in the TUI

```bash
vaulta
```

- `/` search, `Ctrl+K` palette, `n` new command.
- `Enter` opens details; `c` copies; `r` runs with a risk dialog.
- `R` runs a workflow on the Workflows screen; `u` uses a template.
- `?` lists every shortcut; `q` quits.

## 8. Optional: capture shell commands

```bash
vaulta init              # installs the marked hook block after backup
vaulta capture enable
# run any command in a new shell, then:
vaulta capture review
vaulta capture promote <id> --name "Useful command"
```

Capture is opt-in, stays local, applies exclusion rules and redacts detected secrets before storage. Disable with `vaulta capture disable`; remove hooks with `vaulta init <shell> --uninstall`.

## 9. Back up and move

```bash
vaulta export --encrypted                 # prompts for a passphrase
vaulta import vaulta-export-….vaulta --dry-run
vaulta import vaulta-export-….vaulta
```

Sync across machines without a server:

```bash
vaulta sync push --dir ~/Sync/vaulta --passphrase "same on every device"
vaulta sync pull --dir ~/Sync/vaulta --passphrase "same on every device"
```

The directory can be replicated by Syncthing, iCloud, a mounted share or a git repo; snapshots are encrypted before they land there.

## Where your data lives

`vaulta config path` and `vaulta doctor` print the exact locations. The database is one SQLite file; `vaulta backup` copies it safely.
