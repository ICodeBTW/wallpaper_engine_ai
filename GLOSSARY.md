# Video Wallpaper

The moving background for a Wayland desktop, built as a compositor-agnostic wallpaper engine that plays a **Wallpaper Playlist** of **Wallpaper Clips** on the **Desktop Layer**.

## Language

**Wallpaper Clip**:
A video file used as the moving background of the **Desktop Layer**.
_Avoid_: video, media file, wallpaper video

**Desktop Layer**:
The background area behind desktop icons and windows on a Wayland compositor where the **Wallpaper Clip** is displayed.
_Avoid_: root window, desktop, wallpaper

**Background Surface**:
The `zwlr_layer_shell_v1` surface that presents the **Desktop Layer** on one output.
_Avoid_: window, overlay, root window

**Loop Boundary**:
The point at which a **Wallpaper Clip** restarts from its first frame.
_Avoid_: seek point, repeat point

**Seamless Loop**:
A **Loop Boundary** where the last frame is followed directly by the first frame, with no blank frame, stall, or visible jump.
_Avoid_: gapless playback, infinite loop

**Fit Mode**:
A rule for scaling a **Wallpaper Clip** into the **Desktop Layer**; **Cover Fit** is the only **Fit Mode** in v1.
_Avoid_: scaling mode, zoom mode

**Cover Fit**:
Scaling a **Wallpaper Clip** to fill the **Desktop Layer** completely, cropping overflow rather than letterboxing.
_Avoid_: stretch, fit, letterbox

**Clip Folder**:
The directory containing the **Wallpaper Clips** available to the engine.
_Avoid_: playlist directory, media folder

**Wallpaper Playlist**:
The ordered sequence of **Wallpaper Clips** drawn from the **Clip Folder** and played continuously on the **Desktop Layer**.
_Avoid_: queue, rotation

**Selected Clip**:
A single **Wallpaper Clip** chosen from the **Clip Folder** to play instead of the whole **Clip Folder**.
_Avoid_: chosen video, picked file, single clip mode

**Mute**:
Whether the **Wallpaper Clip** audio is silenced; muted by default.
_Avoid_: volume, audio off

**Engine Configuration**:
The persisted settings the engine reads: **Clip Folder**, **Selected Clip**, **Mute**, **Fit Mode**, and **Change Frequency**.
_Avoid_: settings file, preferences

**Change Frequency**:
How long each **Wallpaper Clip** occupies its slot on the **Desktop Layer** before the **Wallpaper Playlist** advances to the next clip.
_Avoid_: rotation interval, timer, clip duration

**Engine Settings UI**:
The user-facing interface for editing the **Engine Configuration** and viewing **Engine Status**, the **Live Preview**, and **System Info**.
_Avoid_: settings dialog, control panel, GUI

**Engine Status**:
The live state shown in the **Engine Settings UI**: playable clip count, skipped files, and the current **Wallpaper Clip**.
_Avoid_: diagnostics, health, stats

**Live Preview**:
A small monitor-framed playback in the **Engine Settings UI** showing the **Wallpaper Clip** currently applied to the **Desktop Layer**; it advances when the applied clip changes.
_Avoid_: video player, thumbnail

**System Info**:
The host operating system, desktop environment/compositor, **Desktop Layer** compatibility note, and live engine performance shown in the **Engine Settings UI**.
_Avoid_: diagnostics, health, stats, system monitor
