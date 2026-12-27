# 03: Config-driven Clip Folder and sorted Wallpaper Playlist

**What to build:** A plain config file points the engine at a **Clip Folder**; the engine builds a sorted **Wallpaper Playlist** that cycles gaplessly, skips bad clips with a log line, defaults to muted audio, and falls back transparently when nothing is playable.

**Blocked by:** 02

**Status:** ready-for-agent

- [ ] `~/.config/wallpaper_engine/config` supports `clip_dir` and `mute`, parsed with Rust `std` only, and reloading the wallpaper picks up changes.
- [ ] **Wallpaper Clips** in the **Clip Folder** play in sorted filename order and cycle continuously with gapless transitions between clips.
- [ ] A one-file **Clip Folder** reduces to an exact-frame **Seamless Loop** of that clip.
- [ ] Audio is muted by default and enabled only when `mute=false` is configured.
- [ ] Corrupt or unsupported files are skipped with a log line explaining why, and playback continues with the next clip.
- [ ] A missing, empty, or fully unplayable **Clip Folder** leaves the render surface transparent so Plasma's configured static wallpaper shows through, with clear feedback in the log.
- [ ] Behavior is verified through the headless C ABI seam with config, corrupt-file, empty-folder, and mute fixtures, plus a live-session config reload check.
