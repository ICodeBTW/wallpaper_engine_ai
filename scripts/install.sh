#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
PREFIX="${HOME}/.local"
ENV_DIR="${HOME}/.config/plasma-workspace/env"
ENV_FILE="${ENV_DIR}/wallpaper-engine-qml.sh"
PACKAGE_ID="org.badcannon.videowallpaper"

cargo build --release --offline --manifest-path "${ROOT}/Cargo.toml"
cmake -S "${ROOT}" -B "${ROOT}/build" \
    -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="${PREFIX}" \
    -DWALLPAPER_ENGINE_LIB="${ROOT}/target/release/libwallpaper_engine_ai.so"
cmake --build "${ROOT}/build"
cmake --install "${ROOT}/build"

if kpackagetool6 --type Plasma/Wallpaper --show "${PACKAGE_ID}" >/dev/null 2>&1; then
    kpackagetool6 --type Plasma/Wallpaper --upgrade "${ROOT}/wallpaper/${PACKAGE_ID}"
else
    kpackagetool6 --type Plasma/Wallpaper --install "${ROOT}/wallpaper/${PACKAGE_ID}"
fi

# Qt6 does not add ~/.local/share/qt6/qml to QML2_IMPORT_PATH automatically.
# Plasma sources ~/.config/plasma-workspace/env/*.sh at session startup.
mkdir -p "${ENV_DIR}"
cat > "${ENV_FILE}" <<'EOF'
# User-local QML import path for org.badcannon.videowallpaper.
case ":${QML2_IMPORT_PATH:-}:" in
    *":${HOME}/.local/share/qt6/qml:"*) ;;
    *) export QML2_IMPORT_PATH="${HOME}/.local/share/qt6/qml${QML2_IMPORT_PATH:+:${QML2_IMPORT_PATH}}" ;;
esac
EOF

echo "Installed ${PACKAGE_ID} user-locally under ${PREFIX}."
echo "Create ~/.config/wallpaper_engine/config with clip_dir=<folder>, then log out and in."
