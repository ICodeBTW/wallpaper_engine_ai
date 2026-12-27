Status: ready-for-agent

## Problem Statement

I want my Plasma desktop background to play my short-form video clips instead of a static image, looping seamlessly with no black frame, stall, or visible jump at the loop boundary. My session is Wayland, so X11 root-window wallpaper tools won't work. I want one monitor's background behind my icons and windows, muted by default, and no settings UI yet — just a folder of clips I can point it at.

## Solution

A Wayland-only Plasma 6 wallpaper plugin backed by a Rust engine using libmpv. A plain config file points at a **Clip Folder**; the engine builds a sorted **Wallpaper Playlist**, plays each **Wallpaper Clip** with an exact-frame **Seamless Loop**, and advances gaplessly to the next clip. The video renders on the **Desktop Layer** with strict center-crop **Cover Fit**, behind icons and windows. Audio is muted by default. Unplayable clips are skipped with a log line, and if nothing is playable the desktop stays transparent so Plasma's static wallpaper shows through. Everything installs user-locally without root.

## User Stories

1. As a Plasma desktop user, I want a video to play as my desktop background, so that my desktop feels alive.
2. As a Plasma desktop user on Wayland, I want the wallpaper to work in my Wayland session, so that I don't have to switch to X11.
3. As a Plasma desktop user, I want the video to render behind my desktop icons, so that icons stay visible and usable.
4. As a Plasma desktop user, I want the video to render behind application windows, so that it behaves like a wallpaper rather than an overlay.
5. As a user with one monitor, I want the clip to fill my monitor, so that there are no empty borders.
6. As a user with a vertical short-form clip on a wide monitor, I want strict center-crop **Cover Fit**, so that the frame fills the screen without letterboxing.
7. As a user of short-form clips, I want the last frame followed directly by the first frame, so that there is no black frame or stall at the **Loop Boundary**.
8. As a user of short-form clips, I want many consecutive loops to stay smooth, so that I don't see drift or dropped frames over time.
9. As a user, I want audio muted by default, so that looping clips don't repeatedly play sound across my desktop.
10. As a user, I want to opt into audio through config, so that I can hear a clip when I explicitly choose to.
11. As a user, I want to point the engine at a **Clip Folder**, so that I don't have to configure each file individually.
12. As a user, I want clips played in sorted order, so that the sequence is predictable.
13. As a user, I want the **Wallpaper Playlist** to cycle continuously, so that the wallpaper keeps changing without intervention.
14. As a user with a single clip in the **Clip Folder**, I want that clip to loop seamlessly forever, so that a one-clip folder behaves as a pure loop.
15. As a user, I want gapless transitions between clips, so that the desktop never flashes blank between clips.
16. As a user, I want to edit a plain text config file, so that I can change the **Clip Folder** or mute setting without a GUI.
17. As a user, I want config changes to take effect when the wallpaper reloads, so that I don't need to reboot to apply them.
18. As a user, I want corrupt or unsupported files in the **Clip Folder** to be skipped, so that one bad file doesn't stop playback.
19. As a user, I want a log line explaining why a clip was skipped, so that I can fix my folder.
20. As a user, I want an empty or missing **Clip Folder** to leave my existing static wallpaper visible, so that my desktop never goes black.
21. As a user, I want playback to continue when windows cover the desktop, so that returning to the desktop shows the clip already playing.
22. As a user, I want the wallpaper to be selectable in Plasma's wallpaper settings, so that I can switch to it through the normal desktop customization flow.
23. As a user, I want to install without `sudo`, so that I can try it without system-wide changes.
24. As a user, I want to uninstall cleanly, so that no system-wide files are left behind.
25. As a user, I want hardware decoding where available, so that video playback doesn't peg my CPU.
26. As a user with many clips, I want the engine to handle a folder of N files, so that I can drop in more clips later.
27. As a user, I want common video formats to work without transcoding, so that my short-form downloads play directly.
28. As a user, I want no separate daemon or autostart entry, so that Plasma manages the wallpaper lifecycle.
29. As a user, I want to switch back to Plasma's image wallpaper at any time, so that I'm not locked into video.
30. As a user, I want the desktop to remain interactive (icons and context menu), so that the wallpaper doesn't capture input.
31. As a user, I want the config file at a predictable location, so that I can find and edit it easily.
32. As a user, I want clear feedback when the configured **Clip Folder** doesn't exist, so that I can correct the path.
33. As a user, I want the video wallpaper to come back after logout and login, so that I don't have to re-enable it each session.
34. As a developer, I want the Rust core testable headlessly, so that loop and playlist behavior can be verified without a display.

## Implementation Decisions

- Wayland-only Plasma 6 wallpaper plugin packaged as a KPackage with a `WallpaperItem` QML root; no X11 backend (ADR-0001).
- libmpv as the playback engine via raw `extern "C"` FFI, using merged repeated playlist entries for an exact-frame **Seamless Loop** and `hwdec=auto-safe` hardware decode (ADR-0002).
- Rust `cdylib` owns libmpv lifecycle, config parsing, **Clip Folder** scanning, and **Wallpaper Playlist** ordering, exposing a C ABI for initialization, frame rendering, resize, and shutdown (ADR-0003).
- A small C++ `QQuickFramebufferObject` QML plugin registers a `VideoSurface` item; `main.qml` instantiates it inside `WallpaperItem`, anchored to fill the **Desktop Layer**.
- **Cover Fit** is implemented by sizing and centering the render surface to the clip's aspect ratio and clipping overflow; no letterboxing or stretching.
- Config lives at `~/.config/wallpaper_engine/config` as `key=value` lines (`clip_dir`, `mute`), parsed with Rust `std` only; no new crates are introduced.
- **Clip Folder** scanning sorts entries by filename, filters to supported video extensions, and skips unplayable files with a log line.
- **Wallpaper Playlist** uses libmpv playlist mode with infinite loop; a one-file folder reduces to an exact-frame **Seamless Loop** of that clip via merged repeated entries (ADR-0002).
- Audio is muted by default via libmpv's mute property, toggled by `mute=false` in config.
- Playback is continuous; no occlusion detection or pausing.
- Failure handling: when no playable clip remains, the render surface stays transparent so Plasma's configured static wallpaper shows through.
- The native QML module is installed user-locally in a Qt QML import path, and the wallpaper KPackage in `~/.local/share/plasma/wallpapers/`; no root required. Build uses CMake for the QML plugin and Cargo for the Rust core.
- No Plasma settings UI (`config.qml`) or KConfigXT schema in v1.

## Testing Decisions

- A good test asserts external behavior only — observable config, playlist, and playback outcomes — never internal struct fields or FFI call order.
- One automated seam: the Rust core's C ABI, driven with headless libmpv (`vo=null`, `ao=null`) against short-form video fixtures. Coverage: valid/missing/malformed config, sorted **Wallpaper Playlist** order, exact-frame **Seamless Loop** across many consecutive loops at the **Loop Boundary**, gapless advancement between clips, muted-by-default and opt-in audio, skipping corrupt/unsupported files, and transparent fallback for an empty or missing **Clip Folder**.
- No unit tests against internal helpers; no additional seams beyond the C ABI.
- Manual acceptance surface: the live Wayland Plasma session — plugin appears in Plasma wallpaper settings, renders behind icons and windows, **Cover Fit** on a 9:16 clip, visual smoothness at the **Loop Boundary**, and user-local install/uninstall.
- Prior art: none; the repo is a bare Rust starter, so the integration test harness will be introduced with this feature.

## Out of Scope

- X11 support, dual-session support, and non-Plasma Wayland compositors.
- Multiple monitors and per-monitor clips.
- Plasma settings UI, drag-and-drop, KConfig integration, and D-Bus or tray control.
- Blurred-fill backdrop, letterboxing, and fit modes other than strict **Cover Fit**.
- Occlusion-based pausing and battery/power-saving behavior.
- Playlists beyond a single sorted **Clip Folder**, random shuffle, and playback history.
- Per-clip audio settings and audio-sync tuning beyond libmpv defaults.
- Distribution packaging (AUR, flatpak, system-wide install).

## Further Notes

- The initial request described X11, but the live session reports Wayland (`XDG_SESSION_TYPE=wayland`, `DESKTOP_SESSION=/usr/share/wayland-sessions/plasma.desktop`); ADR-0001 records the resolution.
- Qt6 multimedia here has only the ffmpeg backend; libmpv 0.42 with its render API and `MpvQt::MpvQt` are installed. `MpvQt` is not used because Rust owns libmpv (ADR-0003).
- The Cargo cache has only 6 crates; raw FFI keeps the build offline-capable.
- Implementation assumptions to confirm during build: CMake + Cargo build, plugin ID `org.badcannon.videowallpaper`, libmpv default auto hardware decode, and Qt6 picking up `~/.local/share/qt6/qml/` as an import path (fallback: `QML2_IMPORT_PATH` or a system path).
- This sandbox cannot reach the live Wayland session bus or compositor, so final visual verification must happen on the user's desktop.
