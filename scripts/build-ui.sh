#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

if [ ! -d "${ROOT}/web/node_modules" ]; then
    npm --prefix "${ROOT}/web" ci
fi
npm --prefix "${ROOT}/web" run build