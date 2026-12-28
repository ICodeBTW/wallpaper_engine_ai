#!/bin/sh
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "${ROOT}"

cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
"${ROOT}/scripts/check-glossary.sh" "$@"
