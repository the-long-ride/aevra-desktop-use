#!/usr/bin/env bash
set -euo pipefail

# Installs the full Aevra Desktop UI application (includes bundled CLI).
OS="$(uname -s)"
if [ "$OS" = "Darwin" ]; then
  SRC_APP="${1:-./aevra-desktop.app}"
  TARGET_DIR="${AEVRA_DESKTOP_APP_DIR:-$HOME/Applications}"
  if [ ! -d "$SRC_APP" ]; then
    echo "error: macOS bundle not found at $SRC_APP" >&2
    exit 1
  fi
  mkdir -p "$TARGET_DIR"
  rm -rf "$TARGET_DIR/aevra-desktop.app"
  cp -R "$SRC_APP" "$TARGET_DIR/aevra-desktop.app"
  BIN_DIR="${AEVRA_CLI_BIN_DIR:-$HOME/.local/bin}"
  mkdir -p "$BIN_DIR"
  ln -sf "$TARGET_DIR/aevra-desktop.app/Contents/MacOS/aevra-desktop" "$BIN_DIR/aevra-desktop"
  echo "Installed Aevra Desktop.app to $TARGET_DIR/aevra-desktop.app and linked $BIN_DIR/aevra-desktop"
else
  SRC_DIR="${1:-.}"
  BIN_DIR="${AEVRA_CLI_BIN_DIR:-$HOME/.local/bin}"
  APPS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
  ICONS_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"
  if [ ! -f "$SRC_DIR/aevra-desktop" ]; then
    echo "error: aevra-desktop binary not found in $SRC_DIR" >&2
    exit 1
  fi
  mkdir -p "$BIN_DIR" "$APPS_DIR" "$ICONS_DIR"
  install -m 0755 "$SRC_DIR/aevra-desktop" "$BIN_DIR/aevra-desktop"
  if [ -f "$SRC_DIR/aevra-desktop.png" ]; then
    install -m 0644 "$SRC_DIR/aevra-desktop.png" "$ICONS_DIR/aevra-desktop.png"
  fi
  if [ -f "$SRC_DIR/aevra-desktop.desktop" ]; then
    sed "s|^Exec=.*|Exec=$BIN_DIR/aevra-desktop|g" "$SRC_DIR/aevra-desktop.desktop" > "$APPS_DIR/aevra-desktop.desktop"
  fi
  echo "Installed Aevra Desktop UI + CLI to $BIN_DIR/aevra-desktop"
fi
