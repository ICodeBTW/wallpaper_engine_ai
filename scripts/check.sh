#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "${ROOT}"

"${ROOT}/scripts/build-ui.sh"
npm --prefix "${ROOT}/web" run typecheck
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
"${ROOT}/scripts/check-glossary.sh" "$@"
