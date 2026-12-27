# Video Wallpaper

The moving background for a Plasma desktop, built as a Wayland-only wallpaper engine that plays a single **Wallpaper Clip** on one monitor.

## Language

**Wallpaper Clip**:
A video file used as the moving background of the **Desktop Layer**.
_Avoid_: video, media file, wallpaper video

**Desktop Layer**:
The single-monitor background area behind Plasma icons and windows where the **Wallpaper Clip** is displayed.
_Avoid_: root window, desktop, wallpaper

**Loop Boundary**:
The point at which a **Wallpaper Clip** restarts from its first frame.
_Avoid_: seek point, repeat point

**Seamless Loop**:
A **Loop Boundary** where the last frame is followed directly by the first frame, with no blank frame, stall, or visible jump.
_Avoid_: gapless playback, infinite loop

**Cover Fit**:
Scaling a **Wallpaper Clip** to fill the **Desktop Layer** completely, cropping overflow rather than letterboxing.
_Avoid_: stretch, fit, letterbox

**Clip Folder**:
The directory containing the **Wallpaper Clips** available to the engine.
_Avoid_: playlist directory, media folder

**Wallpaper Playlist**:
The ordered sequence of **Wallpaper Clips** drawn from the **Clip Folder** and played continuously on the **Desktop Layer**.
_Avoid_: queue, rotation
