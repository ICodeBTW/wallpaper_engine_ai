# libmpv with merged repeated entries for exact-frame looping

We use libmpv as the playback engine and achieve an exact-frame **Seamless Loop** by merging repeated playlist entries of the same **Wallpaper Clip** into one timeline (`--merge-files=yes`, `--loop-playlist=inf`), rather than using `--loop-file=inf`. libmpv's `--loop-file=inf` seeks back to the start and drops the clip's first frame on every repeat, producing a visible jump at the **Loop Boundary**; merged entries play every frame in order with no seek. libmpv 0.42, its render API, and `MpvQt::MpvQt` are installed locally, and raw `extern "C"` FFI avoids fetching new crates.

**Considered Options**: `--loop-file=inf` (drops the first frame on each seek); `--loop-playlist=inf` with a single entry (holds the last frame during reload); `--demuxer-lavf-o=loop=-1` (unreliable EOF/timeline behavior); QtMultimedia `Video` with `loops: Video.Infinite` (pure QML, but the ffmpeg backend gives no gapless-loop guarantee).

**Consequences**: Playback needs a thin C++/QML surface to host libmpv's render target inside `WallpaperItem`, since Plasma wallpapers have no public C++ plugin API. The merged timeline is finite (1000 repeats in v1), so a clip longer than a few minutes would eventually reach the end of the merged timeline; ticket 03 will replace the repeated entries with the **Wallpaper Playlist** from the **Clip Folder**.
