#!/usr/bin/env bash
# Install the autostart entry for the current user: start keepassxc-lock-monitor on desktop login
set -euo pipefail

BIN="${1:-/opt/keepassxc/keepassxc-lock-monitor}"
AUTOSTART_DIR="$HOME/.config/autostart"
DESKTOP="$AUTOSTART_DIR/keepassxc-lock-monitor.desktop"

if [[ ! -x "$BIN" ]]; then
  echo "error: not an executable file: $BIN" >&2
  echo "usage: $0 [/path/to/keepassxc-lock-monitor]" >&2
  exit 1
fi

mkdir -p "$AUTOSTART_DIR"
cat > "$DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=KeePassXC lock monitor
Comment=Lock KeePassXC databases when the UKUI screen locks
Exec=$BIN
Terminal=false
NoDisplay=true
X-GNOME-Autostart-enabled=true
EOF

chmod 644 "$DESKTOP"

echo "installed: $DESKTOP"
echo "binary:    $BIN"
echo
echo "verify after re-login:"
echo "  pgrep -af keepassxc-lock-monitor"
echo "  tail -f $(dirname "$BIN")/keepassxc-lock.log"
