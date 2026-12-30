# 06: Install, systemd service, and remove Plasma/C++/CMake

**What to build:** Rewrite `scripts/install.sh`, `uninstall.sh`, and `verify.sh` for the pure-Rust binary, add the systemd user service and `.desktop` entry, remove the Plasma KPackage plugin, C++ QML shim, and CMake build, and update `README.md`.

**Blocked by:** 03, 04, 05

**Status:** ready-for-agent

- [x] `scripts/install.sh` builds with Cargo, installs `~/.local/bin/wallpaper-engine`, `~/.config/systemd/user/wallpaper-engine.service` (`Restart=on-failure`, `ExecStart=... daemon`), and `~/.local/share/applications/wallpaper-engine-ui.desktop` (`Exec=wallpaper-engine ui`), then enables and starts the service.
- [x] `scripts/uninstall.sh` removes the binary, unit, and desktop entry, disables the service, and leaves `~/.config/wallpaper_engine/config` intact.
- [x] `scripts/verify.sh` checks the binary, unit, and desktop entry and runs the headless tests.
- [x] `plugin/`, `wallpaper/`, and `CMakeLists.txt` are removed; no C++ or CMake remains.
- [x] `README.md` documents layer-shell compositor support, config keys (`clip_dir`, `mute`, `fit_mode`), the **Engine Settings UI**, the tray icon, the systemd service, and the `exec-once` alternative.

## Comments

- Rewrote `scripts/install.sh` to build `wallpaper-engine` with Cargo (`cargo build --release`), install `~/.local/bin/wallpaper-engine`, generate `~/.config/systemd/user/wallpaper-engine.service` (`ExecStart=<installed binary> daemon`, `Restart=on-failure`, `WantedBy=default.target`) and `~/.local/share/applications/wallpaper-engine-ui.desktop` (`Exec=<installed binary> ui`), then run `systemctl --user daemon-reload`, `enable wallpaper-engine.service`, and `start wallpaper-engine.service`. No root; if `systemctl --user` fails it warns with the manual command.
- Rewrote `scripts/uninstall.sh` to stop and disable `wallpaper-engine.service` and remove the binary, unit, desktop entry, and stale session file while leaving `~/.config/wallpaper_engine/config` intact; safe to run when already absent.
- Rewrote `scripts/verify.sh` to check the executable binary, unit (`ExecStart=... daemon`, `Restart=on-failure`), desktop entry (`Exec=... ui`), run `wallpaper-engine --help`, and run `scripts/check.sh` (fmt, clippy, headless tests, glossary check).
- Removed `plugin/`, `wallpaper/`, and `CMakeLists.txt`; no C++, QML, or CMake files remain tracked. Removed the stale `/build` entry from `.gitignore`.
- Rewrote `README.md` for the layer-shell design: compositor support (KWin/Plasma 6 and wlroots; not GNOME/Mutter), requirements, install layout, systemd user service and compositor `exec-once` alternative (Sway/Hyprland), `clip_dir`/`mute`/`fit_mode` **Engine Configuration** with live reload, **Engine Settings UI** token flow and API endpoints, `ksni` tray icon, verification, and uninstall.
- Verified `scripts/check.sh`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (20 tests: 9 playlist, 6 seamless_loop, 5 settings_ui), and glossary check pass.
- Verified scripts in an isolated temp `HOME` with an offline Cargo cache and a stub `systemctl` (no writes to the real `~/.local`, `~/.config/systemd/user`, or `~/.config/wallpaper_engine`): `install.sh` built the release binary, installed all three files with the expected unit/desktop contents, and invoked `systemctl --user daemon-reload`, `enable wallpaper-engine.service`, and `start wallpaper-engine.service`; `verify.sh` passed; `uninstall.sh` stopped/disabled the service, removed the artifacts and stale session, preserved the config, and succeeded a second time when already absent.
- Unverified manual items: live `systemctl --user enable/start` and login autostart on a real session; `wallpaper-engine-ui.desktop` opening the **Engine Settings UI**; live tray icon and UI on a layer-shell compositor.
