#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="$PREFIX/bin"
PLIST_ID="com.antoinejt.ma-veille-daemon"
PLIST_PATH="$HOME/Library/LaunchAgents/$PLIST_ID.plist"
CONFIG_DIR="$HOME/Library/Application Support/ma-veille"
CONFIG_FILE="$CONFIG_DIR/config.toml"
LOG_ERR="/tmp/ma-veille-daemon.err"

usage() {
    echo "Usage: $0 [install|uninstall|logs]"
    exit 1
}

cmd_install() {
    echo "→ Building release binaries"
    cargo build --release

    echo "→ Installing binaries to $BIN_DIR"
    mkdir -p "$BIN_DIR"
    cp target/release/ma-veille-daemon "$BIN_DIR/ma-veille-daemon"
    cp target/release/ma-veille    "$BIN_DIR/ma-veille"

    echo "→ Setting up config"
    mkdir -p "$CONFIG_DIR"
    if [ ! -f "$CONFIG_FILE" ]; then
        cp config.toml.example "$CONFIG_FILE"
        echo "  Config created at $CONFIG_FILE"
        echo "  Edit it to add your RSS feeds."
    else
        echo "  Config already exists — skipping"
    fi

    echo "→ Installing launchd agent"
    cat > "$PLIST_PATH" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>Label</key><string>$PLIST_ID</string>
  <key>ProgramArguments</key>
  <array><string>$BIN_DIR/ma-veille-daemon</string></array>
  <key>RunAtLoad</key><true/>
  <key>KeepAlive</key><true/>
  <key>StandardOutPath</key><string>/tmp/ma-veille-daemon.log</string>
  <key>StandardErrorPath</key><string>$LOG_ERR</string>
</dict></plist>
PLIST

    launchctl bootout "gui/$(id -u)" "$PLIST_PATH" 2>/dev/null || true
    launchctl bootstrap "gui/$(id -u)" "$PLIST_PATH"

    echo ""
    echo "Done. Daemon running — logs: $LOG_ERR"

    case ":$PATH:" in
        *":$BIN_DIR:"*) echo "Run 'ma-veille' to open the interface." ;;
        *) echo "⚠ $BIN_DIR is not in your PATH."
           echo "  Add this to your ~/.zshrc (or ~/.bashrc):"
           echo "    export PATH=\"\$HOME/.local/bin:\$PATH\""
           ;;
    esac
}

cmd_uninstall() {
    echo "→ Stopping daemon"
    launchctl bootout "gui/$(id -u)" "$PLIST_PATH" 2>/dev/null || true
    rm -f "$PLIST_PATH"

    echo "→ Removing binaries"
    rm -f "$BIN_DIR/ma-veille-daemon" "$BIN_DIR/ma-veille"

    echo ""
    echo "Done. Config and DB preserved at $CONFIG_DIR"
}

cmd_logs() {
    tail -f "$LOG_ERR"
}

case "${1:-install}" in
    install)   cmd_install ;;
    uninstall) cmd_uninstall ;;
    logs)      cmd_logs ;;
    *)         usage ;;
esac
