#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BIN_FILE="${HOME}/.local/bin/wallpaper-engine"
UNIT_FILE="${HOME}/.config/systemd/user/wallpaper-engine.service"
DESKTOP_FILE="${HOME}/.local/share/applications/wallpaper-engine-ui.desktop"
UI_DIR="${HOME}/.local/share/wallpaper_engine/ui"

fail() {
    echo "FAIL: $*" >&2
    exit 1
}

test -x "${BIN_FILE}" || fail "installed binary not found or not executable: ${BIN_FILE}"
echo "OK: installed binary ${BIN_FILE}"

test -f "${UNIT_FILE}" || fail "systemd user unit not found: ${UNIT_FILE}"
grep -qxF "ExecStart=${BIN_FILE} daemon" "${UNIT_FILE}" \
    || fail "systemd user unit does not run '${BIN_FILE} daemon'"
grep -qxF "Restart=on-failure" "${UNIT_FILE}" \
    || fail "systemd user unit is missing 'Restart=on-failure'"
echo "OK: systemd user unit ${UNIT_FILE}"

test -f "${DESKTOP_FILE}" || fail "desktop entry not found: ${DESKTOP_FILE}"
grep -qxF "Exec=${BIN_FILE} ui" "${DESKTOP_FILE}" \
    || fail "desktop entry does not run '${BIN_FILE} ui'"
echo "OK: desktop entry ${DESKTOP_FILE}"

test -f "${UI_DIR}/index.html" || fail "Engine Settings UI build not found: ${UI_DIR}/index.html"
echo "OK: Engine Settings UI ${UI_DIR}"

"${BIN_FILE}" --help >/dev/null
echo "OK: ${BIN_FILE} reports usage"

"${ROOT}/scripts/check.sh"
echo "OK: headless tests passed"