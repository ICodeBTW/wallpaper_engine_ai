# Wallpaper Engine

A pure-Rust Wayland wallpaper engine that plays a **Wallpaper Playlist** of **Wallpaper Clips** from a **Clip Folder** on the **Desktop Layer** with strict center-crop **Cover Fit** and an exact-frame **Seamless Loop**. Everything installs user-locally without root.

## Compositor support

The engine works on any Wayland compositor that implements `zwlr_layer_shell_v1`:

- KWin / Plasma 6
- wlroots-based compositors such as Sway, Hyprland, river, and Wayfire

GNOME/Mutter is not supported because it does not implement layer shell.

The daemon creates one **Background Surface** per output on the background layer (anchored to all edges, exclusive zone 0, no keyboard or pointer input) and creates or destroys **Background Surfaces** as outputs are added or removed. If no **Wallpaper Clip** is playable, the **Background Surface** stays mapped and transparent so the compositor's own background shows through.

## Requirements

- Rust toolchain (`cargo`) to build from source.
- A Wayland session whose compositor supports layer shell.
- Runtime libraries: libmpv 2, EGL/OpenGL, and libwayland-client (the `wayland-client` crate links the system library for `wl_egl_window`).
- A running systemd user manager (`systemctl --user`) for the service, or use the compositor `exec-once` alternative below.
- `ffmpeg` and libmpv for the headless tests.

No Qt, CMake, or Plasma KPackage plugin is used.

## Install

```sh
./scripts/install.sh
```

The script builds `wallpaper-engine` with Cargo (`cargo build --release`) and installs:

- `~/.local/bin/wallpaper-engine` — the binary with `daemon` and `ui` subcommands.
- `~/.config/systemd/user/wallpaper-engine.service` — the user service (`ExecStart=... daemon`, `Restart=on-failure`).
- `~/.local/share/applications/wallpaper-engine-ui.desktop` — the **Engine Settings UI** launcher (`Exec=... ui`).

It then runs `systemctl --user daemon-reload`, enables `wallpaper-engine.service`, and starts it. No root or system-wide files are written. The paths above use `~` for brevity; the unit and desktop entry contain your actual `$HOME` paths.

The service is enabled with `WantedBy=default.target` so it starts at login; `After=graphical-session.target` orders it after the session target when the compositor starts one. Check it with:

```sh
systemctl --user status wallpaper-engine.service
journalctl --user -u wallpaper-engine.service -f
```

Log lines go to stderr, so they are in the user journal. If the daemon cannot reach the compositor, make sure `WAYLAND_DISPLAY` and `XDG_RUNTIME_DIR` are in the systemd user manager environment (for example `systemctl --user import-environment WAYLAND_DISPLAY XDG_RUNTIME_DIR`), or use the `exec-once` alternative.

### Compositor `exec-once` alternative

Instead of the systemd user service, start the daemon from your compositor configuration. Use one or the other, not both, because two daemons in one session are not supported.

Sway:

```
exec ~/.local/bin/wallpaper-engine daemon
```

Hyprland:

```
exec-once = ~/.local/bin/wallpaper-engine daemon
```

If you use `exec-once`, disable the user service first with `systemctl --user disable --now wallpaper-engine.service`. The desktop entry still opens the **Engine Settings UI** for the running daemon.

## Configure

The **Engine Configuration** lives at `~/.config/wallpaper_engine/config` as plain `key=value` lines:

```ini
clip_dir=~/Videos/clips
mute=true
fit_mode=cover
```

- `clip_dir` (required for playback): path to the **Clip Folder**. A leading `~/` expands to `$HOME`; otherwise use an absolute path.
- `mute` (optional, default `true`): set to `false` to opt into clip audio.
- `fit_mode` (optional, default `cover`): the **Fit Mode**. `cover` is **Cover Fit** — the **Wallpaper Clip** fills the **Desktop Layer** completely and overflow is cropped rather than leaving empty bars. An unknown value is logged and falls back to `cover`.

Blank lines and `#` comments are ignored; malformed lines and unknown keys are logged and skipped. Common clip extensions are accepted (`.mp4`, `.mkv`, `.webm`, `.mov`, `.avi`, `.m4v`, and others). **Wallpaper Clips** play in sorted filename order and cycle continuously with seamless transitions; a one-file **Clip Folder** loops that clip seamlessly forever. Corrupt or unsupported files are skipped with a log line. If the config, `clip_dir`, or all clips are missing or unplayable, the **Background Surface** stays transparent so the compositor's own background shows through.

A running daemon polls the **Engine Configuration** mtime about every 500 ms and applies **Clip Folder**, **Mute**, and **Fit Mode** changes live without a restart. A **Mute** or **Fit Mode** edit leaves playback uninterrupted; a changed clip list rebuilds the **Wallpaper Playlist**.

## Engine Settings UI

Open the **Engine Settings UI** with:

```sh
wallpaper-engine ui
```

You can also open **Wallpaper Engine Settings** from your application menu, click the tray icon, or choose **Configure…** from the tray menu.

The daemon serves the embedded **Engine Settings UI** and a JSON API on `127.0.0.1:8765` (`WALLPAPER_ENGINE_PORT` overrides the port). At startup it generates a random per-session token with `getrandom` and writes the listening port and token to `~/.config/wallpaper_engine/session` (mode `0600`). Every `/api/*` request must carry that token, so other web pages cannot read directory listings or change the **Engine Configuration**. `wallpaper-engine ui` reads the session and opens `http://127.0.0.1:<port>/?token=<token>` with `xdg-open`.

The UI provides:

- A **Clip Folder** text field plus a directory browser that lists directories only.
- A **Mute** toggle.
- A **Fit Mode** dropdown (`cover`).
- **Engine Status**: playable clip count, skipped files, and the current **Wallpaper Clip**.

Saving writes the **Engine Configuration** atomically and the running daemon picks up the change live. The API endpoints are `GET /` (embedded UI), `GET /api/status`, `GET /api/config`, `POST /api/config`, and `GET /api/fs?path=...`.

## Tray icon

The daemon registers a `ksni` StatusNotifierItem with the theme icon name `video-x-generic`. Left-click opens the **Engine Settings UI**; right-click offers **Configure…** and **Quit**. **Quit** stops the daemon cleanly, removing its **Background Surfaces** and exiting 0.

Registration is best-effort: if no tray host is running, the daemon keeps playing, logs that the tray is unavailable, and registers the icon when a tray host appears later.

## Verify

```sh
./scripts/verify.sh
```

This checks that the installed binary is executable and reports usage, that the systemd unit has `ExecStart=... daemon` and `Restart=on-failure`, that the desktop entry has `Exec=... ui`, and then runs `scripts/check.sh` (`cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, and the glossary check). The headless tests cover the **Seamless Loop**, sorted **Wallpaper Playlist**, **Mute**, corrupt/unsupported skipping, transparent fallback, malformed config and live reload, **Fit Mode** parsing, and the **Engine Settings UI** HTTP endpoints and token enforcement.

On the live Wayland session, also confirm manually:

- A **Background Surface** renders the **Wallpaper Playlist** behind desktop icons and windows on every output, and creates/destroys surfaces on output hotplug.
- A vertical 9:16 clip fills a 16:9 output with overflow cropped (**Cover Fit**).
- The **Loop Boundary** has no blank frame, stall, or visible jump (**Seamless Loop**).
- A missing or unplayable **Clip Folder** leaves the compositor's own background visible.
- Live reload takes effect when editing **Clip Folder**, **Mute**, or **Fit Mode**.
- The tray icon and menu work on Plasma and a wlroots bar such as waybar; the icon appears when the tray host starts after the daemon.
- `wallpaper-engine ui` opens the tokenized **Engine Settings UI** in the browser, and the service restarts after a failure.

## Uninstall

```sh
./scripts/uninstall.sh
```

This stops and disables `wallpaper-engine.service`, removes `~/.local/bin/wallpaper-engine`, the systemd unit, the desktop entry, and the stale session file. Your `~/.config/wallpaper_engine/config` is left intact, so reinstalling keeps your **Engine Configuration**. It is safe to run when some or all of those files are already absent, and it writes no system-wide files.