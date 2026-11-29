#!/usr/bin/env bash
set -euo pipefail

# Installs the standalone headless aevra-desktop CLI core onto user PATH.
BIN_DIR="${AEVRA_CLI_BIN_DIR:-$HOME/.local/bin}"
SRC_BIN="${1:-./aevra-desktop-cli}"

if [ ! -f "$SRC_BIN" ]; then
  echo "error: CLI binary not found at $SRC_BIN" >&2
  echo "Usage: $0 [path/to/aevra-desktop-cli]" >&2
  exit 1
fi

mkdir -p "$BIN_DIR"
install -m 0755 "$SRC_BIN" "$BIN_DIR/aevra-desktop-cli"
echo "Installed aevra-desktop-cli to $BIN_DIR/aevra-desktop-cli"
case ":$PATH:" in
  *":$BIN_DIR:"*) ;;
  *) echo "Add $BIN_DIR to your PATH (e.g. export PATH=\"$BIN_DIR:\$PATH\")." ;;
esac
