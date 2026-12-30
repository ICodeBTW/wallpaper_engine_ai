# 01: Selected Clip playback, config, API, and picker

**What to build:** Add optional `clip=<filename>` to the **Engine Configuration** so a single **Wallpaper Clip** from the **Clip Folder** can play instead of the whole folder, with transparent fallback for an unusable selection, live reload, config API round-trip, token-gated candidate listing, and a **Selected Clip** picker in the React and fallback **Engine Settings UI**.

**Blocked by:** none

**Status:** ready-for-agent

- [x] `clip` parses from `~/.config/wallpaper_engine/config`; absent or empty plays the whole **Clip Folder**; non-empty restricts the resolved clip list to that exact filename in the **Clip Folder**.
- [x] A missing, unsupported, or corrupt **Selected Clip** leaves the **Background Surface** transparent, logs why, and reports the file in **Engine Status** skipped files instead of falling back to the whole **Clip Folder**.
- [x] A valid **Selected Clip** loops seamlessly as a single-clip **Wallpaper Playlist** and ignores **Change Frequency**.
- [x] Changing or clearing `clip` reloads live without a restart; other config edits preserve `clip`.
- [x] `EngineConfiguration` carries `clip` through `GET /api/config` and `POST /api/config`, validates it as a single line, writes `clip=<filename>\n` only when non-empty, and keeps existing config atomic-write behavior.
- [x] Token-gated `GET /api/clip-folder?path=...` returns sorted candidate **Wallpaper Clip** filenames for the picker, defaulting to the configured **Clip Folder**.
- [x] React **Engine Configuration** card has a **Selected Clip** select (All clips + candidates + preserving a missing selection); fallback embedded UI has a **Selected Clip** field; both send `clip` when saving.
- [x] `GLOSSARY.md`, `README.md`, and plan docs note **Selected Clip**, `clip`, and the picker/API; no ADR needed.
- [x] `scripts/check.sh` passes with new engine and HTTP tests.

## Comments

Implemented on the integration codebase (`origin/master`):

- `src/lib.rs`: `Config.clip` and `EngineConfiguration.clip`, config load/write validation, `clip_folder_candidates`, and **Selected Clip** filtering in `clips_from_config` with skipped-file reporting for an unusable selection.
- `src/ui/http.rs`: `GET /api/clip-folder?path=...` (token-gated) using the shared **Clip Folder** scanner without probing.
- `web/src/App.tsx`, `web/src/api.ts`, `web/src/components/ConfigurationCard.tsx`: **Selected Clip** state, debounced candidate loading from `/api/clip-folder`, and the select control in **Engine Configuration**.
- `src/ui/embedded_ui.rs`: **Selected Clip** field in the fallback UI and config save body.
- `tests/playlist.rs`: `selected_clip_plays_only_that_clip`, `empty_selection_plays_whole_clip_folder`, `unusable_selected_clip_falls_back_transparently`, `live_reload_switches_selected_clip_and_clears_it`.
- `tests/settings_ui.rs`: extended config round-trip with `clip` and multi-line rejection; added `api_clip_folder_lists_candidate_clips`.
- `GLOSSARY.md` adds **Selected Clip**; `README.md` documents `clip`, live reload, the picker, and `GET /api/clip-folder`.

Verified with `./scripts/check.sh` (frontend build/typecheck, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, 34 tests: playlist 17, seamless_loop 6, settings_ui 11, and glossary check), then `./scripts/install.sh` and `systemctl --user restart wallpaper-engine.service`. The restarted daemon's `/api/config` returned `"clip":null` and `/api/clip-folder` listed the configured **Clip Folder** candidates.
