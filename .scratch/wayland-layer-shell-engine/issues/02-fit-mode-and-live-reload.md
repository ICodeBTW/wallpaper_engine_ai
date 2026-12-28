# 02: Engine Configuration `fit_mode` and live reload

**What to build:** Extend **Engine Configuration** parsing with `fit_mode` (`cover` default; unknown values logged and defaulted to `cover`), keep tolerant `key=value` parsing, and add mtime polling (~500 ms) so a running engine reloads config changes live without a restart.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] `fit_mode=cover` is accepted; a missing value defaults to `cover`; an unknown value logs a warning and defaults to `cover`.
- [ ] Unknown keys and malformed lines are still logged and skipped.
- [ ] The engine detects config mtime changes within ~500 ms and reloads the **Wallpaper Playlist**, **Mute**, and **Fit Mode**.
- [ ] Headless tests cover `fit_mode` parsing and live reload.
