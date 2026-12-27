use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

const MPV_FORMAT_INT64: i32 = 4;
const MPV_RENDER_PARAM_INVALID: i32 = 0;
const MPV_RENDER_PARAM_API_TYPE: i32 = 1;
const MPV_RENDER_PARAM_OPENGL_INIT_PARAMS: i32 = 2;
const MPV_RENDER_PARAM_OPENGL_FBO: i32 = 3;
const MPV_RENDER_PARAM_WL_DISPLAY: i32 = 9;
const MPV_RENDER_PARAM_SW_SIZE: i32 = 17;
const MPV_RENDER_PARAM_SW_FORMAT: i32 = 18;
const MPV_RENDER_PARAM_SW_STRIDE: i32 = 19;
const MPV_RENDER_PARAM_SW_POINTER: i32 = 20;
const MPV_RENDER_UPDATE_FRAME: u64 = 1;

// Merged repeats give an exact-frame loop without --loop-file=inf's seek,
// which drops the first frame on every repeat.
const MERGED_REPEATS: usize = 1000;
const PROBE_TIMEOUT: Duration = Duration::from_millis(750);
const DEFAULT_CONFIG_RELATIVE: &str = ".config/wallpaper_engine/config";

const SUPPORTED_EXTENSIONS: &[&str] = &[
    "3g2", "3gp", "asf", "avi", "f4v", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg",
    "ogm", "ogv", "rmvb", "ts", "vob", "webm", "wmv",
];

type GetProcAddressFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;

#[derive(Clone, Copy)]
#[repr(C)]
struct MpvRenderParam {
    kind: i32,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenglInitParams {
    get_proc_address: Option<GetProcAddressFn>,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct MpvOpenglFbo {
    fbo: i32,
    w: i32,
    h: i32,
    internal_format: i32,
}

#[link(name = "mpv")]
unsafe extern "C" {
    fn mpv_create() -> *mut c_void;
    fn mpv_initialize(ctx: *mut c_void) -> i32;
    fn mpv_terminate_destroy(ctx: *mut c_void);
    fn mpv_set_property_string(ctx: *mut c_void, name: *const c_char, value: *const c_char) -> i32;
    fn mpv_get_property(
        ctx: *mut c_void,
        name: *const c_char,
        format: i32,
        out: *mut c_void,
    ) -> i32;
    fn mpv_get_property_string(ctx: *mut c_void, name: *const c_char) -> *mut c_char;
    fn mpv_free(data: *mut c_void);
    fn mpv_command(ctx: *mut c_void, args: *const *const c_char) -> i32;
    fn mpv_render_context_create(
        res: *mut *mut c_void,
        mpv: *mut c_void,
        params: *const MpvRenderParam,
    ) -> i32;
    fn mpv_render_context_free(ctx: *mut c_void);
    fn mpv_render_context_update(ctx: *mut c_void) -> u64;
    fn mpv_render_context_render(ctx: *mut c_void, params: *const MpvRenderParam) -> i32;
}

struct Engine {
    mpv: *mut c_void,
    render: *mut c_void,
    width: i32,
    height: i32,
    gl: bool,
}

struct Config {
    clip_dir: Option<PathBuf>,
    mute: bool,
}

fn log_warn(message: &str) {
    eprintln!("wallpaper_engine: {message}");
}

fn default_config_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|home| PathBuf::from(home).join(DEFAULT_CONFIG_RELATIVE))
}

fn expand_home(value: &str) -> PathBuf {
    if let Some(rest) = value.strip_prefix("~/")
        && let Some(home) = std::env::var_os("HOME")
    {
        return PathBuf::from(home).join(rest);
    }
    PathBuf::from(value)
}

fn load_config(path: &Path) -> Config {
    let mut config = Config {
        clip_dir: None,
        mute: true,
    };
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(err) => {
            log_warn(&format!("cannot read config {}: {err}", path.display()));
            return config;
        }
    };
    for (index, line) in content.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            log_warn(&format!(
                "malformed config line {} in {}: missing '='",
                index + 1,
                path.display()
            ));
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        match key {
            "clip_dir" => {
                if value.is_empty() {
                    log_warn("clip_dir is empty in config");
                } else {
                    config.clip_dir = Some(expand_home(value));
                }
            }
            "mute" => match value {
                "false" | "no" | "0" => config.mute = false,
                "true" | "yes" | "1" => config.mute = true,
                _ => log_warn(&format!(
                    "invalid mute value '{value}' in {} (expected true or false); defaulting to muted",
                    path.display()
                )),
            },
            _ => log_warn(&format!("unknown config key '{key}' in {}", path.display())),
        }
    }
    config
}

fn scan_clip_folder(dir: &Path) -> Vec<PathBuf> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            log_warn(&format!("cannot open Clip Folder {}: {err}", dir.display()));
            return Vec::new();
        }
    };
    let mut clips = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if !path.is_file() {
            log_warn(&format!("skipping {name}: not a regular file"));
            continue;
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
            log_warn(&format!("skipping {name}: unsupported extension '.{ext}'"));
            continue;
        }
        clips.push(path);
    }
    clips.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    clips
}

fn spec_from_config(config_path: *const c_char) -> (Vec<PathBuf>, bool) {
    let path = if config_path.is_null() {
        let Some(path) = default_config_path() else {
            log_warn("HOME is not set; cannot locate config");
            return (Vec::new(), true);
        };
        path
    } else {
        let value = unsafe { CStr::from_ptr(config_path) };
        if value.to_bytes().is_empty() {
            let Some(path) = default_config_path() else {
                log_warn("HOME is not set; cannot locate config");
                return (Vec::new(), true);
            };
            path
        } else {
            PathBuf::from(OsStr::from_bytes(value.to_bytes()))
        }
    };

    let config = load_config(&path);
    let Some(dir) = config.clip_dir else {
        log_warn(&format!(
            "no clip_dir configured in {}; leaving render surface transparent",
            path.display()
        ));
        return (Vec::new(), config.mute);
    };
    let clips = scan_clip_folder(&dir);
    if clips.is_empty() {
        log_warn(&format!(
            "no candidate Wallpaper Clips in {}; leaving render surface transparent",
            dir.display()
        ));
    }
    (clips, config.mute)
}

fn path_to_cstring(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

fn set_option(mpv: *mut c_void, name: &CStr, value: &CStr) -> bool {
    unsafe { mpv_set_property_string(mpv, name.as_ptr(), value.as_ptr()) >= 0 }
}

fn get_int64(mpv: *mut c_void, name: &CStr) -> Option<i64> {
    let mut value = 0i64;
    let rc = unsafe {
        mpv_get_property(
            mpv,
            name.as_ptr(),
            MPV_FORMAT_INT64,
            &mut value as *mut _ as *mut c_void,
        )
    };
    (rc >= 0).then_some(value)
}

fn load_clip(mpv: *mut c_void, clip_path: &CStr, flag: &CStr) -> bool {
    let args = [
        c"loadfile".as_ptr(),
        clip_path.as_ptr(),
        flag.as_ptr(),
        ptr::null(),
    ];
    unsafe { mpv_command(mpv, args.as_ptr()) >= 0 }
}

fn wait_for_video_dimensions(mpv: *mut c_void, timeout: Duration) -> Option<(i32, i32)> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let (Some(w), Some(h)) = (
            get_int64(mpv, c"video-params/w"),
            get_int64(mpv, c"video-params/h"),
        ) && w > 0
            && h > 0
        {
            return Some((w as i32, h as i32));
        }
        thread::sleep(Duration::from_millis(1));
    }
    None
}

fn probe_clips(clips: &[PathBuf]) -> Vec<&PathBuf> {
    unsafe {
        let mpv = mpv_create();
        if mpv.is_null() {
            log_warn("probe: mpv_create failed");
            return Vec::new();
        }
        let options = [
            (c"config", c"no"),
            (c"vo", c"null"),
            (c"ao", c"null"),
            (c"msg-level", c"all=warn"),
        ];
        for (name, value) in options {
            if !set_option(mpv, name, value) {
                log_warn(&format!("probe: failed to set {}", name.to_string_lossy()));
                mpv_terminate_destroy(mpv);
                return Vec::new();
            }
        }
        if mpv_initialize(mpv) < 0 {
            log_warn("probe: mpv_initialize failed");
            mpv_terminate_destroy(mpv);
            return Vec::new();
        }

        let mut playable = Vec::new();
        for clip in clips {
            let Some(cpath) = path_to_cstring(clip) else {
                log_warn(&format!("skipping {}: path contains NUL", clip.display()));
                continue;
            };
            if !load_clip(mpv, &cpath, c"replace") {
                log_warn(&format!(
                    "skipping {}: libmpv rejected the file",
                    clip.display()
                ));
                continue;
            }
            if wait_for_video_dimensions(mpv, PROBE_TIMEOUT).is_some() {
                playable.push(clip);
            } else {
                log_warn(&format!(
                    "skipping {}: no decodable video stream",
                    clip.display()
                ));
            }
        }
        mpv_terminate_destroy(mpv);
        playable
    }
}

fn cleanup(mpv: *mut c_void, render: *mut c_void) {
    unsafe {
        if !render.is_null() {
            mpv_render_context_free(render);
        }
        if !mpv.is_null() {
            mpv_terminate_destroy(mpv);
        }
    }
}

fn destroy_engine(engine: *mut Engine) {
    if engine.is_null() {
        return;
    }
    unsafe {
        let engine = Box::from_raw(engine);
        cleanup(engine.mpv, engine.render);
    }
}

unsafe fn create_engine(
    clips: &[PathBuf],
    mute: bool,
    gl: bool,
    get_proc_address: Option<GetProcAddressFn>,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
) -> *mut c_void {
    let playable = probe_clips(clips);
    if playable.is_empty() {
        log_warn("no playable Wallpaper Clips found; leaving render surface transparent");
        return ptr::null_mut();
    }

    unsafe {
        let mpv = mpv_create();
        if mpv.is_null() {
            log_warn("mpv_create failed");
            return ptr::null_mut();
        }

        let mute_value = if mute { c"yes" } else { c"no" };
        let mut options: Vec<(&CStr, &CStr)> = vec![
            (c"config", c"no"),
            (c"vo", c"libmpv"),
            (c"loop-file", c"no"),
            (c"merge-files", c"yes"),
            (c"loop-playlist", c"inf"),
            (c"mute", mute_value),
            (c"panscan", c"1.0"),
            (c"hwdec", c"auto-safe"),
            (c"msg-level", c"all=warn"),
        ];
        // Headless sw engines and muted playback discard audio; an unmuted GL
        // engine uses mpv's default audio output so mute=false is audible.
        if mute || !gl {
            options.push((c"ao", c"null"));
        }
        for (name, value) in options {
            if !set_option(mpv, name, value) {
                log_warn(&format!("failed to set {}", name.to_string_lossy()));
                cleanup(mpv, ptr::null_mut());
                return ptr::null_mut();
            }
        }

        // The render context must exist before video initialization so libmpv
        // does not fall back to opening its own window.
        let mut render = ptr::null_mut();
        let api_type = if gl { c"opengl" } else { c"sw" };
        let init_params = MpvOpenglInitParams {
            get_proc_address,
            get_proc_address_ctx,
        };
        let mut params = [MpvRenderParam {
            kind: MPV_RENDER_PARAM_INVALID,
            data: ptr::null_mut(),
        }; 4];
        params[0] = MpvRenderParam {
            kind: MPV_RENDER_PARAM_API_TYPE,
            data: api_type.as_ptr() as *mut c_void,
        };
        let mut count = 1;
        if gl {
            params[count] = MpvRenderParam {
                kind: MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
                data: (&init_params as *const MpvOpenglInitParams) as *mut c_void,
            };
            count += 1;
            if !wl_display.is_null() {
                params[count] = MpvRenderParam {
                    kind: MPV_RENDER_PARAM_WL_DISPLAY,
                    data: wl_display,
                };
                count += 1;
            }
        }
        params[count] = MpvRenderParam {
            kind: MPV_RENDER_PARAM_INVALID,
            data: ptr::null_mut(),
        };
        if mpv_render_context_create(&mut render, mpv, params.as_ptr()) < 0 {
            log_warn("mpv_render_context_create failed");
            cleanup(mpv, render);
            return ptr::null_mut();
        }

        if mpv_initialize(mpv) < 0 {
            log_warn("mpv_initialize failed");
            cleanup(mpv, render);
            return ptr::null_mut();
        }

        // Merged repeated entries avoid the seek (and held last frame) that
        // --loop-playlist=inf introduces at every cycle boundary. A single clip
        // reduces to MERGED_REPEATS copies; multiple clips repeat the sorted
        // sequence so every transition, including the last clip back to the
        // first, stays gapless.
        let cycles = (MERGED_REPEATS / playable.len()).max(1);
        let total_entries = cycles * playable.len();
        let Some(first) = path_to_cstring(playable[0]) else {
            cleanup(mpv, render);
            return ptr::null_mut();
        };

        if !load_clip(mpv, &first, c"replace") {
            log_warn(&format!("failed to load {}", first.to_string_lossy()));
            cleanup(mpv, render);
            return ptr::null_mut();
        }
        for index in 1..total_entries {
            let Some(cpath) = path_to_cstring(playable[index % playable.len()]) else {
                continue;
            };
            if !load_clip(mpv, &cpath, c"append") {
                log_warn(&format!("failed to append {}", cpath.to_string_lossy()));
                cleanup(mpv, render);
                return ptr::null_mut();
            }
        }

        let Some((width, height)) = wait_for_video_dimensions(mpv, Duration::from_secs(3)) else {
            log_warn("timed out waiting for video dimensions");
            cleanup(mpv, render);
            return ptr::null_mut();
        };
        Box::into_raw(Box::new(Engine {
            mpv,
            render,
            width,
            height,
            gl,
        })) as *mut c_void
    }
}

/// # Safety
/// `clip_path` must be a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create(clip_path: *const c_char) -> *mut c_void {
    if clip_path.is_null() {
        return ptr::null_mut();
    }
    let clip_path = unsafe { CStr::from_ptr(clip_path) };
    if clip_path.to_bytes().is_empty() {
        return ptr::null_mut();
    }
    let clip = PathBuf::from(OsStr::from_bytes(clip_path.to_bytes()));
    unsafe { create_engine(&[clip], true, false, None, ptr::null_mut(), ptr::null_mut()) }
}

/// # Safety
/// `clip_path` must be a valid NUL-terminated C string. `get_proc_address` must
/// resolve OpenGL functions for the currently current GL context, and
/// `wl_display`, if non-null, must stay valid for the engine's lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create_gl(
    clip_path: *const c_char,
    get_proc_address: Option<GetProcAddressFn>,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
) -> *mut c_void {
    if clip_path.is_null() || get_proc_address.is_none() {
        return ptr::null_mut();
    }
    let clip_path = unsafe { CStr::from_ptr(clip_path) };
    if clip_path.to_bytes().is_empty() {
        return ptr::null_mut();
    }
    let clip = PathBuf::from(OsStr::from_bytes(clip_path.to_bytes()));
    unsafe {
        create_engine(
            &[clip],
            true,
            true,
            get_proc_address,
            get_proc_address_ctx,
            wl_display,
        )
    }
}

/// # Safety
/// `config_path`, if non-null, must be a valid NUL-terminated C string. A null
/// or empty path selects `~/.config/wallpaper_engine/config`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create_from_config(config_path: *const c_char) -> *mut c_void {
    let (clips, mute) = spec_from_config(config_path);
    unsafe { create_engine(&clips, mute, false, None, ptr::null_mut(), ptr::null_mut()) }
}

/// # Safety
/// `config_path`, if non-null, must be a valid NUL-terminated C string. A null
/// or empty path selects `~/.config/wallpaper_engine/config`. `get_proc_address`
/// must resolve OpenGL functions for the currently current GL context, and
/// `wl_display`, if non-null, must stay valid for the engine's lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create_from_config_gl(
    config_path: *const c_char,
    get_proc_address: Option<GetProcAddressFn>,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
) -> *mut c_void {
    if get_proc_address.is_none() {
        return ptr::null_mut();
    }
    let (clips, mute) = spec_from_config(config_path);
    unsafe {
        create_engine(
            &clips,
            mute,
            true,
            get_proc_address,
            get_proc_address_ctx,
            wl_display,
        )
    }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_resize(engine: *mut c_void, width: i32, height: i32) -> i32 {
    if engine.is_null() || width <= 0 || height <= 0 {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    engine.width = width;
    engine.height = height;
    0
}

/// # Safety
/// `engine` must be a live handle and `buffer` must be writable for `buffer_len`
/// bytes. Returns 0 when a frame was rendered, 1 when no new frame is ready,
/// and -1 on error.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_render(
    engine: *mut c_void,
    buffer: *mut u8,
    buffer_len: usize,
) -> i32 {
    if engine.is_null() || buffer.is_null() {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    if engine.gl {
        return -1;
    }
    let required = (engine.width as usize) * (engine.height as usize) * 4;
    if required == 0 || buffer_len < required {
        return -1;
    }

    unsafe {
        if mpv_render_context_update(engine.render) & MPV_RENDER_UPDATE_FRAME == 0 {
            return 1;
        }

        let size = [engine.width, engine.height];
        let format = c"rgb0";
        let stride = (engine.width as usize) * 4;
        let params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_FORMAT,
                data: format.as_ptr() as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_STRIDE,
                data: (&stride as *const usize) as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_SW_POINTER,
                data: buffer as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if mpv_render_context_render(engine.render, params.as_ptr()) < 0 {
            return -1;
        }
    }
    0
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create_gl`, and an
/// OpenGL context must be current on the calling thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_render_gl(
    engine: *mut c_void,
    fbo: i32,
    internal_format: i32,
    width: i32,
    height: i32,
) -> i32 {
    if engine.is_null() || width <= 0 || height <= 0 {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    if !engine.gl {
        return -1;
    }

    unsafe {
        if mpv_render_context_update(engine.render) & MPV_RENDER_UPDATE_FRAME == 0 {
            return 1;
        }

        let target = MpvOpenglFbo {
            fbo,
            w: width,
            h: height,
            internal_format,
        };
        let params = [
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&target as *const MpvOpenglFbo) as *mut c_void,
            },
            MpvRenderParam {
                kind: MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if mpv_render_context_render(engine.render, params.as_ptr()) < 0 {
            return -1;
        }
    }
    0
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_is_muted(engine: *mut c_void) -> i32 {
    if engine.is_null() {
        return 1;
    }
    let engine = unsafe { &*(engine as *const Engine) };
    unsafe {
        let value = mpv_get_property_string(engine.mpv, c"mute".as_ptr());
        if value.is_null() {
            return 1;
        }
        let muted = CStr::from_ptr(value).to_bytes() == b"yes";
        mpv_free(value as *mut c_void);
        i32::from(muted)
    }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_destroy(engine: *mut c_void) {
    destroy_engine(engine as *mut Engine);
}
