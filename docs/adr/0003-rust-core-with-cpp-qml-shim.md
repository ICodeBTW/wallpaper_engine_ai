# Rust core with a C++ QML rendering shim

Rust owns libmpv (via raw `extern "C"` FFI), config parsing, and the **Wallpaper Playlist**, exposing a C ABI from a `cdylib`. A small C++ `QQuickFramebufferObject` QML plugin registers a `VideoSurface` item that `main.qml` instantiates inside `WallpaperItem`; Plasma wallpapers have no public C++ plugin API and QML cannot call a Rust `cdylib` directly.

**Considered Options**: Letting `MpvQt::MpvAbstractItem` own libmpv and reducing Rust to config/playlist control (leaves the engine itself in C++); pure QML `Video` (no gapless-loop guarantee).

**Consequences**: The build needs CMake for the QML plugin alongside Cargo, and the native QML module must be installed in a Qt QML import path rather than inside the wallpaper KPackage.
