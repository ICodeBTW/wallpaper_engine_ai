# 03: Config-driven Clip Folder and sorted Wallpaper Playlist

**What to build:** A plain config file points the engine at a **Clip Folder**; the engine builds a sorted **Wallpaper Playlist** that cycles gaplessly, skips bad clips with a log line, defaults to muted audio, and falls back transparently when nothing is playable.

**Blocked by:** 02

**Status:** ready-for-agent

- [x] `~/.config/wallpaper_engine/config` supports `clip_dir` and `mute`, parsed with Rust `std` only, and reloading the wallpaper picks up changes.
- [x] **Wallpaper Clips** in the **Clip Folder** play in sorted filename order and cycle continuously with gapless transitions between clips.
- [x] A one-file **Clip Folder** reduces to an exact-frame **Seamless Loop** of that clip.
- [x] Audio is muted by default and enabled only when `mute=false` is configured.
- [x] Corrupt or unsupported files are skipped with a log line explaining why, and playback continues with the next clip.
- [x] A missing, empty, or fully unplayable **Clip Folder** leaves the render surface transparent so Plasma's configured static wallpaper shows through, with clear feedback in the log.
- [x] Behavior is verified through the headless C ABI seam with config, corrupt-file, empty-folder, and mute fixtures, plus a live-session config reload check.

## Comments

Added `we_engine_create_from_config` / `we_engine_create_from_config_gl` to the C ABI (accepting an optional config path, defaulting to `~/.config/wallpaper_engine/config`), Rust `std`-only `key=value` parsing (`clip_dir`, `mute`), sorted **Clip Folder** scanning with extension filtering, and a separate `vo=null` probe context that skips corrupt clips with a log line. The **Wallpaper Playlist** uses merged repeated cycles (`merge-files=yes`, `loop-playlist=inf`) so transitions — including the last clip back to the first — stay gapless without a seek; a one-file folder reduces to 1000 merged repeats for an exact-frame **Seamless Loop**. `plugin/videowallpaperplugin.cpp` now calls `we_engine_create_from_config_gl`, retiring `WALLPAPER_ENGINE_CLIP`.

Verified headlessly via `cargo test --offline` (13 tests across `tests/seamless_loop.rs` and `tests/playlist.rs`): sorted cycling with gapless transitions, single-clip seamless looping, mute default/opt-in, corrupt/unsupported skipping, missing/empty/unplayable transparent fallback, malformed config tolerance, and config reload.

Live Wayland verification (2026-12-28): `clip_dir=~/Downloads` loaded the three downloaded clips, logged skip lines for non-video files, and rendered behind icons/windows; switching `clip_dir` to a temporary single-clip folder and restarting `plasmashell` picked up the new config without logout. Config restored to `~/Downloads`, `mute=true`.
