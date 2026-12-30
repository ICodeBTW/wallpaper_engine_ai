# 02: React SPA frontend, scripts, and project docs

**What to build:** The `web/` React 19 + TypeScript + Vite 8 + Tailwind CSS v4 + Motion single-page app following the Cursor desktop dark aesthetic, with **Engine Configuration** parity, **Change Frequency** presets, **Live Preview** in a monitor-styled frame following the applied clip, and **System Info** panels. Add frontend build/check/install integration and update README/build/uninstall/verify docs.

**Blocked by:** 01

**Status:** ready-for-agent

- [x] `web/` app builds via Vite 8 (Rolldown/Oxc), Tailwind v4 Oxide, React 19 TS, Motion; lockfile committed; `node_modules`/`dist` ignored.
- [x] Cursor-style dark dashboard, local fonts, reduced-motion support, restrained animations.
- [x] **Engine Configuration** card: Clip Folder input + inline collapsible folder browser, **Selected Clip** dropdown backed by `/api/clip-folder`, Fit Mode select, **Change Frequency** presets select preserving custom values, Mute switch, Save feedback.
- [x] **Live Preview** card: monitor mockup with bezel/stand/LED, muted looping `<video>` with `object-fit: cover`, follows `current_clip` via `/api/clips` and media URL, placeholder on none/unsupported; caption shows active clip and count.
- [x] **Engine Status** card: playable count, skipped files chips, normalized current clip path.
- [x] **System Info** card: host, desktop/compositor, surface layer badge, drawback/neutral note, live FPS/CPU/Memory/Threads tiles polling `/api/system`.
- [x] Vite dev server proxies `/api` to daemon port from `WALLPAPER_ENGINE_PORT` (default 8765); token read from URL.
- [x] `scripts/build-ui.sh`, `scripts/install.sh`, `scripts/check.sh`, `scripts/uninstall.sh`, `scripts/verify.sh`, `.gitignore` updated.
- [x] `README.md` and `docs/agents/build.md` updated for runtime React UI, UI directory, build/check workflow, new API endpoints, and **Change Frequency**.
- [x] Full `scripts/check.sh` passes.

## Comments
- Implemented `web/` React 19 + TypeScript + Vite 8 + Tailwind CSS v4 + Motion SPA with Cursor-style dark dashboard, inline folder browser, monitor-styled Live Preview, Engine Status, and System Info.
- Added `scripts/build-ui.sh`, updated install/check/uninstall/verify scripts, `.gitignore`, `README.md`, and `docs/agents/build.md`.
- Verified with `./scripts/check.sh`: UI build, TypeScript typecheck, cargo fmt/clippy, 28 tests (playlist 13, seamless_loop 6, settings_ui 9), and glossary check pass.
- Code review findings fixed: README/ADR warning wording aligned, README manual checklist includes Change Frequency, shared UI primitives and glyphs, shared clip lookup/tokenized URL helpers, typed Fit Mode, split App into Configuration/Preview/Status/System cards, removed unused theme tokens and npm preview script, and reduced-motion disables press scale.
- Later **Selected Clip** addition: the **Engine Configuration** card gained a **Selected Clip** dropdown and the fallback UI gained a matching field; see `.scratch/selected-clip/`.
