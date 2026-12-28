# 05: Tray icon with Configure… and Quit

**What to build:** A `ksni` blocking StatusNotifierItem tray service in the daemon with a theme icon name, left-click opening the **Engine Settings UI**, and a right-click menu with **Configure…** and **Quit**. Registration is best-effort with `assume_sni_available(true)` so the icon appears when the tray host starts later.

**Blocked by:** 03, 04

**Status:** ready-for-agent

- [ ] The tray icon registers via `ksni` with a theme icon name.
- [ ] Left-click opens the **Engine Settings UI**; right-click menu has **Configure…** and **Quit**.
- [ ] **Quit** stops the daemon cleanly (surfaces removed, exit 0).
- [ ] With no watcher, the daemon runs normally, logs that the tray is unavailable, and registers when the watcher appears.
- [ ] Manual verification on Plasma and a wlroots bar (e.g. waybar).
