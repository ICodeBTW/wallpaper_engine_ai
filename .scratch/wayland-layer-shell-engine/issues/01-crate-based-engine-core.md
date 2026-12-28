# 01: Crate-based engine core with OpenGL render path

**What to build:** Replace the hand-written libmpv `extern "C"` FFI in `src/lib.rs` with `libmpv2` (safe API plus OpenGL render context with `WaylandDisplay`, `OpenGLInitParams`, and `FBO`) and `libmpv2-sys` generated bindings for the software render path used by headless tests. Keep the `we_engine_*` C ABI and the existing tests passing.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [x] `Cargo.toml` adds `libmpv2` and `libmpv2-sys`; the build fetches crates from crates.io. (`khronos-egl`, `wayland-egl`, `gl`, and `wayland-client` are added in ticket 03 where they are first used.)
- [x] `src/lib.rs` uses `libmpv2` for mpv lifecycle, options, commands, properties, and the OpenGL render context (`WaylandDisplay`, `OpenGLInitParams`, `FBO`).
- [x] The software render path (`we_engine_render`) uses `libmpv2-sys` generated bindings; `tests/seamless_loop.rs` and `tests/playlist.rs` pass unchanged.
- [x] `we_engine_create_from_config_gl` and `we_engine_render_gl` work with the new render context and keep their C ABI signatures.
- [x] No hand-written `extern "C"` mpv declarations remain in `src/lib.rs`.

## Comments

Implemented with `libmpv2` 7.0.1 and `libmpv2-sys` 4.0.1 (the sys crate `libmpv2` already depends on; it includes the software render params that the older `libmpv-sys` 3.1.0 lacks). The GL path uses `libmpv2`'s safe `Mpv` and `RenderContext`; the software test path uses `libmpv2-sys` directly because `libmpv2::Mpv` always calls `mpv_initialize` before a render context can be created, and creating the render context after `mpv_initialize` caused repeated frames at the **Loop Boundary** in the seamless-loop tests. `cargo test` passes all 13 existing tests.
