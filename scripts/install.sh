#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BIN_DIR="${HOME}/.local/bin"
BIN_FILE="${BIN_DIR}/wallpaper-engine"
UNIT_DIR="${HOME}/.config/systemd/user"
UNIT_FILE="${UNIT_DIR}/wallpaper-engine.service"
APPLICATION_DIR="${HOME}/.local/share/applications"
DESKTOP_FILE="${APPLICATION_DIR}/wallpaper-engine-ui.desktop"

cargo build --release --manifest-path "${ROOT}/Cargo.toml"

mkdir -p "${BIN_DIR}" "${UNIT_DIR}" "${APPLICATION_DIR}"
install -m 755 "${ROOT}/target/release/wallpaper-engine" "${BIN_FILE}"

cat > "${UNIT_FILE}" <<EOF
[Unit]
Description=Wallpaper Engine daemon
After=graphical-session.target
PartOf=graphical-session.target

[Service]
Type=simple
ExecStart=${BIN_FILE} daemon
Restart=on-failure
RestartSec=2

[Install]
WantedBy=default.target
EOF

cat > "${DESKTOP_FILE}" <<EOF
[Desktop Entry]
Type=Application
Name=Wallpaper Engine Settings
Comment=Configure the Wallpaper Engine and view Engine Status
Exec=${BIN_FILE} ui
Icon=video-x-generic
Terminal=false
Categories=Settings;
EOF

if command -v systemctl >/dev/null 2>&1; then
    if systemctl --user daemon-reload \
        && systemctl --user enable wallpaper-engine.service \
        && systemctl --user start wallpaper-engine.service; then
        echo "Enabled and started wallpaper-engine.service"
    else
        echo "warning: could not enable and start wallpaper-engine.service; run:" >&2
        echo "  systemctl --user daemon-reload && systemctl --user enable --now wallpaper-engine.service" >&2
    fi
else
    echo "warning: systemctl not found; enable and start wallpaper-engine.service manually" >&2
fi

echo "Installed wallpaper-engine user-locally:"
echo "  ${BIN_FILE}"
echo "  ${UNIT_FILE}"
echo "  ${DESKTOP_FILE}"
echo "Configure the Engine Configuration in ~/.config/wallpaper_engine/config or with 'wallpaper-engine ui'."