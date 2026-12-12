# Installation and platform integration

Vaulta is a single Rust CLI with a local SQLite knowledge base. It has no server,
account, cloud dependency or mandatory background daemon.

## Requirements

| platform | source build | prebuilt | runtime |
|---|---|---|---|
| Windows x64 | Rust stable + MSVC Build Tools | `vaulta-windows-x64.zip` | clipboard optional |
| Linux x64 / arm64 | Rust + C toolchain + curl | `.tar.gz` | clipboard depends on desktop session |
| macOS Intel / Apple Silicon | Xcode CLT + Rust | `.tar.gz` | clipboard via macOS |
| NixOS/nix | flake | — | desktop libs for TUI clipboard |
| Docker | image | — | volume for `/data`; TUI needs `-it` |

Git is optional. Vaulta stores data in SQLite; encryption uses Rust crypto. No
Tesseract, Docker or external service is required.

## Windows

```powershell
# Check/install Rust and MSVC guidance, then build and install
.\scripts\install.ps1 -InstallDependencies

# Prebuilt release and PATH update
.\scripts\install.ps1 -FromRelease -Version 0.1.2 -AddToPath

# Dependencies only
.\scripts\install-deps.ps1 -DryRun
```

The installer does not edit your PowerShell profile. After installation:

```powershell
vaulta doctor
vaulta init        # optional shell integration; asks first and backs up
vaulta
```

`-InstallBuildTools` on `install-deps.ps1` installs Visual Studio Build Tools via
winget when needed for source builds. `-WithGit` installs Git.

## Linux

```bash
./scripts/install-deps.sh --with-git
./scripts/install.sh
# or let the installer bootstrap dependencies
./scripts/install.sh --install-deps --with-git
# prebuilt
./scripts/install.sh --from-release --version 0.1.2
```

System install:

```bash
sudo VAULTA_INSTALL_DIR=/usr/local/bin ./scripts/install.sh --from-release --version 0.1.2
```

The dependency script supports apt, dnf/yum, pacman, zypper and apk. Clipboard
support requires a working desktop session (X11/Wayland); the CLI still works
headlessly and reports clipboard failures.

## macOS

```bash
xcode-select --install
./scripts/install-deps.sh --with-git
./scripts/install.sh
```

## Cargo

```bash
cargo install --path crates/vaulta-cli --locked
# or
cargo install --git https://github.com/ademrejeb/vaulta --package vaulta-cli --locked
```

## Releases and checksums

Release assets:

- `vaulta-linux-x64.tar.gz`
- `vaulta-linux-arm64.tar.gz`
- `vaulta-macos-x64.tar.gz`
- `vaulta-macos-arm64.tar.gz`
- `vaulta-windows-x64.zip`

Installers verify `SHA256SUMS` when sha256sum/shasum is available. Assets are
built by `.github/workflows/release.yml` on `v*` tags; no release is claimed
until that workflow runs.

## Docker

```bash
docker build -t vaulta:local .
docker run --rm -v vaulta-data:/data vaulta:local stats
docker compose -f docker-compose.example.yml run --rm vaulta
```

TUI:

```bash
docker run --rm -it -v vaulta-data:/data vaulta:local
```

Persist `/data`. The image runs as UID 10001 and has no shell by default; use
`docker exec` only with an explicitly built image that includes one. Clipboard is
normally unavailable inside a container; use `vaulta copy` failure messaging or
the host binary.

## Nix

```bash
nix build .#default
./result/bin/vaulta --version
nix develop
```

## Uninstall and data

```bash
./scripts/uninstall.sh
# Windows
.\scripts\uninstall.ps1
```

Only the binary is removed. The knowledge database, configuration, backups and
shell integration remain. Remove the Vaulta data directory or use the documented
`vaulta init` uninstall flow when you intend to erase them.

## First-run and verification

```bash
vaulta doctor
vaulta add "docker compose up -d --build" --name "Rebuild services"
vaulta search "start docker compose"
vaulta list
vaulta init            # shell hooks are opt-in and ask first
vaulta capture status  # capture disabled by default
```

See [quickstart.md](quickstart.md), [shell-integration.md](shell-integration.md)
and [integration-guide.md](integration-guide.md).
