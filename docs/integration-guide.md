# Integration guide

Vaulta is local-first. Its integrations are shell hooks, clipboard, the TUI, the
export/import format and optional agent capability packs.

## Shell integration

```bash
vaulta init                 # detects shells, asks before modifying a profile
vaulta init powershell
vaulta init bash
vaulta init zsh
vaulta init fish
vaulta capture status
```

Installation backs up profiles and adds marked blocks; `vaulta init` can remove
them. Capture is **disabled by default**. Enable it explicitly:

```bash
vaulta capture enable
vaulta capture pause
vaulta capture resume
vaulta capture disable
```

Captured commands are redacted before persistence and stay local. The Rust
binary cannot inspect every interactive shell transparently; reliable behavior
comes from the installed shell hooks documented in
[shell-integration.md](shell-integration.md).

## Windows / PowerShell

```powershell
.\scripts\install.ps1 -InstallDependencies
vaulta doctor
vaulta init powershell
vaulta
```

PowerShell profiles are per-user and backed up. If scripts are blocked, run the
installer with `powershell -ExecutionPolicy Bypass -File ...`. Windows paths are
stored under the platform data/config directories; `VAULTA_HOME` isolates a
portable installation.

## Linux / macOS

Use the installer, then initialize the shell you actually use. Add `~/.local/bin`
to PATH if the installer printed that instruction. Clipboard support requires a
desktop session; SSH/headless environments produce an explicit unavailable error
instead of pretending a copy succeeded.

## AI Agent Factory / agents

Export the read-only pack:

```bash
vaulta capabilities > vaulta.capabilities.json
```

In Factory, import the JSON via **Tools & MCP → Import a CLI capability pack**,
attach the generated tools to an agent node and the `vaulta CLI capabilities`
skill to `skill_ids`. The manifest excludes `run`, capture, edit, import and all
other mutating/host-executing commands: agents can search and inspect knowledge,
while a human decides when a saved command is executed.

Factory's executor is argv-only, allowlisted, cwd-confined and output-capped. Set
`CLI_WORKSPACE_ROOT` and install the `vaulta` binary in the API container. See
`factory/docs/CLI_CAPABILITIES.md`.

## CI / automation

```bash
VAULTA_HOME=/tmp/vaulta-ci vaulta init
VAULTA_HOME=/tmp/vaulta-ci vaulta add "cargo test" --name "tests"
VAULTA_HOME=/tmp/vaulta-ci vaulta --json search "cargo"
VAULTA_HOME=/tmp/vaulta-ci vaulta export --output backup.vaulta
```

Use `VAULTA_HOME` to isolate test data. Do not enable capture in CI. JSON output
and exit codes are stable; encrypted exports require a passphrase supplied via
the documented environment/flag, never hard-coded.

## Docker / compose

```bash
docker build -t vaulta:local .
docker run --rm -v vaulta-data:/data vaulta:local search "postgres backup"
docker run --rm -it -v vaulta-data:/data vaulta:local
```

The TUI needs a TTY. Clipboard usually fails in containers; that is reported, not
faked. For shell capture, run the host binary because hooks must live in the
interactive shell process.

## Portability

- `vaulta export` creates a versioned JSON/archive.
- `vaulta export --encrypted` uses authenticated encryption.
- `vaulta import backup.vaulta --merge` is the supported restore path.
- Filesystem sync is available; no cloud account is required.
- Backups are explicit: `vaulta backup`.
- SQLite migrations run on upgrade; back up before major upgrades.

## Editors and other systems

Vaulta has no editor extension. Any script can use `vaulta --json` output. For
agent systems, use the read-only manifest above. For shell prompts, use the
installed hooks; do not scrape the database from prompt code.

## Uninstall

Run the uninstaller for the binary, then remove the marked shell blocks if
desired. The knowledge database is intentionally preserved until you remove the
Vaulta data directory. Treat encrypted exports/backups as sensitive.
