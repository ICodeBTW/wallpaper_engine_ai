# Build and test

- `cargo test` runs the headless engine tests (requires `ffmpeg` and libmpv).
- `scripts/check.sh` runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and the glossary check.
- The build fetches crates from crates.io. In sandboxed environments, allow `crates.io`, `index.crates.io`, and `static.crates.io`, and use a writable Cargo home (for example `CARGO_HOME=/tmp/cargo`, or grant write access to `~/.cargo`).
- Enable the pre-commit hook with `git config core.hooksPath .githooks`.
