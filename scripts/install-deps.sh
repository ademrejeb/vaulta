#!/usr/bin/env sh
# Install Vaulta build/runtime dependencies on Linux or macOS.
# Rust and a native C toolchain are required; Git is optional (sync/shell workflows).
set -eu
WITH_GIT=0
ASSUME_YES="${VAULTA_ASSUME_YES:-0}"
DRY_RUN=0

usage() {
  cat <<'USAGE'
Usage: scripts/install-deps.sh [options]
  --with-git   install Git when missing
  --yes        non-interactive package installation
  --dry-run    print actions only
  --help       show this help
USAGE
}
while [ $# -gt 0 ]; do
  case "$1" in
    --with-git) WITH_GIT=1 ;;
    --yes) ASSUME_YES=1 ;;
    --dry-run) DRY_RUN=1 ;;
    --help|-h) usage; exit 0 ;;
    *) echo "error: unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done
run() {
  if [ "$DRY_RUN" = "1" ]; then printf 'DRY-RUN: %s\n' "$*"; return 0; fi
  "$@"
}
confirm() {
  if [ "$ASSUME_YES" = "1" ]; then return 0; fi
  printf '%s [y/N] ' "$1"; read -r answer
  case "$answer" in y|Y|yes|YES) return 0 ;; *) return 1 ;; esac
}
HOME_DIR="${HOME:-${USERPROFILE:-}}"
[ -n "$HOME_DIR" ] || { echo "error: HOME/USERPROFILE is not set" >&2; exit 1; }
OS=$(uname -s 2>/dev/null || echo unknown)
if [ "$OS" = "Darwin" ]; then
  if ! xcode-select -p >/dev/null 2>&1; then
    echo "Xcode Command Line Tools are required. Run: xcode-select --install" >&2
    exit 1
  fi
  if [ "$WITH_GIT" = "1" ] && ! command -v git >/dev/null 2>&1; then
    if command -v brew >/dev/null 2>&1; then confirm "Install Git with Homebrew?" && run brew install git
    else echo "Install Git: https://git-scm.com/download/mac" >&2; fi
  fi
elif [ "$OS" = "Linux" ]; then
  SUDO="${SUDO:-sudo}"; if [ "$(id -u)" = "0" ]; then SUDO=""; fi
  if ! command -v cc >/dev/null 2>&1 || ! command -v curl >/dev/null 2>&1; then
    confirm "Install native build tools and curl with the system package manager?" || true
    if command -v apt-get >/dev/null 2>&1; then
      run $SUDO apt-get update
      run $SUDO apt-get install -y --no-install-recommends ca-certificates curl build-essential pkg-config
    elif command -v dnf >/dev/null 2>&1; then
      run $SUDO dnf install -y ca-certificates curl gcc gcc-c++ make pkgconf-pkg-config
    elif command -v yum >/dev/null 2>&1; then
      run $SUDO yum install -y ca-certificates curl gcc gcc-c++ make pkgconfig
    elif command -v pacman >/dev/null 2>&1; then
      run $SUDO pacman -Sy --needed --noconfirm base-devel ca-certificates curl pkgconf
    elif command -v zypper >/dev/null 2>&1; then
      run $SUDO zypper --non-interactive install ca-certificates curl gcc gcc-c++ make pkg-config
    elif command -v apk >/dev/null 2>&1; then
      run $SUDO apk add --no-cache ca-certificates curl build-base pkgconf
    else
      echo "No supported package manager. Install a C toolchain, curl, ca-certificates and pkg-config." >&2
      exit 1
    fi
  fi
  if [ "$WITH_GIT" = "1" ] && ! command -v git >/dev/null 2>&1; then
    if command -v apt-get >/dev/null 2>&1; then run $SUDO apt-get install -y git
    elif command -v dnf >/dev/null 2>&1; then run $SUDO dnf install -y git
    elif command -v pacman >/dev/null 2>&1; then run $SUDO pacman -S --needed --noconfirm git
    elif command -v zypper >/dev/null 2>&1; then run $SUDO zypper --non-interactive install git
    elif command -v apk >/dev/null 2>&1; then run $SUDO apk add --no-cache git
    fi
  fi
else
  echo "Unsupported OS: $OS. Use scripts/install.ps1 on Windows." >&2
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
  if ! command -v curl >/dev/null 2>&1; then echo "curl is required to install Rust." >&2; exit 1; fi
  confirm "Rust is missing. Install rustup with the stable toolchain?" || { echo "Install Rust: https://rustup.rs" >&2; exit 1; }
  if [ "$DRY_RUN" = "1" ]; then
    echo "DRY-RUN: install rustup with stable toolchain"
  else
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
    # shellcheck disable=SC1090
    [ -f "$HOME_DIR/.cargo/env" ] && . "$HOME_DIR/.cargo/env"
  fi
fi
command -v cargo >/dev/null 2>&1 || { echo "Open a new terminal (or source ~/.cargo/env) and rerun." >&2; exit 1; }
echo "Rust: $(cargo --version)"
echo "Dependency check complete."
