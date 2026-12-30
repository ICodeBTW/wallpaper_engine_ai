# 03: Layer-shell Background Surface daemon

**What to build:** `wallpaper-engine daemon` connects to Wayland via `smithay-client-toolkit`, `wayland-client`, and `wayland-protocols-wlr`, binds `zwlr_layer_shell_v1`, creates one **Background Surface** per `wl_output` on the background layer, sets up EGL/GL (`khronos-egl`, `wayland-egl`, `gl`) and renders the engine through the engine's OpenGL render context, handles output hotplug, and shuts down cleanly.

**Blocked by:** 01, 02

**Status:** ready-for-agent

- [x] The daemon creates one **Background Surface** per connected output, anchored to all edges on the background layer, with exclusive zone 0 and keyboard interactivity none.
- [x] The EGL/GL context plus `wl_egl_window` renders the **Wallpaper Playlist** with **Cover Fit** and **Seamless Loop**.
- [x] `wl_output` add/remove creates and destroys **Background Surfaces** dynamically.
- [x] A missing, empty, or fully unplayable **Clip Folder** leaves the surfaces mapped and transparent.
- [x] Clean shutdown destroys surfaces and exits 0; SIGTERM is handled.
- [ ] Manual verification on a live layer-shell compositor (Sway/Hyprland/KWin) confirms rendering behind icons and windows.

## Comments

- `src/daemon.rs` holds the daemon and `src/main.rs` dispatches the `wallpaper-engine daemon` subcommand (the binary is named `wallpaper-engine`).
- Each **Background Surface** is anchored to all four edges with exclusive zone 0, keyboard interactivity none, an empty input region (never captures input), an empty opaque region (per-pixel alpha), and a zero size so the compositor configures it to the available area. The configured size is scaled by the output's `scale_factor` and advertised with `wl_surface.set_buffer_scale`.
- One `Renderer` (EGL window surface, EGL context, `wl_egl_window`, engine) lives per **Background Surface**, all sharing the leaked `khronos-egl` dynamic instance and one EGL config. The GL context is requested as OpenGL 3.3 core (mpv's core-profile minimum, and the profile the `gl` crate binds); `get_proc_address` is a `extern "C"` trampoline over the dynamic EGL instance handed to the engine as its context pointer.
- Rendering is paced by the event loop itself: `EventLoop::run(Some(8 ms), ...)` calls a tick that renders at the fastest output's refresh rate (`Mode::refresh_rate`, 60 Hz fallback). `wl_surface.frame` callbacks are not used — a callback armed after a commit never fires when KWin has no new frame to paint, so the loop would stall after the first frame.
- Transparency is a presented frame, not a detached buffer: the EGL config has `EGL_ALPHA_SIZE` 8 and an unplayable **Clip Folder** clears to `(0, 0, 0, 0)` and swaps once. Detaching the buffer and swapping again deadlocks inside `eglSwapBuffers` on the NVIDIA driver, and re-attaching after a detach is a `zwlr_layer_surface_v1` protocol error on KWin ("a buffer has been attached ... prior to the first configure"). mpv writes `alpha = 1.0` for clips without an alpha channel, so playlist frames stay opaque.
- While a **Clip Folder** has no playable **Wallpaper Clip** the daemon still calls `we_engine_render_gl` each tick; that is where the engine reloads an **Engine Configuration** change. A null engine (no playable clips at start) is retried only when the config file's mtime changes, so an unchanging or missing config does not re-probe the folder every poll.
- `we_engine_is_playing` was added to the C ABI so the daemon can tell an engine that stopped playback (a reload left nothing playable) from one with frames to present. `lib.rs` tracks the flag, and `tests/playlist.rs` covers a live reload to an unplayable **Clip Folder** stopping playback and a later reload resuming it.
- Signals: `SIGTERM`/`SIGINT` install a `libc::signal` handler that only sets an `AtomicBool`; the tick sees it within 8 ms and shuts the daemon down. `calloop`'s signalfd `Signals` source was dropped after live runs showed the signal left pending and never delivered once libmpv had quit its playback core. `libc` is now a direct dependency for `signal`.
- Code review fixes: a resize or scale change while a **Background Surface** is transparent re-presents a transparent frame for the new pixel size instead of only pumping the engine. `Renderer::resize` owns the `wl_egl_window`/engine resize, the layer-surface lookup is shared by `closed`/`configure`, and retry/status config-mtime fields are named for what they track. `log_warn` and `config_mtime` are shared with `src/lib.rs`.
- Live smoke tests on KWin (Plasma 6, NVIDIA): one **Background Surface** created for the output; playlist frames presented; reload to an unplayable **Clip Folder** leaves the surface mapped and transparent; reload back to a playable folder resumes presentation; `SIGTERM` logs the shutdown and exits 0. The visual "behind icons and windows" check is left to the user.
