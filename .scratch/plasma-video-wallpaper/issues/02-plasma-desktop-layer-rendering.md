# 02: Plasma Desktop Layer rendering of a single Wallpaper Clip

**What to build:** A selectable Wayland-only Plasma 6 wallpaper that plays a single **Wallpaper Clip** behind desktop icons and windows on the **Desktop Layer**, with strict center-crop **Cover Fit** and continuous playback, installed entirely user-locally.

**Blocked by:** 01

**Status:** ready-for-agent

- [ ] The wallpaper appears in Plasma's wallpaper settings and can be selected and switched away from.
- [ ] A single **Wallpaper Clip** renders behind desktop icons and application windows on the **Desktop Layer** without capturing input.
- [ ] Strict center-crop **Cover Fit** fills the monitor with no letterboxing or stretching, including for a 9:16 clip on a 16:9 monitor.
- [ ] Playback continues when windows cover the desktop and the wallpaper returns after Plasma restarts or logout/login.
- [ ] Install and uninstall are fully user-local with no root required, leaving no system-wide files behind.
- [ ] Qt6 resolves the native QML module from the user-local import path (or a documented fallback), verified on the live Wayland session.
