# 06: Install, systemd service, and remove Plasma/C++/CMake

**What to build:** Rewrite `scripts/install.sh`, `uninstall.sh`, and `verify.sh` for the pure-Rust binary, add the systemd user service and `.desktop` entry, remove the Plasma KPackage plugin, C++ QML shim, and CMake build, and update `README.md`.

**Blocked by:** 03, 04, 05

**Status:** ready-for-agent

- [ ] `scripts/install.sh` builds with Cargo, installs `~/.local/bin/wallpaper-engine`, `~/.config/systemd/user/wallpaper-engine.service` (`Restart=on-failure`, `ExecStart=... daemon`), and `~/.local/share/applications/wallpaper-engine-ui.desktop` (`Exec=wallpaper-engine ui`), then enables and starts the service.
- [ ] `scripts/uninstall.sh` removes the binary, unit, and desktop entry, disables the service, and leaves `~/.config/wallpaper_engine/config` intact.
- [ ] `scripts/verify.sh` checks the binary, unit, and desktop entry and runs the headless tests.
- [ ] `plugin/`, `wallpaper/`, and `CMakeLists.txt` are removed; no C++ or CMake remains.
- [ ] `README.md` documents layer-shell compositor support, config keys (`clip_dir`, `mute`, `fit_mode`), the **Engine Settings UI**, the tray icon, the systemd service, and the `exec-once` alternative.
