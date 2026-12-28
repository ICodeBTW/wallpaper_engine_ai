#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "${ROOT}"

PATTERN='gapless|seek point|repeat point|scaling mode|zoom mode|playlist directory|media folder|settings dialog|control panel|settings file|audio off|wallpaper video|media file|root window|infinite loop'

if [ "${1:-}" = "--staged" ]; then
    files=$(git diff --cached --name-only --diff-filter=ACMR -- '*.md' 'src/*.rs' | grep -v '^GLOSSARY.md$' || true)
else
    files=$(git diff --name-only --diff-filter=ACMR HEAD -- '*.md' 'src/*.rs' | grep -v '^GLOSSARY.md$' || true)
fi

[ -z "${files}" ] && exit 0

if printf '%s\n' "${files}" | xargs grep -nEi "${PATTERN}"; then
    echo "Found avoided glossary terms in changed files (see GLOSSARY.md _Avoid_ lists)." >&2
    exit 1
fi
