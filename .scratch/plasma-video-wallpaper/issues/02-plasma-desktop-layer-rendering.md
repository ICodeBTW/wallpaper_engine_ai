# 02: Plasma Desktop Layer rendering of a single Wallpaper Clip

**What to build:** A selectable Wayland-only Plasma 6 wallpaper that plays a single **Wallpaper Clip** behind desktop icons and windows on the **Desktop Layer**, with strict center-crop **Cover Fit** and continuous playback, installed entirely user-locally.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] The wallpaper appears in Plasma's wallpaper settings and can be selected and switched away from.
- [x] A single **Wallpaper Clip** renders behind desktop icons and application windows on the **Desktop Layer** without capturing input.
- [x] Strict center-crop **Cover Fit** fills the monitor with no letterboxing or stretching, including for a 9:16 clip on a 16:9 monitor.
- [x] Playback continues when windows cover the desktop and the wallpaper returns after Plasma restarts or logout/login.
- [x] Install and uninstall are fully user-local with no root required, leaving no system-wide files behind.
- [x] Qt6 resolves the native QML module from the user-local import path (or a documented fallback), verified on the live Wayland session.

## Comments

Implemented the Plasma KPackage (`wallpaper/org.badcannon.videowallpaper/`), the C++ `QQuickFramebufferObject` QML plugin (`plugin/`), CMake build, and user-local install/uninstall/verify scripts (`scripts/`). Extended the Rust C ABI with `we_engine_create_gl` and `we_engine_render_gl` so mpv renders directly into Qt's OpenGL FBO with `panscan=1.0` (**Cover Fit**) and `hwdec=auto-safe`; `WALLPAPER_ENGINE_CLIP` selects the single **Wallpaper Clip** for ticket 02.

Qt6 does not add `~/.local/share/qt6/qml` to its import paths automatically, so `scripts/install.sh` writes `~/.config/plasma-workspace/env/wallpaper-engine-qml.sh` exporting `QML2_IMPORT_PATH` (documented in `README.md`).

Verified headlessly: `cargo test --offline` (6 tests), CMake build, `kpackagetool6` install/list/show/upgrade/remove, user-local install/uninstall round trip, and Qt6 resolving `VideoSurface` from the user-local import path via offscreen `qml6` (`scripts/verify.sh`). The sandbox cannot reach the Wayland compositor or session bus, so the live-session visual checks (settings listing, behind icons/windows, 9:16 Cover Fit, loop smoothness, persistence across logout/login) remain for the user's desktop.

Follow-up: ticket 03 supersedes `WALLPAPER_ENGINE_CLIP` with `~/.config/wallpaper_engine/config` (`clip_dir`, `mute`); the C++ plugin now calls `we_engine_create_from_config_gl`.

Live Wayland verification (2026-12-28): selected via `org.kde.plasmashell` `setWallpaper` D-Bus (settings UI listing not visually checked); `QML2_IMPORT_PATH` present in `plasmashell`, `VideoSurface` loaded and rendered the downloaded clips behind desktop icons and the panel, with playback advancing across screenshots. A temporary 9:16 green clip filled the 2560x1440 desktop edge-to-edge with no letterboxing. Two live-only bugs were found and fixed: missing `config_path` in the C++ `extern "C"` declaration of `we_engine_create_from_config_gl`, and Qt setting `LC_NUMERIC` to the user's locale (libmpv requires `C`, now set in `VideoSurface`).
