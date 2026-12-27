use std::ffi::{CString, c_void};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::ptr;
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use wallpaper_engine_ai::{
    we_engine_create, we_engine_create_gl, we_engine_destroy, we_engine_is_muted, we_engine_render,
    we_engine_render_gl, we_engine_resize,
};

const WIDTH: i32 = 64;
const HEIGHT: i32 = 36;
const FRAME_COUNT: u8 = 15;

fn fixture_clip_path() -> &'static PathBuf {
    static CLIP: OnceLock<PathBuf> = OnceLock::new();
    CLIP.get_or_init(|| {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures");
        fs::create_dir_all(&dir).unwrap();
        let clip = dir.join("ramp.mp4");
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
            .arg(&clip)
            .stdin(Stdio::piped())
            .spawn()
            .expect("ffmpeg is required to generate test fixtures");
        let mut stdin = child.stdin.take().unwrap();
        for n in 0..FRAME_COUNT {
            let value = 16 + n * 16;
            let frame = vec![value; (WIDTH * HEIGHT * 3) as usize];
            stdin.write_all(&frame).unwrap();
        }
        drop(stdin);
        assert!(child.wait().unwrap().success());
        clip
    })
}

fn create_engine(path: &std::ffi::CStr) -> *mut c_void {
    let engine = unsafe { we_engine_create(path.as_ptr()) };
    assert!(
        !engine.is_null(),
        "engine should initialize for a valid Wallpaper Clip"
    );
    engine
}

fn render_next_frame(engine: *mut c_void, width: i32, height: i32) -> Vec<u8> {
    let mut buffer = vec![0u8; (width * height * 4) as usize];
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

fn mean_brightness(buffer: &[u8]) -> u32 {
    let (pixels, _) = buffer.as_chunks::<4>();
    pixels
        .iter()
        .map(|px| px[0] as u32 + px[1] as u32 + px[2] as u32)
        .sum::<u32>()
        / (pixels.len() as u32 * 3)
}

#[test]
fn renders_a_non_blank_frame_muted_by_default() {
    let path = CString::new(fixture_clip_path().to_str().unwrap()).unwrap();
    let engine = create_engine(&path);
    assert_eq!(
        unsafe { we_engine_is_muted(engine) },
        1,
        "audio should be muted by default"
    );

    let buffer = render_next_frame(engine, WIDTH, HEIGHT);
    assert!(
        mean_brightness(&buffer) > 10,
        "rendered frame should not be blank"
    );

    unsafe { we_engine_destroy(engine) };
}

#[test]
fn loops_seamlessly_across_many_boundaries() {
    let path = CString::new(fixture_clip_path().to_str().unwrap()).unwrap();
    let engine = create_engine(&path);

    let mut previous: Option<u32> = None;
    let mut loops = 0usize;
    let mut frames_in_loop = 0usize;
    let mut frames_per_loop = Vec::new();
    let mut calls = 0usize;
    let deadline = Instant::now() + Duration::from_secs(20);

    while loops < 5 {
        assert!(
            calls < 500 && Instant::now() < deadline,
            "loop did not advance within bounded time/calls"
        );
        calls += 1;
        let buffer = render_next_frame(engine, WIDTH, HEIGHT);
        let brightness = mean_brightness(&buffer);
        assert!(brightness >= 10, "blank frame at Loop Boundary");
        assert!(brightness <= 250, "unexpected overbright frame");

        if let Some(prev) = previous {
            if brightness < prev {
                assert!(
                    prev >= 220 && brightness <= 25,
                    "visible jump at Loop Boundary: {prev} -> {brightness}"
                );
                // The first pass can drop one frame during VO initialization;
                // every completed loop after that must contain every frame.
                if loops > 0 {
                    frames_per_loop.push(frames_in_loop);
                }
                frames_in_loop = 0;
                loops += 1;
            } else {
                assert!(
                    brightness > prev,
                    "stalled or repeated frame: {prev} -> {brightness}"
                );
            }
        }
        frames_in_loop += 1;
        previous = Some(brightness);
    }

    assert_eq!(frames_per_loop.len(), 4);
    assert!(
        frames_per_loop.iter().all(|&n| n == FRAME_COUNT as usize),
        "inconsistent frames per loop: {frames_per_loop:?}"
    );
    unsafe { we_engine_destroy(engine) };
}

#[test]
fn resize_changes_render_dimensions() {
    let path = CString::new(fixture_clip_path().to_str().unwrap()).unwrap();
    let engine = create_engine(&path);

    let buffer = render_next_frame(engine, WIDTH, HEIGHT);
    assert!(mean_brightness(&buffer) > 10);

    assert_eq!(
        unsafe { we_engine_resize(engine, WIDTH * 2, HEIGHT * 2) },
        0
    );
    let buffer = render_next_frame(engine, WIDTH * 2, HEIGHT * 2);
    assert!(
        mean_brightness(&buffer) > 10,
        "resized frame should not be blank"
    );

    unsafe { we_engine_destroy(engine) };
}

#[test]
fn invalid_clip_is_rejected() {
    let path = CString::new("/nonexistent/wallpaper-clip.mp4").unwrap();
    assert!(unsafe { we_engine_create(path.as_ptr()) }.is_null());
}

#[test]
fn gl_abi_rejects_mismatched_or_missing_context() {
    let path = CString::new(fixture_clip_path().to_str().unwrap()).unwrap();
    let sw_engine = create_engine(&path);
    assert_eq!(
        unsafe { we_engine_render_gl(sw_engine, 0, 0, WIDTH, HEIGHT) },
        -1,
        "software engine must reject GL FBO rendering"
    );
    unsafe { we_engine_destroy(sw_engine) };

    assert!(
        unsafe { we_engine_create_gl(path.as_ptr(), None, ptr::null_mut(), ptr::null_mut()) }
            .is_null(),
        "GL engine requires a proc address resolver"
    );
}

#[test]
fn vertical_clip_covers_wide_surface_without_letterboxing() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/test-fixtures");
    fs::create_dir_all(&dir).unwrap();
    let clip = dir.join("vertical.mp4");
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
        .arg(&clip)
        .status()
        .unwrap();
    assert!(status.success());

    let path = CString::new(clip.to_str().unwrap()).unwrap();
    let engine = create_engine(&path);
    let buffer = render_next_frame(engine, WIDTH, HEIGHT);
    let (pixels, _) = buffer.as_chunks::<4>();
    let left_edge = pixels[0][0] as u32;
    assert!(
        left_edge > 200,
        "Cover Fit should fill the left edge, got brightness {left_edge}"
    );
    unsafe { we_engine_destroy(engine) };
}
