Status: ready-for-agent

## Problem Statement

Sometimes the **Clip Folder** holds several **Wallpaper Clips** (for example a download or mixed collection), but the user only wants one of them as the wallpaper. Today the **Wallpaper Playlist** always includes every playable **Wallpaper Clip** in the **Clip Folder**, so choosing a single clip would mean moving files out of the folder or pointing the **Clip Folder** at a one-file directory.

## Solution

Add an optional **Selected Clip** to the **Engine Configuration** as `clip=<filename>`, where `<filename>` is a **Wallpaper Clip** filename inside the **Clip Folder**. When present, the **Wallpaper Playlist** is just that one clip and loops seamlessly forever; when absent or empty, playback is unchanged and the whole **Clip Folder** joins the **Wallpaper Playlist**. A **Selected Clip** that is missing from the **Clip Folder**, has an unsupported extension, or fails probing leaves the **Background Surface** transparent with a log line and reports the file in **Engine Status** skipped files instead of silently widening to the whole folder. `clip` reloads live like the other settings. The **Engine Settings UI** adds a **Selected Clip** dropdown backed by a token-gated `GET /api/clip-folder?path=...` endpoint, and `POST /api/config` round-trips `clip` so saving other settings preserves the choice.

## User Stories

1. As a user with several **Wallpaper Clips** in my **Clip Folder**, I want to choose one **Selected Clip**, so that only that clip plays on the **Desktop Layer**.
2. As a user who wants the whole folder back, I want an empty or absent `clip` to play every **Wallpaper Clip** in the **Clip Folder**, so that I can switch back without editing paths.
3. As a user with a **Selected Clip**, I want it to loop seamlessly forever regardless of **Change Frequency**, so that a one-clip selection behaves like a one-file **Clip Folder**.
4. As a user who selects a clip that is missing or unplayable, I want the **Background Surface** to stay transparent and log why, so that the engine never silently falls back to playing the whole folder.
5. As a user, I want the unusable **Selected Clip** reported in **Engine Status** skipped files, so that the **Engine Settings UI** explains why nothing is playing.
6. As a user, I want `clip` changes picked up live without restarting the daemon, so that selecting or clearing a clip takes effect immediately.
7. As a user, I want a **Selected Clip** dropdown in the **Engine Settings UI** that lists the candidate **Wallpaper Clip** filenames in the current **Clip Folder**, so that I do not have to type filenames.
8. As a user, I want the **Selected Clip** dropdown to still show my current selection if it is missing from the folder, so that I can see what is configured.
9. As a user, I want saving **Mute**, **Fit Mode**, or **Change Frequency** to preserve my **Selected Clip**, so that unrelated settings edits do not clear it.
10. As a user without the React **Engine Settings UI** build, I want the embedded fallback UI to show and save **Selected Clip**, so that the capability is not lost when the build is missing.
11. As a user hand-editing the config, I want `clip=<filename>` documented in the README and validated as a single line, so that malformed input is rejected cleanly.
12. As a developer, I want headless engine tests and HTTP tests for **Selected Clip**, so that playback, fallback, live reload, config round-trip, and candidate listing are verified without a display.

## Implementation Decisions

- **Engine Configuration** gains optional `clip: Option<String>` (serialized as `clip`, serde-defaulted to `null`/absent for older clients), written as a `clip=<filename>` line only when non-empty. `clip` is validated as a single line on write; empty `clip=` reads as no selection.
- The **Selected Clip** is matched by exact filename against the candidate **Wallpaper Clip** files scanned from the **Clip Folder** (top-level regular files with supported video extensions, hidden files ignored), not by absolute path, so moving the **Clip Folder** keeps the selection valid.
- When a **Selected Clip** is valid, the resolved clip list is that single clip. With one playable clip the existing single-clip **Seamless Loop** path runs (1,000 merged repeats, no **Change Frequency** slot deadline).
- When the **Selected Clip** is not a candidate, the resolved clip list is empty and the file is reported as skipped; the **Background Surface** stays transparent per the existing unplayable-folder behavior. A candidate that fails probing is skipped by the existing probe pass and also leaves the surface transparent.
- Changing or clearing `clip` changes the resolved clip list, so the existing live mtime reload restarts the **Wallpaper Playlist**; other settings edits keep the current selection because `clip` round-trips through `EngineConfiguration`.
- Token-gated `GET /api/clip-folder?path=...` returns `{ "clips": ["a.mp4", ...] }` with candidate filenames sorted in **Wallpaper Playlist** order; when `path` is omitted it uses the configured **Clip Folder**. No probing happens on this endpoint, so the picker stays fast; the existing probe pass still decides playability.
- The React **Engine Configuration** card adds a **Selected Clip** select with "All clips in the folder" plus the candidate filenames (and the configured selection when missing). The embedded fallback UI adds a **Selected Clip** text field. Both send `clip` in `POST /api/config`.
- `GLOSSARY.md` adds **Selected Clip** and includes it in **Engine Configuration**; `README.md` documents `clip`, live reload, the picker, and `GET /api/clip-folder`.
- No new ADR: the decision is reversible, low-risk, and fits the existing **Engine Configuration** and **Wallpaper Playlist** model without a surprising trade-off.

## Testing Decisions

- Engine tests (`tests/playlist.rs`): a valid **Selected Clip** plays only that clip and reports one playable clip and the selected path in **Engine Status**; an empty `clip=` plays the whole **Clip Folder**; missing, corrupt, and unsupported selections stay transparent and appear in skipped files; a live reload switches to a **Selected Clip** and clearing it returns to the whole **Clip Folder**.
- HTTP tests (`tests/settings_ui.rs`): config write round-trips `clip` to JSON and the config file; a multi-line `clip` is rejected with `400` and leaves the config unchanged; `GET /api/clip-folder` requires the token and lists only candidate filenames sorted, ignoring directories, hidden files, and unsupported extensions.
- Verification is `scripts/check.sh` (frontend build/typecheck, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, glossary check), followed by install and daemon restart on the live session.

## Out of Scope

- Selecting multiple clips, subsets, or reordering the **Wallpaper Playlist**.
- Recursive **Clip Folder** scanning or selecting clips outside the **Clip Folder** by absolute path or URL.
- Per-output **Selected Clip** or per-clip settings.
- Probing candidate clips in `GET /api/clip-folder`.

## Further Notes

- Builds on `.scratch/wayland-layer-shell-engine/spec.md` and `.scratch/react-settings-ui/spec.md`.
- Tests added: `selected_clip_plays_only_that_clip`, `empty_selection_plays_whole_clip_folder`, `unusable_selected_clip_falls_back_transparently`, `live_reload_switches_selected_clip_and_clears_it` in `tests/playlist.rs`; `api_clip_folder_lists_candidate_clips` and extended config round-trip assertions in `tests/settings_ui.rs`.
