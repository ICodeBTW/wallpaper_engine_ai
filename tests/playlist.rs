use std::ffi::CString;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use wallpaper_engine_ai::{
    engine_snapshot_from_config, engine_status, we_engine_create_from_config, we_engine_destroy,
    we_engine_is_muted, we_engine_is_playing, we_engine_render, we_engine_resize,
};

const WIDTH: i32 = 64;
const HEIGHT: i32 = 36;
const FRAME_COUNT: u8 = 15;

struct Fixtures {
    root: PathBuf,
}

fn fixtures() -> &'static Fixtures {
    static FIXTURES: OnceLock<Fixtures> = OnceLock::new();
    FIXTURES.get_or_init(|| {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures/playlist");
        fs::create_dir_all(&root).unwrap();

        let a = make_ramp(&root.join("a.mp4"), |n| {
            let v = 16 + n * 16;
            [v, v, v]
        });
        let b = make_ramp(&root.join("b.mp4"), |_| [240, 16, 16]);
        let c = make_ramp(&root.join("c.mp4"), |_| [16, 16, 240]);

        let long = root.join("long");
        fs::create_dir_all(&long).unwrap();
        make_long_clip(&long.join("a-long.mp4"));
        fs::copy(&c, long.join("b-blue.mp4")).unwrap();

        let sorted = root.join("sorted");
        fs::create_dir_all(&sorted).unwrap();
        for clip in [&c, &b, &a] {
            fs::copy(clip, sorted.join(clip.file_name().unwrap())).unwrap();
        }
        fs::write(sorted.join("corrupt.mp4"), b"not a video file".repeat(64)).unwrap();
        fs::write(sorted.join("notes.txt"), b"ignore me").unwrap();

        let single = root.join("single");
        fs::create_dir_all(&single).unwrap();
        fs::copy(&a, single.join("a.mp4")).unwrap();

        let status = root.join("status");
        fs::create_dir_all(status.join("nested")).unwrap();
        fs::copy(&a, status.join("clip.mp4")).unwrap();
        fs::copy(&a, status.join("nested/inside.mp4")).unwrap();
        fs::write(status.join("notes.txt"), b"ignore me").unwrap();

        let vertical = root.join("vertical");
        fs::create_dir_all(&vertical).unwrap();
        make_vertical_clip(&vertical.join("tall.mp4"));

        let empty = root.join("empty");
        fs::create_dir_all(&empty).unwrap();

        let only_corrupt = root.join("only-corrupt");
        fs::create_dir_all(&only_corrupt).unwrap();
        fs::write(only_corrupt.join("bad.mp4"), b"not a video file".repeat(64)).unwrap();

        let configs = root.join("configs");
        fs::create_dir_all(&configs).unwrap();

        Fixtures { root }
    })
}

fn make_ramp(path: &Path, color: impl Fn(u8) -> [u8; 3]) -> PathBuf {
    let mut child = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "64x36",
            "-r",
            "30",
            "-i",
            "pipe:0",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-an",
        ])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("ffmpeg is required to generate test fixtures");
    let mut stdin = child.stdin.take().unwrap();
    for n in 0..FRAME_COUNT {
        let [r, g, b] = color(n);
        stdin
            .write_all(&[r, g, b].repeat((WIDTH * HEIGHT) as usize))
            .unwrap();
    }
    drop(stdin);
    assert!(child.wait().unwrap().success());
    path.to_path_buf()
}

fn make_long_clip(path: &Path) -> PathBuf {
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=64x36:r=30",
            "-t",
            "2",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-an",
        ])
        .arg(path)
        .status()
        .expect("ffmpeg is required to generate test fixtures");
    assert!(status.success());
    path.to_path_buf()
}

fn make_vertical_clip(path: &Path) -> PathBuf {
    let status = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "lavfi",
            "-i",
            "color=c=white:s=36x64:r=30",
            "-t",
            "0.5",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-pix_fmt",
            "yuv420p",
            "-an",
        ])
        .arg(path)
        .status()
        .expect("ffmpeg is required to generate test fixtures");
    assert!(status.success());
    path.to_path_buf()
}

fn clip_dir_line(folder: &str) -> String {
    format!("clip_dir={}\n", fixtures().root.join(folder).display())
}

fn write_config(name: &str, body: &str) -> PathBuf {
    let path = fixtures().root.join("configs").join(name);
    fs::write(&path, body).unwrap();
    path
}

// mpv frame timing is sensitive to CPU contention from parallel test threads.
static ENGINE_LOCK: Mutex<()> = Mutex::new(());

fn create_from_config(config: &Path) -> *mut std::ffi::c_void {
    let path = CString::new(config.to_str().unwrap()).unwrap();
    unsafe { we_engine_create_from_config(path.as_ptr()) }
}

fn render_next_frame(engine: *mut std::ffi::c_void) -> Vec<u8> {
    let mut buffer = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let rc = unsafe { we_engine_render(engine, buffer.as_mut_ptr(), buffer.len()) };
        if rc == 0 {
            return buffer;
        }
        assert_eq!(rc, 1, "unexpected render error: {rc}");
        assert!(Instant::now() < deadline, "timed out waiting for a frame");
        thread::sleep(Duration::from_millis(1));
    }
}

fn average_channels(buffer: &[u8]) -> (u32, u32, u32) {
    let (pixels, _) = buffer.as_chunks::<4>();
    let count = pixels.len() as u32;
    let sum = pixels.iter().fold((0u32, 0u32, 0u32), |(r, g, b), px| {
        (r + px[0] as u32, g + px[1] as u32, b + px[2] as u32)
    });
    (sum.0 / count, sum.1 / count, sum.2 / count)
}

fn classify(buffer: &[u8]) -> &'static str {
    let (r, g, b) = average_channels(buffer);
    if r > g + 100 && r > b + 100 {
        "red"
    } else if b > r + 100 && b > g + 100 {
        "blue"
    } else {
        "gray"
    }
}

fn brightness(buffer: &[u8]) -> u32 {
    let (r, g, b) = average_channels(buffer);
    (r + g + b) / 3
}

fn left_edge_brightness(buffer: &[u8]) -> u32 {
    let (pixels, _) = buffer.as_chunks::<4>();
    pixels[0][0] as u32
}

#[test]
fn sorted_playlist_loops_seamlessly_and_skips_bad_files() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "sorted.conf",
        &format!("{}change_frequency=2\n", clip_dir_line("sorted")),
    );
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "valid Clip Folder should initialize");

    // Three clips in three cycles with a 2 second Change Frequency: each
    // 0.5 second clip must loop past its natural end before the slot advances.
    let mut runs: Vec<(&str, usize)> = Vec::new();
    // Wait for a 10th run to begin so the 9th run is complete and has a known
    // frame count, then assert the first 9 runs.
    let deadline = Instant::now() + Duration::from_secs(35);
    while runs.len() < 10 && Instant::now() < deadline {
        let frame = render_next_frame(engine);
        assert!(
            brightness(&frame) >= 10,
            "blank frame in Wallpaper Playlist"
        );
        let kind = classify(&frame);
        if let Some((last, count)) = runs.last_mut()
            && *last == kind
        {
            *count += 1;
        } else {
            runs.push((kind, 1));
        }
    }
    let current_clip = unsafe { engine_status(engine) }.current_clip;
    unsafe { we_engine_destroy(engine) };
    assert!(
        current_clip
            .as_deref()
            .is_some_and(|path| !path.starts_with("edl://") && path.ends_with(".mp4")),
        "Engine Status should report one Wallpaper Clip path, got {current_clip:?}"
    );
    runs.truncate(9);

    let expected = [
        "gray", "red", "blue", "gray", "red", "blue", "gray", "red", "blue",
    ];
    assert_eq!(runs.len(), expected.len(), "timed out waiting for cycles");
    for (index, ((kind, count), expected_kind)) in runs.iter().zip(expected).enumerate() {
        assert_eq!(*kind, expected_kind, "wrong clip at run {index}");
        // mpv can drop a frame on VO init or briefly hold one at a demuxer
        // switch under headless software rendering; larger gaps are failures.
        // Headless mpv renders below the nominal 30 fps under software GL, so assert
        // that each clip clearly outlived its natural FRAME_COUNT and stayed
        // within a reasonable bound rather than pinning an exact wall-clock count.
        assert!(
            *count > FRAME_COUNT as usize + 2,
            "slot did not loop the Wallpaper Clip before advancing in run {index}: {count}"
        );
        assert!(
            *count <= FRAME_COUNT as usize * 5,
            "stalled or dropped frames in run {index}: {count}"
        );
    }
}

#[test]
fn selected_clip_plays_only_that_clip() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "selected.conf",
        &format!("{}clip=b.mp4\n", clip_dir_line("sorted")),
    );
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "a valid Selected Clip should initialize");
    let status = unsafe { engine_status(engine) };
    assert_eq!(status.playable_clip_count, 1);

    for frame in 0..20 {
        assert_eq!(
            classify(&render_next_frame(engine)),
            "red",
            "frame {frame} should come from the Selected Clip"
        );
    }
    let status = unsafe { engine_status(engine) };
    unsafe { we_engine_destroy(engine) };
    assert!(
        status
            .current_clip
            .as_deref()
            .is_some_and(|path| path.ends_with("b.mp4")),
        "Engine Status should report the Selected Clip, got {:?}",
        status.current_clip
    );
}

#[test]
fn empty_selection_plays_whole_clip_folder() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "selected-empty.conf",
        &format!("{}clip=\nchange_frequency=1\n", clip_dir_line("sorted")),
    );
    let engine = create_from_config(&config);
    assert!(
        !engine.is_null(),
        "empty clip should play the whole Clip Folder"
    );
    assert_eq!(classify(&render_next_frame(engine)), "gray");

    let mut saw_red = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !saw_red && Instant::now() < deadline {
        saw_red = classify(&render_next_frame(engine)) == "red";
    }
    unsafe { we_engine_destroy(engine) };
    assert!(saw_red, "empty clip should not narrow playback to one clip");
}

#[test]
fn unusable_selected_clip_falls_back_transparently() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    for (name, selected) in [
        ("selected-missing.conf", "nope.mp4"),
        ("selected-corrupt.conf", "corrupt.mp4"),
        ("selected-unsupported.conf", "notes.txt"),
    ] {
        let config = write_config(
            name,
            &format!("{}clip={selected}\n", clip_dir_line("sorted")),
        );
        assert!(
            create_from_config(&config).is_null(),
            "{name}: an unusable Selected Clip should stay transparent instead of widening to the Clip Folder"
        );
        let (status, clips) = engine_snapshot_from_config(&config);
        assert_eq!(status.playable_clip_count, 0);
        assert!(clips.is_empty());
        assert!(
            status.skipped_files.contains(&selected.to_string()),
            "{name}: Engine Status should report the unusable Selected Clip, got {:?}",
            status.skipped_files
        );
    }
}

#[test]
fn live_reload_switches_selected_clip_and_clears_it() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "selected-reload.conf",
        &format!("{}change_frequency=1\n", clip_dir_line("sorted")),
    );
    let engine = create_from_config(&config);
    assert!(!engine.is_null());
    assert_eq!(classify(&render_next_frame(engine)), "gray");

    thread::sleep(Duration::from_millis(50));
    fs::write(&config, format!("{}clip=c.mp4\n", clip_dir_line("sorted"))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_blue = false;
    while !saw_blue && Instant::now() < deadline {
        saw_blue = classify(&render_next_frame(engine)) == "blue";
    }
    assert!(saw_blue, "live reload should switch to the Selected Clip");

    thread::sleep(Duration::from_millis(50));
    fs::write(
        &config,
        format!("{}change_frequency=1\n", clip_dir_line("sorted")),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_gray = false;
    while !saw_gray && Instant::now() < deadline {
        saw_gray = classify(&render_next_frame(engine)) == "gray";
    }
    unsafe { we_engine_destroy(engine) };
    assert!(
        saw_gray,
        "clearing clip live should return to the whole Clip Folder"
    );
}

#[test]
fn single_clip_folder_loops_seamlessly() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config("single.conf", &clip_dir_line("single"));
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "single-clip folder should initialize");

    let mut previous: Option<u32> = None;
    let mut loops = 0usize;
    let mut frames_in_loop = 0usize;
    let mut frames_per_loop = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);

    while loops < 4 && Instant::now() < deadline {
        let frame = render_next_frame(engine);
        assert_eq!(classify(&frame), "gray");
        let value = brightness(&frame);
        assert!(
            (10..=250).contains(&value),
            "blank or overbright frame: {value}"
        );

        if let Some(prev) = previous {
            if value < prev {
                assert!(
                    prev >= 220 && value <= 25,
                    "visible jump at Loop Boundary: {prev} -> {value}"
                );
                if loops > 0 {
                    frames_per_loop.push(frames_in_loop);
                }
                frames_in_loop = 0;
                loops += 1;
            } else {
                assert!(value > prev, "stalled or repeated frame: {prev} -> {value}");
            }
        }
        frames_in_loop += 1;
        previous = Some(value);
    }
    unsafe { we_engine_destroy(engine) };

    assert_eq!(frames_per_loop.len(), 3);
    assert!(
        frames_per_loop.iter().all(|&n| n == FRAME_COUNT as usize),
        "inconsistent frames per loop: {frames_per_loop:?}"
    );
}

#[test]
fn audio_is_muted_by_default_and_opt_in_via_config() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let default_config = write_config("default-mute.conf", &clip_dir_line("single"));
    let engine = create_from_config(&default_config);
    assert!(!engine.is_null());
    assert_eq!(unsafe { we_engine_is_muted(engine) }, 1);
    unsafe { we_engine_destroy(engine) };

    let unmuted_config = write_config(
        "unmuted.conf",
        &format!("{}mute=false\n", clip_dir_line("single")),
    );
    let engine = create_from_config(&unmuted_config);
    assert!(!engine.is_null());
    assert_eq!(unsafe { we_engine_is_muted(engine) }, 0);
    unsafe { we_engine_destroy(engine) };
}

#[test]
fn missing_empty_and_unplayable_folders_fall_back_transparently() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let missing = write_config("missing.conf", &clip_dir_line("does-not-exist"));
    assert!(create_from_config(&missing).is_null());

    let empty = write_config("empty.conf", &clip_dir_line("empty"));
    assert!(create_from_config(&empty).is_null());

    let corrupt = write_config("corrupt.conf", &clip_dir_line("only-corrupt"));
    assert!(create_from_config(&corrupt).is_null());

    let no_clip_dir = write_config("no-clip-dir.conf", "mute=false\n");
    assert!(create_from_config(&no_clip_dir).is_null());

    assert_eq!(
        unsafe { we_engine_is_playing(std::ptr::null_mut()) },
        0,
        "a transparent engine reports that nothing is playing"
    );
}

#[test]
fn malformed_config_lines_are_tolerated() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "malformed.conf",
        &format!(
            "# comment\nthis line has no equals sign\nclip_dir = {}\nunknown_key=ignored\n",
            fixtures().root.join("single").display()
        ),
    );
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "valid lines should still be applied");
    assert_eq!(classify(&render_next_frame(engine)), "gray");
    unsafe { we_engine_destroy(engine) };

    let only_bad = write_config("only-bad.conf", "no equals sign here\n");
    assert!(create_from_config(&only_bad).is_null());
}

#[test]
fn reloading_picks_up_config_changes() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config("reload.conf", &clip_dir_line("single"));
    let engine = create_from_config(&config);
    assert!(!engine.is_null());
    assert_eq!(classify(&render_next_frame(engine)), "gray");
    assert_eq!(unsafe { we_engine_is_muted(engine) }, 1);
    unsafe { we_engine_destroy(engine) };

    fs::write(
        &config,
        format!(
            "{}mute=false\nchange_frequency=1\n",
            clip_dir_line("sorted")
        ),
    )
    .unwrap();
    let engine = create_from_config(&config);
    assert!(!engine.is_null());
    assert_eq!(unsafe { we_engine_is_muted(engine) }, 0);
    let mut saw_red = false;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !saw_red && Instant::now() < deadline {
        saw_red = classify(&render_next_frame(engine)) == "red";
    }
    unsafe { we_engine_destroy(engine) };
    assert!(saw_red, "reloaded config should play the new Clip Folder");
}

#[test]
fn cover_fit_and_resize_work_from_config() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config("cover.conf", &clip_dir_line("single"));
    let engine = create_from_config(&config);
    assert!(!engine.is_null());
    assert_eq!(
        unsafe { we_engine_resize(engine, WIDTH * 2, HEIGHT * 2) },
        0
    );
    let mut buffer = vec![0u8; (WIDTH * 2 * HEIGHT * 2 * 4) as usize];
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let rc = unsafe { we_engine_render(engine, buffer.as_mut_ptr(), buffer.len()) };
        if rc == 0 {
            break;
        }
        assert_eq!(rc, 1);
        assert!(
            Instant::now() < deadline,
            "timed out waiting for resized frame"
        );
        thread::sleep(Duration::from_millis(1));
    }
    assert!(
        brightness(&buffer) > 10,
        "resized frame should not be blank"
    );
    unsafe { we_engine_destroy(engine) };
}

#[test]
fn fit_mode_accepts_cover_and_defaults_to_cover_for_missing_or_unknown_values() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    for (name, fit_line) in [
        ("fit-cover.conf", "fit_mode=cover\n"),
        ("fit-missing.conf", ""),
        ("fit-unknown.conf", "fit_mode=stretch\n"),
    ] {
        let config = write_config(name, &format!("{}{fit_line}", clip_dir_line("vertical")));
        let engine = create_from_config(&config);
        assert!(!engine.is_null(), "{name} should initialize");
        let frame = render_next_frame(engine);
        unsafe { we_engine_destroy(engine) };
        assert!(
            left_edge_brightness(&frame) > 200,
            "{name}: Cover Fit should fill the left edge of the wide surface, got {}",
            left_edge_brightness(&frame)
        );
    }
}

#[test]
fn engine_status_ignores_subdirectories_and_reports_unsupported_files() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config("status-folder.conf", &clip_dir_line("status"));
    let (status, _) = engine_snapshot_from_config(&config);
    assert_eq!(status.playable_clip_count, 1);
    assert_eq!(status.skipped_files, vec!["notes.txt".to_string()]);
}

#[test]
fn live_reload_refreshes_engine_status_without_rebuilding_the_playlist() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let folder = fixtures().root.join("status-reload");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let source = fixtures().root.join("single/a.mp4");
    fs::copy(&source, folder.join("clip.mp4")).unwrap();
    fs::write(folder.join("repair.mp4"), b"not a video file".repeat(64)).unwrap();
    let body = format!("clip_dir={}\n", folder.display());
    let config = write_config("status-reload.conf", &body);
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "playable clip should start the engine");
    let status = unsafe { engine_status(engine) };
    assert_eq!(status.playable_clip_count, 1);
    assert_eq!(status.skipped_files, vec!["repair.mp4".to_string()]);

    fs::copy(&source, folder.join("repair.mp4")).unwrap();
    thread::sleep(Duration::from_millis(50));
    fs::write(&config, &body).unwrap();
    let deadline = Instant::now() + Duration::from_secs(7);
    let mut repaired = false;
    while !repaired && Instant::now() < deadline {
        let _ = render_next_frame(engine);
        let status = unsafe { engine_status(engine) };
        repaired = status.playable_clip_count == 2 && status.skipped_files.is_empty();
    }
    assert!(
        repaired,
        "status should refresh after a corrupt file is fixed"
    );

    fs::write(folder.join("notes.txt"), b"notes").unwrap();
    thread::sleep(Duration::from_millis(50));
    fs::write(&config, &body).unwrap();
    let deadline = Instant::now() + Duration::from_secs(7);
    let mut unsupported_reported = false;
    while !unsupported_reported && Instant::now() < deadline {
        let _ = render_next_frame(engine);
        let status = unsafe { engine_status(engine) };
        unsupported_reported = status.skipped_files == vec!["notes.txt".to_string()];
    }
    unsafe { we_engine_destroy(engine) };
    assert!(
        unsupported_reported,
        "status should refresh skipped files from the Clip Folder scan on config reload"
    );
}

#[test]
fn live_reload_applies_config_changes_without_restart() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config("live-reload.conf", &clip_dir_line("single"));
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "single-clip folder should initialize");
    assert_eq!(unsafe { we_engine_is_muted(engine) }, 1);
    assert_eq!(classify(&render_next_frame(engine)), "gray");

    // The mtime poll (~500 ms) runs inside the render path, so rendering
    // frames drives the reload; the config file is rewritten under the same
    // running engine.
    thread::sleep(Duration::from_millis(50));
    let changed_at = Instant::now();
    fs::write(
        &config,
        format!("{}mute=false\nfit_mode=cover\n", clip_dir_line("single")),
    )
    .unwrap();

    let deadline = Instant::now() + Duration::from_secs(5);
    let mut unmuted_at = None;
    while unmuted_at.is_none() && Instant::now() < deadline {
        let _ = render_next_frame(engine);
        if unsafe { we_engine_is_muted(engine) } == 0 {
            unmuted_at = Some(changed_at.elapsed());
        }
    }
    let unmuted_at = unmuted_at.expect("live reload should apply Mute without a restart");
    assert!(
        unmuted_at < Duration::from_millis(1500),
        "live reload took {unmuted_at:?}; expected detection within the 500 ms poll interval plus probe time"
    );

    thread::sleep(Duration::from_millis(50));
    fs::write(
        &config,
        format!("{}change_frequency=1\n", clip_dir_line("sorted")),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut saw_red = false;
    while !saw_red && Instant::now() < deadline {
        saw_red = classify(&render_next_frame(engine)) == "red";
    }
    assert!(
        saw_red,
        "live reload should rebuild the Wallpaper Playlist from the new Clip Folder"
    );
    assert_eq!(unsafe { we_engine_is_playing(engine) }, 1);

    // A reload that leaves no playable Wallpaper Clips stops playback so the
    // daemon can leave the Background Surface transparent.
    thread::sleep(Duration::from_millis(50));
    fs::write(&config, clip_dir_line("empty")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut buffer = vec![0u8; (WIDTH * HEIGHT * 4) as usize];
    while unsafe { we_engine_is_playing(engine) } != 0 && Instant::now() < deadline {
        let rc = unsafe { we_engine_render(engine, buffer.as_mut_ptr(), buffer.len()) };
        assert_ne!(rc, -1, "unexpected render error while stopping playback");
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        unsafe { we_engine_is_playing(engine) },
        0,
        "reloading to an unplayable Clip Folder should stop playback"
    );

    // And a later reload to a playable folder resumes it.
    thread::sleep(Duration::from_millis(50));
    fs::write(
        &config,
        format!("{}change_frequency=1\n", clip_dir_line("sorted")),
    )
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut resumed = false;
    while !resumed && Instant::now() < deadline {
        let rc = unsafe { we_engine_render(engine, buffer.as_mut_ptr(), buffer.len()) };
        assert_ne!(rc, -1, "unexpected render error while resuming playback");
        resumed = unsafe { we_engine_is_playing(engine) } == 1
            && classify(&render_next_frame(engine)) == "red";
        thread::sleep(Duration::from_millis(1));
    }
    unsafe { we_engine_destroy(engine) };
    assert!(
        resumed,
        "live reload should resume playback from a playable Clip Folder"
    );
}

#[test]
fn wallpaper_clip_longer_than_change_frequency_switches_at_the_deadline() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "long.conf",
        &format!("{}change_frequency=1\n", clip_dir_line("long")),
    );
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "long-clip folder should initialize");

    let mut runs: Vec<(&str, usize)> = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while runs.len() < 3 && Instant::now() < deadline {
        let frame = render_next_frame(engine);
        assert!(
            brightness(&frame) >= 10,
            "blank frame in Wallpaper Playlist"
        );
        let kind = classify(&frame);
        if let Some((last, count)) = runs.last_mut()
            && *last == kind
        {
            *count += 1;
        } else {
            runs.push((kind, 1));
        }
    }
    unsafe { we_engine_destroy(engine) };

    assert!(
        runs.len() >= 2,
        "expected the next clip to start, got {runs:?}"
    );
    assert_eq!(
        runs[0].0, "red",
        "first clip should be the 2 second red clip"
    );
    assert_eq!(
        runs[1].0, "blue",
        "second clip should follow at the deadline"
    );
    assert!(
        runs[0].1 < 45,
        "the 2 second clip was not cut at the 1 second Change Frequency deadline: {runs:?}"
    );
}

#[test]
fn frequency_only_reload_extends_the_current_slot_without_switching() {
    let _guard = ENGINE_LOCK.lock().unwrap();
    let config = write_config(
        "frequency-reload.conf",
        &format!("{}change_frequency=1\n", clip_dir_line("sorted")),
    );
    let engine = create_from_config(&config);
    assert!(!engine.is_null(), "sorted clip folder should initialize");
    assert_eq!(classify(&render_next_frame(engine)), "gray");

    thread::sleep(Duration::from_millis(50));
    fs::write(
        &config,
        format!("{}change_frequency=60\n", clip_dir_line("sorted")),
    )
    .unwrap();
    // First render arms the reload; let the restarted clip settle before checking
    // that the longer slot continues without stalling or a Looping jump.
    let settle = Instant::now() + Duration::from_millis(2000);
    while Instant::now() < settle {
        let _ = render_next_frame(engine);
    }

    let mut previous: Option<u32> = None;
    let mut frames = 0usize;
    let deadline = Instant::now() + Duration::from_secs(8);
    while frames < 45 && Instant::now() < deadline {
        let frame = render_next_frame(engine);
        assert_eq!(
            classify(&frame),
            "gray",
            "should keep the current Wallpaper Clip"
        );
        let value = brightness(&frame);
        if let Some(prev) = previous {
            if value < prev {
                assert!(
                    prev >= 220 && value <= 25,
                    "visible jump at Loop Boundary after raising Change Frequency: {prev} -> {value}"
                );
            } else {
                assert!(
                    value > prev,
                    "stalled or repeated frame after raising Change Frequency: {prev} -> {value}"
                );
            }
        }
        previous = Some(value);
        frames += 1;
    }
    let status = unsafe { engine_status(engine) };
    unsafe { we_engine_destroy(engine) };

    assert_eq!(
        frames, 45,
        "playback stalled after raising Change Frequency"
    );
    assert!(
        status
            .current_clip
            .as_deref()
            .is_some_and(|path| !path.starts_with("edl://") && path.ends_with("a.mp4")),
        "frequency-only reload should keep the first Wallpaper Clip, got {:?}",
        status.current_clip
    );
}
