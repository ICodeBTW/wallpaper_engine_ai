#!/bin/sh
set -eu

PACKAGE_ID="org.badcannon.videowallpaper"
QML_ROOT="${HOME}/.local/share/qt6/qml"
QML_MODULE="${QML_ROOT}/org/badcannon/videowallpaper"
ENV_FILE="${HOME}/.config/plasma-workspace/env/wallpaper-engine-qml.sh"

kpackagetool6 --type Plasma/Wallpaper --show "${PACKAGE_ID}" >/dev/null
echo "OK: KPackage ${PACKAGE_ID} registered user-locally"

test -f "${QML_MODULE}/qmldir"
test -f "${QML_MODULE}/libvideowallpaperplugin.so"
test -f "${QML_MODULE}/libwallpaper_engine_ai.so"
test -f "${ENV_FILE}"
echo "OK: native QML module and env script installed"

PROBE=$(mktemp)
trap 'rm -f "${PROBE}"' EXIT
cat > "${PROBE}" <<'EOF'
import QtQuick
import org.badcannon.videowallpaper
VideoSurface {
    Component.onCompleted: console.log("OK: Qt6 resolved VideoSurface")
}
EOF
QML2_IMPORT_PATH="${QML_ROOT}" QT_QPA_PLATFORM=offscreen qml6 --quit-after 500 "${PROBE}"
