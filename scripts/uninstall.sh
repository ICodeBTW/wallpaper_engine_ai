#!/bin/sh
set -eu

PREFIX="${HOME}/.local"
QML_DIR="${PREFIX}/share/qt6/qml/org/badcannon/videowallpaper"
ENV_FILE="${HOME}/.config/plasma-workspace/env/wallpaper-engine-qml.sh"
PACKAGE_ID="org.badcannon.videowallpaper"

if kpackagetool6 --type Plasma/Wallpaper --show "${PACKAGE_ID}" >/dev/null 2>&1; then
    kpackagetool6 --type Plasma/Wallpaper --remove "${PACKAGE_ID}"
fi
rm -rf "${QML_DIR}"
rmdir "${PREFIX}/share/qt6/qml/org/badcannon" 2>/dev/null || true
rmdir "${PREFIX}/share/qt6/qml/org" 2>/dev/null || true
rm -f "${ENV_FILE}"

echo "Removed ${PACKAGE_ID} from ${PREFIX}."
