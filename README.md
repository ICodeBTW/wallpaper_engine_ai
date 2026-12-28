# Video Wallpaper

Wayland-only Plasma 6 wallpaper plugin that plays **Wallpaper Clips** from a **Clip Folder** on the **Desktop Layer** with strict center-crop **Cover Fit** and an exact-frame **Seamless Loop**. Everything installs user-locally without root.

## Install

```sh
./scripts/install.sh
```

This builds the Rust `cdylib` (`cargo build --release --offline`) and the Qt6 C++ QML plugin (CMake), then installs:

- `~/.local/share/plasma/wallpapers/org.badcannon.videowallpaper/` — the Plasma KPackage (`metadata.json`, `contents/ui/main.qml`).
- `~/.local/share/qt6/qml/org/badcannon/videowallpaper/` — `libvideowallpaperplugin.so`, `libwallpaper_engine_ai.so`, and `qmldir`.
- `~/.config/plasma-workspace/env/wallpaper-engine-qml.sh` — exports `QML2_IMPORT_PATH` for the user-local QML module.

Qt6 does **not** add `~/.local/share/qt6/qml` to its QML import paths automatically. Plasma sources `~/.config/plasma-workspace/env/*.sh` at session startup, so the env script is the user-local fallback; alternatively export `QML2_IMPORT_PATH=$HOME/.local/share/qt6/qml` in your shell/session environment.

`VideoSurface` uses `QQuickFramebufferObject`, which requires Qt Quick's OpenGL backend. If your session runs Qt Quick on Vulkan or the software backend, add `export QSG_RHI_BACKEND=opengl` to the same env script.

## Configure

Create `~/.config/wallpaper_engine/config` as plain `key=value` lines:

```ini
clip_dir=~/Videos/clips
mute=false
fit_mode=cover
```

- `clip_dir` (required): path to the **Clip Folder**. Leading `~/` expands to `$HOME`; otherwise use an absolute path.
- `mute` (optional, default `true`): set to `false` to opt into audio.
- `fit_mode` (optional, default `cover`): the **Fit Mode**. `cover` is **Cover Fit** — the **Wallpaper Clip** fills the **Desktop Layer** completely and overflow is cropped. An unknown value is logged and falls back to `cover`.

Blank lines and `#` comments are ignored; malformed lines are logged and skipped. Common video extensions are accepted (`.mp4`, `.mkv`, `.webm`, `.mov`, `.avi`, `.m4v`, and others). **Wallpaper Clips** play in sorted filename order and cycle continuously with seamless transitions; a one-file **Clip Folder** loops that clip seamlessly forever. Corrupt or unsupported files are skipped with a log line. If the config, `clip_dir`, or all clips are missing or unplayable, the render surface stays transparent so Plasma's static wallpaper shows through.

Log lines go to stderr (`journalctl --user -u plasma-plasmashell.service`). A running engine polls the **Engine Configuration** about every 500 ms and applies **Clip Folder**, **Mute**, and **Fit Mode** changes live without a restart; re-selecting the wallpaper (or restarting `plasmashell` with the env vars set) picks up changes too.

Log out and back in once after install so Plasma picks up `QML2_IMPORT_PATH`, then select **Video Wallpaper** in Plasma's Desktop Wallpaper settings.

## Verify

```sh
./scripts/verify.sh
```

On the live Wayland session, also confirm: **Video Wallpaper** appears in Plasma wallpaper settings and can be switched away from; a 9:16 clip fills a 16:9 monitor without letterboxing; playback continues under windows and after logout/login; live config reload takes effect (edit **Mute** or **Fit Mode** while the wallpaper is running); and the loop boundary has no blank frame or jump.

## Uninstall

```sh
./scripts/uninstall.sh
```

Removes the KPackage, the user-local QML module, and the `QML2_IMPORT_PATH` env script. Your `~/.config/wallpaper_engine/config` is left intact. No system-wide files are written. Switch Plasma back to another wallpaper first if desired.
