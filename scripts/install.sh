#!/usr/bin/env sh
# Vaulta installer for Linux and macOS.
# Source build by default; --from-release downloads a GitHub release archive.
set -eu
REPO_SLUG="${VAULTA_REPO:-ademrejeb/vaulta}"
HOME_DIR="${HOME:-${USERPROFILE:-}}"
[ -n "$HOME_DIR" ] || { echo "error: HOME/USERPROFILE is not set" >&2; exit 1; }
INSTALL_DIR="${VAULTA_INSTALL_DIR:-$HOME_DIR/.local/bin}"
MODE="source"
VERSION=""
INSTALL_DEPS=0
WITH_GIT=0
DRY_RUN=0

usage() {
  cat <<'USAGE'
Usage: scripts/install.sh [options]
  --from-source          build this checkout (default)
  --from-release         download a prebuilt release archive
  --version VERSION      release version (default: latest)
  --install-dir DIR      destination (default: ~/.local/bin)
  --install-deps         run install-deps.sh when cargo is missing
  --with-git             install Git when missing (dependency installer)
  --dry-run              print actions only
  --help                 show this help

Environment: VAULTA_REPO, VAULTA_INSTALL_DIR, VAULTA_RELEASE_BASE, VAULTA_ASSUME_YES
USAGE
}
while [ $# -gt 0 ]; do
  case "$1" in
    --from-source) MODE="source" ;;
    --from-release) MODE="release" ;;
    --version) [ $# -ge 2 ] || { echo "error: --version needs a value" >&2; exit 2; }; VERSION="$2"; shift ;;
    --install-dir) [ $# -ge 2 ] || { echo "error: --install-dir needs a value" >&2; exit 2; }; INSTALL_DIR="$2"; shift ;;
    --install-deps) INSTALL_DEPS=1 ;;
    --with-git) WITH_GIT=1 ;;
    --dry-run) DRY_RUN=1 ;;
    --help|-h) usage; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done
run() { if [ "$DRY_RUN" = "1" ]; then printf 'DRY-RUN: %s\n' "$*"; return 0; fi; "$@"; }
need() { command -v "$1" >/dev/null 2>&1 || { echo "error: $1 is required." >&2; exit 1; }; }
download() {
  if command -v curl >/dev/null 2>&1; then curl -fL --retry 3 --proto '=https' --tlsv1.2 -o "$2" "$1"
  elif command -v wget >/dev/null 2>&1; then wget -O "$2" "$1"
  else echo "error: curl or wget is required." >&2; exit 1; fi
}
latest_version() {
  need curl
  tag=$(curl -fsSL "https://api.github.com/repos/${REPO_SLUG}/releases/latest" | sed -n 's/.*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
  [ -n "$tag" ] || { echo "error: no release found for $REPO_SLUG." >&2; exit 1; }
  printf '%s\n' "$tag"
}
install_binary() {
  src=$1
  [ -f "$src" ] || { echo "error: binary not found: $src" >&2; exit 1; }
  run mkdir -p "$INSTALL_DIR"
  run install -m 0755 "$src" "$INSTALL_DIR/vaulta"
  if [ "$DRY_RUN" != "1" ]; then "$INSTALL_DIR/vaulta" --version; fi
  echo "Installed: $INSTALL_DIR/vaulta"
  case ":$PATH:" in *":$INSTALL_DIR:"*) ;; *) echo "Add to PATH: export PATH=\"$INSTALL_DIR:\$PATH\"" ;; esac
  echo
  echo "Next:"
  echo "  vaulta doctor    # verify database, config and clipboard"
  echo "  vaulta init      # install shell integration (asks first)"
  echo "  vaulta           # open the TUI"
  echo "Capture is opt-in: vaulta capture enable"
}
OS=$(uname -s 2>/dev/null || echo unknown); ARCH=$(uname -m 2>/dev/null || echo unknown)
case "$OS" in Linux) OS_SLUG="linux" ;; Darwin) OS_SLUG="macos" ;; *) echo "error: use scripts/install.ps1 on Windows." >&2; exit 1 ;; esac
case "$ARCH" in x86_64|amd64) ARCH_SLUG="x64" ;; arm64|aarch64) ARCH_SLUG="arm64" ;; *) echo "error: unsupported arch: $ARCH" >&2; exit 1 ;; esac
if [ "$MODE" = "release" ]; then
  need tar
  ASSET="vaulta-${OS_SLUG}-${ARCH_SLUG}.tar.gz"
  tag="${VERSION:-$(latest_version)}"; version="${tag#v}"
  base="${VAULTA_RELEASE_BASE:-https://github.com/${REPO_SLUG}/releases/download/v${version}}"
  tmp=$(mktemp -d "${TMPDIR:-/tmp}/vaulta-install.XXXXXX"); trap 'rm -rf "$tmp"' EXIT INT TERM
  echo "Downloading ${base}/${ASSET}"
  download "${base}/${ASSET}" "$tmp/$ASSET"
  if download "${base}/SHA256SUMS" "$tmp/SHA256SUMS" 2>/dev/null; then
    expected=$(awk -v a="$ASSET" '$2 == a || $2 == "*"a {print $1}' "$tmp/SHA256SUMS" | head -n1)
    if [ -n "$expected" ]; then
      if command -v sha256sum >/dev/null 2>&1; then actual=$(sha256sum "$tmp/$ASSET" | awk '{print $1}')
      elif command -v shasum >/dev/null 2>&1; then actual=$(shasum -a 256 "$tmp/$ASSET" | awk '{print $1}'); fi
      [ -z "${actual:-}" ] || [ "$actual" = "$expected" ] || { echo "error: checksum mismatch" >&2; exit 1; }
    fi
  fi
  tar -xzf "$tmp/$ASSET" -C "$tmp"
  install_binary "$(find "$tmp" -type f -name vaulta | head -n1)"
  exit 0
fi
if ! command -v cargo >/dev/null 2>&1; then
  if [ "$INSTALL_DEPS" = "1" ]; then
    dep_args="--yes"; [ "$WITH_GIT" = "1" ] && dep_args="$dep_args --with-git"; [ "$DRY_RUN" = "1" ] && dep_args="$dep_args --dry-run"
    sh "$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)/install-deps.sh" $dep_args
  else
    echo "error: cargo is missing. Run scripts/install-deps.sh or use --install-deps." >&2; exit 1
  fi
fi
# After a child dependency installer, source/refresh the Cargo environment in
# this shell; child exports do not propagate.
if [ -f "$HOME_DIR/.cargo/env" ]; then . "$HOME_DIR/.cargo/env"; fi
PATH="$HOME_DIR/.cargo/bin:$PATH"
export PATH
need cargo
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
echo "Building Vaulta (release)..."
run cargo build --release --locked -p vaulta-cli --manifest-path "$ROOT/Cargo.toml"
install_binary "$ROOT/target/release/vaulta"
