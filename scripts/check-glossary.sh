#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "${ROOT}"

# Glossary _Avoid_ terms that do not collide with glossary headwords or
# legitimate prose such as "desktop", "windows", "Fit Mode", or "video-x-generic".
PATTERN='\bgapless\b|\bseek points?\b|\brepeat points?\b|\bscaling modes?\b|\bzoom modes?\b|\bplaylist director(y|ies)\b|\bmedia (files?|folders?)\b|\bsettings (dialog|file)s?\b|\bcontrol panels?\b|\baudio off\b|\bvideo (files?|clips?)\b|\bwallpaper videos?\b|\broot windows?\b|\binfinite loops?\b|\bletterbox(ed|ing)?\b|\boverlay(s|ed|ing)?\b|\bqueue(s|d|ing)?\b|\brotation(s)?\b|\bvolumes?\b|\bpreferences?\b|\bGUI\b|\bdiagnostics?\b|\bhealth\b|\bstats\b|\bstretch(ed|ing|es)?\b'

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