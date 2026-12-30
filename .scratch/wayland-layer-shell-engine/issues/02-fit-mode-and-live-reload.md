# 02: Engine Configuration `fit_mode` and live reload

**What to build:** Extend **Engine Configuration** parsing with `fit_mode` (`cover` default; unknown values logged and defaulted to `cover`), keep tolerant `key=value` parsing, and add mtime polling (~500 ms) so a running engine reloads config changes live without a restart.

**Blocked by:** 01

**Status:** ready-for-agent

- [x] `fit_mode=cover` is accepted; a missing value defaults to `cover`; an unknown value logs a warning and defaults to `cover`.
- [x] Unknown keys and malformed lines are still logged and skipped.
- [x] The engine detects config mtime changes within ~500 ms and reloads the **Wallpaper Playlist**, **Mute**, and **Fit Mode**.
- [x] Headless tests cover `fit_mode` parsing and live reload.

## Comments

- `load_config` parses `fit_mode`: `cover` becomes `FitMode::Cover`, which maps to mpv `panscan=1.0` (**Cover Fit**); an unknown (or empty) value logs a warning and falls back to `cover`, and a missing value silently defaults to `cover`.
- `EngineSpec` snapshots the config path, mtime (read before the contents, so a write landing mid-load is caught by the next poll), resolved **Wallpaper Clip** list, **Mute**, and **Fit Mode**. All four `we_engine_create*` entry points build one and hand it to the shared `create_engine`.
- `Engine::reload_config_if_changed` runs at the top of `we_engine_render` and `we_engine_render_gl`, gated by `CONFIG_POLL_INTERVAL` (500 ms). On an mtime change it reloads the config and applies:
  - **Mute** via `mpv_set_property_string("mute")`. GL engines keep mpv's default audio output and rely on the `mute` property, so a muted → unmuted live reload is audible; only headless software engines use `ao=null`.
  - **Fit Mode** via `panscan` (no-op until a mode other than `cover` exists, since `cover` → `cover` is not a change).
  - **Wallpaper Playlist** only when the resolved **Wallpaper Clip** list changed: a rebuild re-probes the **Clip Folder** and re-issues the 1000 merged repeats (~1.2 s measured headless), which would otherwise stall a **Mute**-only edit.
  - **Engine Status** from the latest scan/probe on every reload, even when the resolved **Wallpaper Clip** list is unchanged, so a fixed corrupt file or a newly added unsupported file updates `playable_clip_count` and `skipped_files` without rebuilding the **Wallpaper Playlist**.
- A config that disappears keeps the running **Engine Configuration**; one that reappears reloads normally. If a reload leaves no playable **Wallpaper Clips**, playback stops and the surface stays transparent.
- `scan_clip_folder` ignores subdirectories in the **Clip Folder** instead of listing them in `skipped_files`; unsupported and corrupt files remain reported.
- Probing waits for mpv's `path` property to match the candidate **Wallpaper Clip** before accepting `video-params` dimensions, so stale dimensions from a previous probe clip cannot make a corrupt file look playable.
- Tests in `tests/playlist.rs`: `fit_mode_accepts_cover_and_defaults_to_cover_for_missing_or_unknown_values` (white 36x64 clip in a 64x36 surface — **Cover Fit** fills the left edge), `live_reload_applies_config_changes_without_restart` (rewrites the same config file under a running engine, expects **Mute** to flip within the poll interval and the new **Clip Folder** to play), `engine_status_ignores_subdirectories_and_reports_unsupported_files`, and `live_reload_refreshes_engine_status_without_rebuilding_the_playlist`.
