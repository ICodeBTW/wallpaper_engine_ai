# 05: Tray icon with Configure… and Quit

**What to build:** A `ksni` blocking StatusNotifierItem tray service in the daemon with a theme icon name, left-click opening the **Engine Settings UI**, and a right-click menu with **Configure…** and **Quit**. Registration is best-effort with `assume_sni_available(true)` so the icon appears when the tray host starts later.

**Blocked by:** 03, 04

**Status:** ready-for-agent

- [x] The tray icon registers via `ksni` with a theme icon name.
- [x] Left-click opens the **Engine Settings UI**; right-click menu has **Configure…** and **Quit**.
- [x] **Quit** stops the daemon cleanly (surfaces removed, exit 0).
- [x] With no watcher, the daemon runs normally, logs that the tray is unavailable, and registers when the watcher appears.
- [ ] Manual verification on Plasma and a wlroots bar (e.g. waybar).

## Comments

- `src/daemon.rs` adds a `ksni` (blocking feature) StatusNotifierItem tray service for the daemon: theme icon name `video-x-generic`, left-click opening the tokenized **Engine Settings UI** URL, and a right-click menu with **Configure…** and **Quit**. **Quit** requests the same shutdown path as `SIGTERM`/`SIGINT`, so the event loop stops and the daemon destroys the **Background Surfaces** and exits 0; `xdg-open` runs on a separate thread so the tray callback does not block.
- Tray startup is best-effort with `assume_sni_available(true)`: a missing watcher or host is reported by `tray_unavailable` (logged) while the service stays alive and registers when a watcher appears (`tray_available` logged). Spawn failures are logged and the daemon continues without a tray icon.
- `src/ui.rs` adds `UiSession::url()` for the tokenized **Engine Settings UI** URL used by the tray and `open_in_browser`.
- `Cargo.toml` and `Cargo.lock` add `ksni` 0.4.0 with the `blocking` feature per ADR-0007.
- Verified with `scripts/check.sh`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (20 tests: 9 playlist, 6 seamless_loop, 5 settings_ui), and the glossary check pass.
- Unverified manual items: live tray registration and icon on Plasma and a wlroots bar (e.g. waybar); left-click opening the **Engine Settings UI**; **Configure…** opening it; **Quit** removing **Background Surfaces** and exiting 0; no-watcher startup logging the unavailable tray and late registration when a watcher starts (requires a live layer-shell compositor and tray host).
