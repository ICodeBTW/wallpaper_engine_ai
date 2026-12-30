Status: ready-for-agent

## Problem Statement

The video wallpaper engine is currently a Plasma 6 KPackage plugin with a C++ Qt QML rendering shim and a CMake build. It only works in Plasma, requires Qt and CMake, and is configured by hand-editing a file. I want the engine to work on any Wayland compositor that supports `zwlr_layer_shell_v1` (wlroots-based compositors and KWin/Plasma 6), with all code in Rust, and a UI that helps configure the engine and shows its live status.

## Solution

A Rust daemon (`wallpaper-engine daemon`) connects to the Wayland compositor via `smithay-client-toolkit`, creates one **Background Surface** per output on the `zwlr_layer_shell_v1` background layer, and renders the **Wallpaper Playlist** from a **Clip Folder** with libmpv (`libmpv2`/`libmpv2-sys` plus EGL/GL) using an exact-frame **Seamless Loop** and **Cover Fit**. The **Engine Configuration** stays in `~/.config/wallpaper_engine/config` (`clip_dir`, `mute`, `fit_mode`) and is reloaded live. A local web **Engine Settings UI** served on `127.0.0.1:8765` lets the user pick the **Clip Folder**, toggle **Mute**, choose **Fit Mode**, and view **Engine Status**. A `ksni` tray icon offers **Configure…** and **Quit**. The daemon runs as a systemd user service. The Plasma KPackage plugin, C++ QML shim, and CMake build are retired.

## User Stories

1. As a Wayland user on a wlroots-based compositor, I want a video wallpaper behind desktop icons and windows, so that my desktop feels alive.
2. As a Plasma 6 user, I want the same engine to work through KWin's layer-shell support, so that I do not need a Plasma-specific plugin.
3. As a user with multiple outputs, I want one **Background Surface** per output, so that every output shows the wallpaper.
4. As a user who plugs in an output, I want a **Background Surface** created for it automatically, so that hotplug just works.
5. As a user who unplugs an output, I want its **Background Surface** destroyed automatically, so that no stale surfaces remain.
6. As a user, I want the wallpaper to stay behind icons and windows and never capture input, so that my desktop remains usable.
7. As a user with a vertical short-form clip on a wide output, I want strict center-crop **Cover Fit**, so that the frame fills the screen with overflow cropped.
8. As a user of short-form clips, I want an exact-frame **Seamless Loop**, so that there is no blank frame, stall, or visible jump at the **Loop Boundary**.
9. As a user, I want audio muted by default, so that looping clips do not repeatedly play sound.
10. As a user, I want to opt into audio through the **Engine Configuration**, so that I can hear a clip when I choose to.
11. As a user, I want clips in the **Clip Folder** played in sorted filename order and cycled seamlessly, so that the sequence is predictable.
12. As a user with a single clip in the **Clip Folder**, I want that clip to loop seamlessly forever.
13. As a user, I want corrupt or unsupported files skipped with a log line, so that one bad file does not stop playback.
14. As a user, I want a missing, empty, or fully unplayable **Clip Folder** to leave the compositor's own background visible, so that my desktop never goes black.
15. As a user, I want to edit the **Engine Configuration** by hand as plain `key=value` lines, so that I can configure the engine without the **Engine Settings UI**.
16. As a user, I want config changes picked up live without restarting the daemon, so that applying a change is immediate.
17. As a user, I want a browser-based **Engine Settings UI**, so that I can configure the engine from any compositor without a native toolkit.
18. As a user, I want the **Engine Settings UI** to pick a **Clip Folder** with a text field and a directory browser, so that I do not have to type long paths.
19. As a user, I want the directory browser to list directories only, so that I cannot accidentally select a file as the **Clip Folder**.
20. As a user, I want a **Mute** toggle in the **Engine Settings UI**, so that I can change audio without editing the file.
21. As a user, I want a **Fit Mode** dropdown in the **Engine Settings UI**, so that the choice is deterministic.
22. As a user, I want the **Engine Settings UI** to show **Engine Status** (playable clip count, skipped files, current **Wallpaper Clip**), so that I can see what the engine is doing.
23. As a user, I want the **Engine Settings UI** protected by a per-session token, so that other web pages cannot read directory listings or change the **Engine Configuration**.
24. As a user, I want a tray icon with **Configure…** and **Quit**, so that I can open the UI or stop the daemon from my panel.
25. As a user, I want the tray icon to appear even when the tray host starts after the daemon, so that login ordering does not matter.
26. As a user without a tray host, I want the daemon to keep working and log that the tray is unavailable, so that playback never depends on the tray.
27. As a user, I want the daemon to start at login as a systemd user service, so that the wallpaper comes back after login.
28. As a user, I want the daemon restarted on failure, so that a crash does not leave me without a wallpaper.
29. As a user, I want to install and uninstall user-locally without root, so that no system-wide files are written.
30. As a user, I want uninstall to leave my **Engine Configuration** intact, so that reinstalling keeps my settings.
31. As a developer, I want the engine, playlist, config, and UI HTTP endpoints testable headlessly, so that behavior is verified without a display.
32. As a developer, I want no C++, CMake, or hand-written `extern "C"` bindings in the repository, so that the codebase stays pure Rust.

## Implementation Decisions

- Target every compositor implementing `zwlr_layer_shell_v1` (wlroots-based compositors and KWin/Plasma 6); GNOME/Mutter is excluded (ADR-0004).
- Retire the Plasma KPackage plugin, the C++ QML shim, and the CMake build; all repository code is Rust (ADR-0004, ADR-0007).
- Use crates from crates.io: `smithay-client-toolkit`, `wayland-client`, `wayland-protocols-wlr`, and `calloop` for the **Background Surface**; `ksni` for the tray; `tiny_http`, `serde`, and `serde_json` for the **Engine Settings UI**; `getrandom` for the session token; `libmpv2`/`libmpv2-sys` with `khronos-egl`, `wayland-egl`, and `gl` for OpenGL rendering (ADR-0007).
- Keep libmpv's merged repeated playlist entries for the exact-frame **Seamless Loop** (ADR-0002).
- The engine uses `libmpv2-sys` generated bindings for mpv lifecycle, options, commands, properties, and both render contexts (created before `mpv_initialize`); `libmpv2`'s safe `Mpv` is used for probing. The software render path remains only as the headless test seam.
- `wayland-client` uses its `system` feature to link libwayland-client so `wayland-egl` can create a `wl_egl_window` from the `wl_surface`.
- One **Background Surface** per output, all showing the same **Wallpaper Playlist**; `wl_output` add/remove creates and destroys surfaces dynamically.
- Each **Background Surface** is on the background layer, anchored to all edges, with exclusive zone 0 and keyboard interactivity none.
- When no **Wallpaper Clip** is playable, the **Background Surface** stays mapped and transparent so the compositor's own background shows through.
- **Engine Configuration** lives at `~/.config/wallpaper_engine/config` as `key=value` lines: `clip_dir`, `mute`, `fit_mode`. Parsing is tolerant: blank lines and `#` comments are ignored, malformed lines and unknown keys are logged and skipped, and unknown `fit_mode` values are logged and default to `cover`.
- The daemon polls the config file's mtime (~500 ms) and reloads the **Wallpaper Playlist**, **Mute**, and **Fit Mode** live.
- One binary `wallpaper-engine` with `daemon` and `ui` subcommands.
- The daemon serves the **Engine Settings UI** and JSON API on `127.0.0.1:8765` (`WALLPAPER_ENGINE_PORT` overrides the port). API requests require a per-session token generated at daemon start; `wallpaper-engine ui` opens the browser at the tokenized URL.
- API endpoints: `GET /` (embedded UI), `GET /api/status` (**Engine Status**), `GET /api/config`, `POST /api/config` (atomic write), `GET /api/fs?path=...` (directories only).
- **Engine Settings UI** capabilities: **Clip Folder** text field plus directory browser, **Mute** toggle, **Fit Mode** dropdown (`cover`), and **Engine Status** (playable clip count, skipped files, current **Wallpaper Clip**). No shuffle, per-clip audio, or per-output overrides.
- Tray icon via `ksni` (blocking feature) with a theme icon name; left-click opens the **Engine Settings UI**; right-click menu has **Configure…** and **Quit**; best-effort with `assume_sni_available(true)` so the icon appears when the watcher starts later.
- Lifecycle: systemd user service `wallpaper-engine.service` with `Restart=on-failure`; compositor `exec-once` documented as an alternative.
- Install: `scripts/install.sh` builds with Cargo, installs `~/.local/bin/wallpaper-engine`, the systemd user unit, and `~/.local/share/applications/wallpaper-engine-ui.desktop`; `uninstall.sh` removes those and leaves the config intact.
- The existing `we_engine_*` C ABI remains as the headless test seam.

## Testing Decisions

- A good test asserts external behavior only — observable config, playlist, playback, and HTTP outcomes — never internal struct fields or FFI call order.
- Headless C ABI seam: existing `tests/seamless_loop.rs` and `tests/playlist.rs` continue to cover **Seamless Loop**, sorted **Wallpaper Playlist**, **Mute**, corrupt/unsupported skipping, transparent fallback, malformed config, and reload; extend them for `fit_mode` parsing and live mtime reload.
- HTTP seam: spawn the settings server on an ephemeral port and exercise `GET /api/status`, `GET /api/config`, `POST /api/config`, `GET /api/fs?path=...`, and token enforcement with `std::net::TcpStream`.
- Manual acceptance surface: a live layer-shell compositor (Sway/Hyprland/KWin) for **Background Surface** rendering behind icons/windows, **Cover Fit**, **Seamless Loop**, output hotplug, and transparent fallback; a live tray host (Plasma or waybar) for the tray icon and menu.
- No unit tests against internal helpers; no additional seams beyond the C ABI and HTTP.

## Out of Scope

- GNOME/Mutter support.
- X11 support.
- Per-output configuration and per-output clips.
- Shuffle, playback history, and per-clip audio.
- Fit modes other than **Cover Fit**.
- Native GTK4/Qt settings UI.
- Occlusion-based pausing and battery/power-saving behavior.
- Distribution packaging (AUR, flatpak, system-wide install).
- Multiple simultaneous daemon instances per session.

## Further Notes

- This feature supersedes `.scratch/plasma-video-wallpaper/` (the Plasma KPackage plugin, C++ QML shim, and CMake build).
- `smithay-client-toolkit` is used with `default-features = false, features = ["calloop"]` to avoid the `xkbcommon` dependency.
- `libmpv2::Mpv` always calls `mpv_initialize` before a render context can be created, which caused repeated frames at the **Loop Boundary**; the engine therefore uses `libmpv2-sys` generated bindings for both render paths and creates the render context before `mpv_initialize`.
- `ksni`'s `assume_sni_available(true)` covers a tray host that starts after the daemon.
- libmpv requires `LC_NUMERIC` to be `C`; pure Rust does not change the locale, so no `setlocale` call is needed.
- The build now fetches crates from crates.io and is no longer offline.
- This sandbox cannot reach the live Wayland compositor or session bus, so final visual and tray verification must happen on the user's desktop.
- A later **Selected Clip** feature adds optional `clip=<filename>` to the **Engine Configuration** so one **Wallpaper Clip** from the **Clip Folder** can play instead of the whole folder; see `.scratch/selected-clip/spec.md`.
