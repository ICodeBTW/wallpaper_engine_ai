#!/bin/sh
set -eu

BIN_FILE="${HOME}/.local/bin/wallpaper-engine"
UNIT_FILE="${HOME}/.config/systemd/user/wallpaper-engine.service"
DESKTOP_FILE="${HOME}/.local/share/applications/wallpaper-engine-ui.desktop"
SESSION_FILE="${HOME}/.config/wallpaper_engine/session"
UI_DIR="${HOME}/.local/share/wallpaper_engine/ui"

if command -v systemctl >/dev/null 2>&1; then
    systemctl --user stop wallpaper-engine.service >/dev/null 2>&1 || true
    systemctl --user disable wallpaper-engine.service >/dev/null 2>&1 || true
fi

rm -f "${BIN_FILE}" "${UNIT_FILE}" "${DESKTOP_FILE}" "${SESSION_FILE}"
rm -rf "${UI_DIR}"

if command -v systemctl >/dev/null 2>&1; then
    systemctl --user daemon-reload >/dev/null 2>&1 || true
fi

echo "Removed wallpaper-engine; ~/.config/wallpaper_engine/config was left intact."