#!/usr/bin/env sh
# Remove the Vaulta binary. Knowledge data and shell integration are preserved.
set -eu
HOME_DIR="${HOME:-${USERPROFILE:-}}"
INSTALL_DIR="${VAULTA_INSTALL_DIR:-$HOME_DIR/.local/bin}"
if [ -f "$INSTALL_DIR/vaulta" ]; then rm -f "$INSTALL_DIR/vaulta"; echo "Removed $INSTALL_DIR/vaulta"
else echo "No binary at $INSTALL_DIR/vaulta"; fi
echo "The Vaulta database/config and shell integration were left untouched."
echo "Remove the shell block with 'vaulta init --uninstall' (or edit the profile) and delete the data directory only if intended."
