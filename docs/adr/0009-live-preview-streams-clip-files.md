# Live Preview streams Wallpaper Clip files to the browser

The **Live Preview** plays the applied **Wallpaper Clip** in the **Engine Settings UI** by having the daemon stream that clip's file to a muted browser `<video>` element, with token-gated playlist metadata and HTTP Range media endpoints, rather than capturing frames from the GL render target and sending them over the wire.

**Considered Options**: GL readback and MJPEG/WebSocket frames from the **Background Surface** renderer (rejected: GPU readback and JPEG encoding cost per frame plus coupling to the render loop); static first-frame thumbnails (rejected: not live); browser `<video>` playback of daemon-streamed **Wallpaper Clip** files (chosen).

**Consequences**: the **Live Preview** is a separate browser decode and is not pixel-synced with the **Background Surface**, but the daemon only serves files and the preview still uses **Cover Fit** and follows the applied clip's transitions. The media endpoint accepts only playlist indices from the probed **Wallpaper Playlist**, never arbitrary paths.