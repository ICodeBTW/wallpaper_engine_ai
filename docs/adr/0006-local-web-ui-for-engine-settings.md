# Local web UI for engine settings

The **Engine Settings UI** is a local web UI served on localhost by the Rust engine and opened in the user's browser, rather than a native GTK4/libadwaita window. A native window would mean binding GObject/GTK4, while a small synchronous HTTP server (`tiny_http`) works on every compositor and keeps the UI testable headlessly.

**Considered Options**: native GTK4/libadwaita via raw FFI (large hand-written binding surface); tray/StatusNotifierItem with D-Bus (not a configuration UI, and needs D-Bus FFI); local web UI (chosen).

**Consequences**: the UI needs a browser and a localhost HTTP listener; a native frontend can be added later against the same config and status API.
