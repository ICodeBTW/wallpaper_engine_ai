# 01: Headless Rust engine with exact-frame Seamless Loop for one Wallpaper Clip

**What to build:** A Rust playback engine that loads a single **Wallpaper Clip** through libmpv and repeats it with an exact-frame **Seamless Loop**, muted by default, verifiable end-to-end through the headless C ABI seam without a display.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

- [x] A single **Wallpaper Clip** can be loaded through the engine's C ABI and plays with libmpv, muted by default.
- [x] Across many consecutive loops, the **Loop Boundary** produces no blank frame, seek stall, or visible jump, verified with a short-form video fixture through the headless C ABI seam.
- [x] The C ABI exposes initialization, frame rendering, resize, and shutdown, and can be driven with headless libmpv (`vo=libmpv` with the software render context, `ao=null`) from integration tests.
- [x] The build succeeds offline with no new crates, using raw `extern "C"` FFI to libmpv.
- [x] Hardware decoding uses libmpv's `auto-safe` setting.
