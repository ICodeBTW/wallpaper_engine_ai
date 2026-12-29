# 02: React SPA frontend, scripts, and project docs

**What to build:** The `web/` React 19 + TypeScript + Vite 8 + Tailwind CSS v4 + Motion single-page app following the Cursor desktop dark aesthetic, with **Engine Configuration** parity, **Change Frequency** presets, **Live Preview** in a monitor-styled frame following the applied clip, and **System Info** panels. Add frontend build/check/install integration and update README/build/uninstall/verify docs.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] `web/` app builds via Vite 8 (Rolldown/Oxc), Tailwind v4 Oxide, React 19 TS, Motion; lockfile committed; `node_modules`/`dist` ignored.
- [ ] Cursor-style dark dashboard, local fonts, reduced-motion support, restrained animations.
- [ ] **Engine Configuration** card: Clip Folder input + inline collapsible folder browser, Fit Mode select, **Change Frequency** presets select preserving custom values, Mute switch, Save feedback.
- [ ] **Live Preview** card: monitor mockup with bezel/stand/LED, muted looping `<video>` with `object-fit: cover`, follows `current_clip` via `/api/clips` and media URL, placeholder on none/unsupported; caption shows active clip and count.
- [ ] **Engine Status** card: playable count, skipped files chips, normalized current clip path.
- [ ] **System Info** card: host, desktop/compositor, surface layer badge, drawback/neutral note, live FPS/CPU/Memory/Threads tiles polling `/api/system`.
- [ ] Vite dev server proxies `/api` to daemon port from `WALLPAPER_ENGINE_PORT` (default 8765); token read from URL.
- [ ] `scripts/build-ui.sh`, `scripts/install.sh`, `scripts/check.sh`, `scripts/uninstall.sh`, `scripts/verify.sh`, `.gitignore` updated.
- [ ] `README.md` and `docs/agents/build.md` updated for runtime React UI, UI directory, build/check workflow, new API endpoints, and **Change Frequency**.
- [ ] Full `scripts/check.sh` passes.

## Comments