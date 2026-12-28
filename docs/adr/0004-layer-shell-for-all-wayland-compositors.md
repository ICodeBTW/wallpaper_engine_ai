# Layer-shell background surface for all Wayland compositors

ADR-0001 tied the engine to a Plasma 6 KPackage plugin, which cannot serve non-Plasma Wayland compositors. We now target every compositor that implements `zwlr_layer_shell_v1` (wlroots-based compositors and KWin/Plasma 6) with one **Background Surface** per output, and explicitly exclude GNOME/Mutter, which does not implement layer-shell.

**Considered Options**: keeping the Plasma KPackage plugin and adding a separate layer-shell daemon (two presentation backends to maintain); layer-shell only (chosen); adding a GNOME/Mutter GSettings or extension adapter (separate rendering path, deferred).

**Consequences**: Plasma's wallpaper settings UI and KPackage integration are retired; Plasma support depends on KWin's layer-shell implementation. GNOME/Mutter is unsupported until a separate adapter exists.
