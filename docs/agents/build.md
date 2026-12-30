# Build and test

- `cargo test` runs the headless engine tests (requires `ffmpeg` and libmpv). It does not need Node.
- The **Engine Settings UI** lives in `web/` (React + TypeScript + Vite 8 + Tailwind CSS v4 + Motion). Build it with `scripts/build-ui.sh` (`npm --prefix web ci` when `node_modules` is missing, then `npm --prefix web run build`); it outputs `web/dist/`, which `scripts/install.sh` copies to `~/.local/share/wallpaper_engine/ui/`.
- `npm --prefix web run typecheck` typechecks the frontend; `npm --prefix web run dev` starts Vite with `/api` proxied to `127.0.0.1:${WALLPAPER_ENGINE_PORT:-8765}`; open the dev URL with `?token=<session token>`.
- `scripts/check.sh` builds the UI, runs the frontend typecheck, then runs `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and the glossary check.
- The build fetches crates from crates.io and frontend packages from the npm registry. In sandboxed environments, allow `crates.io`, `index.crates.io`, `static.crates.io`, and `registry.npmjs.org`, and use a writable Cargo home (for example `CARGO_HOME=/tmp/cargo`, or grant write access to `~/.cargo`).
- Enable the pre-commit hook with `git config core.hooksPath .githooks`.
