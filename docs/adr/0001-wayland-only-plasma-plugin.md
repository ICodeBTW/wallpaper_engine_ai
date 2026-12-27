# Wayland-only Plasma 6 wallpaper plugin

We build a Wayland-only Plasma 6 wallpaper plugin (KPackage with a `WallpaperItem` QML root) rather than an X11 root-window daemon or a dual-session engine. On Wayland there is no root window to paint, and Plasma's wallpaper plugin is the only supported way to render behind desktop icons; the live session reports Wayland despite the initial X11 description.

**Considered Options**: X11 root-window daemon (cannot run on Wayland, and Plasma's desktop view covers the root pixmap); dual X11+Wayland support (doubles the rendering work for no current benefit).

**Consequences**: The engine is tied to Plasma 6 / Qt 6 and cannot serve non-Plasma Wayland compositors without a separate backend.
