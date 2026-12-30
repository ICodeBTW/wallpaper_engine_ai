# Pure Rust with crates from crates.io

We previously used raw `extern "C"` FFI to system C libraries to keep the build offline. We now use maintained Rust crates from crates.io: `smithay-client-toolkit`, `wayland-client`, and `wayland-protocols-wlr` for the **Background Surface**, `calloop` for the event loop, `ksni` for the tray icon, `tiny_http` with `serde`/`serde_json` for the **Engine Settings UI**, `getrandom` for the session token, `libc` for signal handling, and `libmpv2`/`libmpv2-sys` with `khronos-egl`, `wayland-egl`, and `gl` for OpenGL rendering. Config parsing stays std-only `key=value`.

**Considered Options**: raw `extern "C"` FFI to system C libraries (previous, dropped because hand-written bindings are error-prone); `libmpv-sys` generated bindings with `wl_shm` software rendering (dropped in favour of the OpenGL render path).

**Consequences**: the build fetches crates from crates.io and is no longer offline; `wayland-client` uses its `system` feature to link libwayland-client for `wl_egl_window`; the OpenGL render path supersedes the `wl_shm` software path.
