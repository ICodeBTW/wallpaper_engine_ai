# libmpv with merged repeated entries for exact-frame looping

We use libmpv as the playback engine and achieve an exact-frame **Seamless Loop** by merging repeated playlist entries of the same **Wallpaper Clip** into one timeline (`--merge-files=yes`, `--loop-playlist=inf`), rather than using `--loop-file=inf`. libmpv's `--loop-file=inf` seeks back to the start and drops the clip's first frame on every repeat, producing a visible jump at the **Loop Boundary**; merged entries play every frame in order with no seek. libmpv 0.42 and its render API are installed locally.

**Considered Options**: `--loop-file=inf` (drops the first frame on each seek); `--loop-playlist=inf` with a single entry (holds the last frame during reload); `--demuxer-lavf-o=loop=-1` (unreliable EOF/timeline behavior); QtMultimedia `Video` with `loops: Video.Infinite` (pure QML, but the ffmpeg backend gives no seamless-loop guarantee).

**Consequences**: The merged timeline is finite (1000 repeats), so a clip longer than a few minutes would eventually reach the end of the merged timeline; the engine builds the **Wallpaper Playlist** from the **Clip Folder** as merged repeated entries and cycles it with `--loop-playlist=inf`. The render target is hosted by the **Background Surface** (ADR-0004).
