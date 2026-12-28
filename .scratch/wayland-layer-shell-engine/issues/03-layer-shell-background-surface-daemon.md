# 03: Layer-shell Background Surface daemon

**What to build:** `wallpaper-engine daemon` connects to Wayland via `smithay-client-toolkit`, `wayland-client`, and `wayland-protocols-wlr`, binds `zwlr_layer_shell_v1`, creates one **Background Surface** per `wl_output` on the background layer, sets up EGL/GL (`khronos-egl`, `wayland-egl`, `gl`) and renders the engine through the engine's OpenGL render context, handles output hotplug, and shuts down cleanly.

**Blocked by:** 01, 02

**Status:** ready-for-agent

- [ ] The daemon creates one **Background Surface** per connected output, anchored to all edges on the background layer, with exclusive zone 0 and keyboard interactivity none.
- [ ] The EGL/GL context plus `wl_egl_window` renders the **Wallpaper Playlist** with **Cover Fit** and **Seamless Loop**.
- [ ] `wl_output` add/remove creates and destroys **Background Surfaces** dynamically.
- [ ] A missing, empty, or fully unplayable **Clip Folder** leaves the surfaces mapped and transparent.
- [ ] Clean shutdown destroys surfaces and exits 0; SIGTERM is handled.
- [ ] Manual verification on a live layer-shell compositor (Sway/Hyprland/KWin) confirms rendering behind icons and windows.
