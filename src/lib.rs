use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::thread;
use std::time::{Duration, Instant};

use libmpv2::Mpv;
use libmpv2::render::{
    OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType, mpv_render_update,
};
use libmpv2_sys as mpv_sys;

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

struct ProcAddressResolver {
    get_proc_address: GetProcAddressFn,
    ctx: *mut c_void,
}

fn resolve_proc_address(ctx: &ProcAddressResolver, name: &str) -> *mut c_void {
    let Ok(name) = CString::new(name) else {
        return ptr::null_mut();
    };
    unsafe { (ctx.get_proc_address)(ctx.ctx, name.as_ptr()) }
}

struct MpvOwner(*mut Mpv);

impl MpvOwner {
    fn new(mpv: Mpv) -> Self {
        Self(Box::into_raw(Box::new(mpv)))
    }

    fn get(&self) -> &'static Mpv {
        unsafe { &*self.0 }
    }
}

impl Drop for MpvOwner {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { drop(Box::from_raw(self.0)) };
        }
    }
}

enum Backend {
    Sw {
        mpv: *mut mpv_sys::mpv_handle,
        render: *mut mpv_sys::mpv_render_context,
    },
    Gl {
        // Declared before `mpv` so the render context is freed first.
        render: RenderContext<'static>,
        mpv: MpvOwner,
    },
}

impl Drop for Backend {
    fn drop(&mut self) {
        if let Backend::Sw { mpv, render } = self {
            unsafe {
                if !(*render).is_null() {
                    mpv_sys::mpv_render_context_free(*render);
                }
                if !(*mpv).is_null() {
                    mpv_sys::mpv_terminate_destroy(*mpv);
                }
            }
        }
    }
}

struct Engine {
    backend: Backend,
    width: i32,
    height: i32,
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

fn load_clip_sw(mpv: *mut mpv_sys::mpv_handle, clip_path: &Path, flag: &CStr) -> bool {
    let Some(path) = path_to_cstring(clip_path) else {
        log_warn(&format!(
            "skipping {}: path contains NUL",
            clip_path.display()
        ));
        return false;
    };
    let mut args = [
        c"loadfile".as_ptr(),
        path.as_ptr(),
        flag.as_ptr(),
        ptr::null(),
    ];
    if unsafe { mpv_sys::mpv_command(mpv, args.as_mut_ptr()) } >= 0 {
        true
    } else {
        log_warn(&format!(
            "failed to load {}: libmpv rejected the file",
            clip_path.display()
        ));
        false
    }
}

fn get_int64_sw(mpv: *mut mpv_sys::mpv_handle, name: &CStr) -> Option<i64> {
    let mut value = 0i64;
    let rc = unsafe {
        mpv_sys::mpv_get_property(
            mpv,
            name.as_ptr(),
            mpv_sys::mpv_format_MPV_FORMAT_INT64,
            &mut value as *mut _ as *mut c_void,
        )
    };
    (rc >= 0).then_some(value)
}

fn wait_for_video_dimensions_sw(
    mpv: *mut mpv_sys::mpv_handle,
    timeout: Duration,
) -> Option<(i32, i32)> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let (Some(w), Some(h)) = (
            get_int64_sw(mpv, c"video-params/w"),
            get_int64_sw(mpv, c"video-params/h"),
        ) && w > 0
            && h > 0
        {
            return Some((w as i32, h as i32));
        }
        thread::sleep(Duration::from_millis(1));
    }
    None
}

fn load_clip(mpv: &Mpv, clip_path: &Path, flag: &str) -> bool {
    let Some(path) = clip_path.to_str() else {
        log_warn(&format!(
            "skipping {}: path is not valid UTF-8",
            clip_path.display()
        ));
        return false;
    };
    match mpv.command("loadfile", &[path, flag]) {
        Ok(()) => true,
        Err(err) => {
            log_warn(&format!("failed to load {}: {err}", clip_path.display()));
            false
        }
    }
}

fn wait_for_video_dimensions(mpv: &Mpv, timeout: Duration) -> Option<(i32, i32)> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let (Ok(w), Ok(h)) = (
            mpv.get_property::<i64>("video-params/w"),
            mpv.get_property::<i64>("video-params/h"),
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
    let mpv = match Mpv::with_initializer(|init| {
        init.set_option("config", "no")?;
        init.set_option("vo", "null")?;
        init.set_option("ao", "null")?;
        init.set_option("msg-level", "all=warn")?;
        Ok(())
    }) {
        Ok(mpv) => mpv,
        Err(err) => {
            log_warn(&format!("probe: mpv initialization failed: {err}"));
            return Vec::new();
        }
    };

    let mut playable = Vec::new();
    for clip in clips {
        if !load_clip(&mpv, clip, "replace") {
            continue;
        }
        if wait_for_video_dimensions(&mpv, PROBE_TIMEOUT).is_some() {
            playable.push(clip);
        } else {
            log_warn(&format!(
                "skipping {}: no decodable video stream",
                clip.display()
            ));
        }
    }
    playable
}

fn destroy_sw(mpv: *mut mpv_sys::mpv_handle, render: *mut mpv_sys::mpv_render_context) {
    unsafe {
        if !render.is_null() {
            mpv_sys::mpv_render_context_free(render);
        }
        if !mpv.is_null() {
            mpv_sys::mpv_terminate_destroy(mpv);
        }
    }
}

fn create_sw_engine(playable: &[&PathBuf], mute: bool) -> Option<(Backend, i32, i32)> {
    let mpv = unsafe { mpv_sys::mpv_create() };
    if mpv.is_null() {
        log_warn("mpv_create failed");
        return None;
    }

    let mute_value = if mute { c"yes" } else { c"no" };
    let options: Vec<(&CStr, &CStr)> = vec![
        (c"config", c"no"),
        (c"vo", c"libmpv"),
        (c"loop-file", c"no"),
        (c"merge-files", c"yes"),
        (c"loop-playlist", c"inf"),
        (c"mute", mute_value),
        (c"panscan", c"1.0"),
        (c"hwdec", c"auto-safe"),
        (c"msg-level", c"all=warn"),
        (c"ao", c"null"),
    ];
    for (name, value) in options {
        if unsafe { mpv_sys::mpv_set_property_string(mpv, name.as_ptr(), value.as_ptr()) } < 0 {
            log_warn(&format!("failed to set {}", name.to_string_lossy()));
            destroy_sw(mpv, ptr::null_mut());
            return None;
        }
    }

    // The render context must exist before mpv_initialize so libmpv does not
    // fall back to opening its own window.
    let mut render: *mut mpv_sys::mpv_render_context = ptr::null_mut();
    let api_type = c"sw";
    let mut params = [
        mpv_sys::mpv_render_param {
            type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
            data: api_type.as_ptr() as *mut c_void,
        },
        mpv_sys::mpv_render_param {
            type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
            data: ptr::null_mut(),
        },
    ];
    if unsafe { mpv_sys::mpv_render_context_create(&mut render, mpv, params.as_mut_ptr()) } < 0 {
        log_warn("mpv_render_context_create (sw) failed");
        destroy_sw(mpv, render);
        return None;
    }
    if unsafe { mpv_sys::mpv_initialize(mpv) } < 0 {
        log_warn("mpv_initialize failed");
        destroy_sw(mpv, render);
        return None;
    }

    // Merged repeated entries avoid the seek (and held last frame) that
    // --loop-playlist=inf introduces at every cycle boundary. A single clip
    // reduces to MERGED_REPEATS copies; multiple clips repeat the sorted
    // sequence so every transition, including the last clip back to the
    // first, stays gapless.
    let cycles = (MERGED_REPEATS / playable.len()).max(1);
    let total_entries = cycles * playable.len();

    if !load_clip_sw(mpv, playable[0], c"replace") {
        destroy_sw(mpv, render);
        return None;
    }
    for index in 1..total_entries {
        if !load_clip_sw(mpv, playable[index % playable.len()], c"append") {
            destroy_sw(mpv, render);
            return None;
        }
    }

    let Some((width, height)) = wait_for_video_dimensions_sw(mpv, Duration::from_secs(3)) else {
        log_warn("timed out waiting for video dimensions");
        destroy_sw(mpv, render);
        return None;
    };
    Some((Backend::Sw { mpv, render }, width, height))
}

fn create_gl_render_context(
    mpv: &'static Mpv,
    get_proc_address: GetProcAddressFn,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
) -> Option<RenderContext<'static>> {
    let init_params = OpenGLInitParams {
        get_proc_address: resolve_proc_address,
        ctx: ProcAddressResolver {
            get_proc_address,
            ctx: get_proc_address_ctx,
        },
    };
    let mut params = vec![
        RenderParam::ApiType(RenderParamApiType::OpenGl),
        RenderParam::InitParams(init_params),
    ];
    if !wl_display.is_null() {
        params.push(RenderParam::WaylandDisplay(wl_display as *const c_void));
    }
    match mpv.create_render_context(params) {
        Ok(render) => Some(render),
        Err(err) => {
            log_warn(&format!("mpv_render_context_create failed: {err}"));
            None
        }
    }
}

fn create_gl_engine(
    playable: &[&PathBuf],
    mute: bool,
    get_proc_address: GetProcAddressFn,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
) -> Option<(Backend, i32, i32)> {
    let mute_value = if mute { "yes" } else { "no" };
    let mut options: Vec<(&str, &str)> = vec![
        ("config", "no"),
        ("vo", "libmpv"),
        ("loop-file", "no"),
        ("merge-files", "yes"),
        ("loop-playlist", "inf"),
        ("mute", mute_value),
        ("panscan", "1.0"),
        ("hwdec", "auto-safe"),
        ("msg-level", "all=warn"),
    ];
    // Muted playback discards audio; an unmuted GL engine uses mpv's default
    // audio output so mute=false is audible.
    if mute {
        options.push(("ao", "null"));
    }
    let mpv = match Mpv::with_initializer(|init| {
        for (name, value) in &options {
            init.set_option(name, *value)?;
        }
        Ok(())
    }) {
        Ok(mpv) => mpv,
        Err(err) => {
            log_warn(&format!("mpv initialization failed: {err}"));
            return None;
        }
    };
    let mpv = MpvOwner::new(mpv);

    let render = create_gl_render_context(
        mpv.get(),
        get_proc_address,
        get_proc_address_ctx,
        wl_display,
    )?;

    let cycles = (MERGED_REPEATS / playable.len()).max(1);
    let total_entries = cycles * playable.len();

    if !load_clip(mpv.get(), playable[0], "replace") {
        return None;
    }
    for index in 1..total_entries {
        if !load_clip(mpv.get(), playable[index % playable.len()], "append") {
            return None;
        }
    }

    let Some((width, height)) = wait_for_video_dimensions(mpv.get(), Duration::from_secs(3)) else {
        log_warn("timed out waiting for video dimensions");
        return None;
    };
    Some((Backend::Gl { render, mpv }, width, height))
}

fn destroy_engine(engine: *mut Engine) {
    if engine.is_null() {
        return;
    }
    unsafe { drop(Box::from_raw(engine)) };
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

    let (backend, width, height) = if gl {
        let Some(get_proc_address) = get_proc_address else {
            log_warn("GL engine requires a proc address resolver");
            return ptr::null_mut();
        };
        match create_gl_engine(
            &playable,
            mute,
            get_proc_address,
            get_proc_address_ctx,
            wl_display,
        ) {
            Some(created) => created,
            None => return ptr::null_mut(),
        }
    } else {
        match create_sw_engine(&playable, mute) {
            Some(created) => created,
            None => return ptr::null_mut(),
        }
    };

    Box::into_raw(Box::new(Engine {
        backend,
        width,
        height,
    })) as *mut c_void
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
    let Backend::Sw { render, .. } = &engine.backend else {
        return -1;
    };
    let render_ctx = *render;
    let required = (engine.width as usize) * (engine.height as usize) * 4;
    if required == 0 || buffer_len < required {
        return -1;
    }

    unsafe {
        if mpv_sys::mpv_render_context_update(render_ctx)
            & (mpv_sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64)
            == 0
        {
            return 1;
        }

        let size = [engine.width, engine.height];
        let format = c"rgb0";
        let stride = (engine.width as usize) * 4;
        let mut params = [
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_SIZE,
                data: size.as_ptr() as *mut c_void,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_FORMAT,
                data: format.as_ptr() as *mut c_void,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_STRIDE,
                data: (&stride as *const usize) as *mut c_void,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_SW_POINTER,
                data: buffer as *mut c_void,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if mpv_sys::mpv_render_context_render(render_ctx, params.as_mut_ptr()) < 0 {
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
    let _ = internal_format;
    if engine.is_null() || width <= 0 || height <= 0 {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    let Backend::Gl { render, .. } = &engine.backend else {
        return -1;
    };

    match render.update() {
        Ok(flags) if flags & mpv_render_update::Frame == 0 => return 1,
        Ok(_) => {}
        Err(_) => return -1,
    }
    if render
        .render::<ProcAddressResolver>(fbo, width, height, false)
        .is_err()
    {
        return -1;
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
    match &engine.backend {
        Backend::Sw { mpv, .. } => {
            let value = unsafe { mpv_sys::mpv_get_property_string(*mpv, c"mute".as_ptr()) };
            if value.is_null() {
                return 1;
            }
            let muted = unsafe { CStr::from_ptr(value).to_bytes() == b"yes" };
            unsafe { mpv_sys::mpv_free(value as *mut c_void) };
            i32::from(muted)
        }
        Backend::Gl { mpv, .. } => match mpv.get().get_property::<bool>("mute") {
            Ok(muted) => i32::from(muted),
            Err(_) => 1,
        },
    }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_destroy(engine: *mut c_void) {
    destroy_engine(engine as *mut Engine);
}
