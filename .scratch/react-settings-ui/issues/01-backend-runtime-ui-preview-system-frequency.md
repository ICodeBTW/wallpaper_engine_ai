# 01: Backend for React SPA, Live Preview, System Info, and Change Frequency

**What to build:** Extend the Rust **Engine Settings UI** server and engine: runtime UI directory with embedded fallback, static asset serving, token-gated `/api/clips` plus Range-capable `/api/clips/{index}/media`, token-gated `/api/system`, the `change_frequency` **Engine Configuration** field, per-clip **Change Frequency** slots in the engine, normalized `current_clip`, and Rust tests covering these behaviours.

**Blocked by:** none

**Status:** ready-for-agent

- [ ] `UiState` carries **Engine Status**, playable **Wallpaper Clip** metadata, and measured render FPS shared between daemon and UI server.
- [ ] Engine **Engine Configuration** gains `change_frequency` whole seconds (default 3600, serde default, write validates >= 1, read defaults invalid values with warning).
- [ ] Engine probes and stores playable clip durations and schedules per-clip **Change Frequency** slots with seamless merged repeats, single-clip no-reload, wrap-around, and mid-clip cut at deadline.
- [ ] `Engine Status.current_clip` reports the active slot's **Wallpaper Clip** path rather than a merged `edl://` timeline.
- [ ] Live config reload keeps current clip on frequency-only change and restarts on playlist change.
- [ ] UI server resolves `WALLPAPER_ENGINE_UI_DIR` or `$HOME/.local/share/wallpaper_engine/ui`; missing `index.html` serves the embedded fallback with build-failure banner and `503`; startup warns; missing assets `404`.
- [ ] Static files served for `GET`/`HEAD` without token, traversal rejected, MIME types, `no-store` index, immutable hashed assets.
- [ ] Token-gated `GET /api/clips`, `GET /api/clips/{index}/media` with Range `200`/`206`/`416` restricted to probed playlist indices, and `GET /api/system` with host/session/drawback/performance.
- [ ] Rust tests updated/added for fallback/static serving, config `change_frequency`, clips/media ranges, system info, and **Change Frequency** slot cycling; existing tests pass.
- [ ] `docs/adr/0008-*`, `0009-*`, `0010-*`, `GLOSSARY.md` match the implementation.

## Comments