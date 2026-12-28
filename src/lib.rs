use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use libmpv2::Mpv;
use libmpv2_sys as mpv_sys;
use serde::{Deserialize, Serialize};

pub mod ui;

// Merged repeats give an exact-frame loop without --loop-file=inf's seek,
// which drops the first frame on every repeat.
const MERGED_REPEATS: usize = 1000;
const PROBE_TIMEOUT: Duration = Duration::from_millis(750);
const CONFIG_POLL_INTERVAL: Duration = Duration::from_millis(500);
const DEFAULT_CONFIG_RELATIVE: &str = ".config/wallpaper_engine/config";

const SUPPORTED_EXTENSIONS: &[&str] = &[
    "3g2", "3gp", "asf", "avi", "f4v", "flv", "m2ts", "m4v", "mkv", "mov", "mp4", "mpeg", "mpg",
    "ogm", "ogv", "rmvb", "ts", "vob", "webm", "wmv",
];

type GetProcAddressFn = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;

struct GlContext {
    get_proc_address: GetProcAddressFn,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
}

#[derive(Clone, Copy)]
struct Dimensions {
    width: i32,
    height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FitMode {
    Cover,
}

impl FitMode {
    // panscan zooms the **Wallpaper Clip** to fill the render target and crops
    // the overflow, which is **Cover Fit**.
    fn panscan(self) -> &'static str {
        match self {
            FitMode::Cover => "1.0",
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            FitMode::Cover => "cover",
        }
    }
}

struct Engine {
    mpv: *mut mpv_sys::mpv_handle,
    render: *mut mpv_sys::mpv_render_context,
    gl: bool,
    dimensions: Dimensions,
    config_path: Option<PathBuf>,
    config_mtime: Option<SystemTime>,
    last_config_poll: Instant,
    clips: Vec<PathBuf>,
    skipped_files: Vec<String>,
    playable_clip_count: usize,
    mute: bool,
    fit_mode: FitMode,
    playing: bool,
}

impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            if !self.render.is_null() {
                mpv_sys::mpv_render_context_free(self.render);
            }
            if !self.mpv.is_null() {
                mpv_sys::mpv_terminate_destroy(self.mpv);
            }
        }
    }
}

impl Engine {
    fn reload_config_if_changed(&mut self) {
        if self.last_config_poll.elapsed() < CONFIG_POLL_INTERVAL {
            return;
        }
        self.last_config_poll = Instant::now();
        let Some(path) = self.config_path.as_deref() else {
            return;
        };
        // A config that vanished keeps the running Engine Configuration; one
        // that reappears with a new mtime reloads as usual.
        let Ok(modified) = fs::metadata(path).and_then(|meta| meta.modified()) else {
            return;
        };
        if Some(modified) == self.config_mtime {
            return;
        }
        self.config_mtime = Some(modified);
        log_warn(&format!("config {} changed; reloading", path.display()));
        let config = load_config(path);
        let scan = clips_from_config(path, &config);
        self.apply_config(config, scan);
    }

    fn apply_config(&mut self, config: Config, scan: ClipScan) {
        if config.mute != self.mute {
            self.mute = config.mute;
            let value = if config.mute { "yes" } else { "no" };
            if !set_option_string(self.mpv, "mute", value) {
                log_warn("failed to apply mute on config reload");
            }
        }
        if config.fit_mode != self.fit_mode {
            self.fit_mode = config.fit_mode;
            if !set_option_string(self.mpv, "panscan", config.fit_mode.panscan()) {
                log_warn("failed to apply fit_mode on config reload");
            }
        }
        // Refresh **Engine Status** from the latest scan and probe even when
        // the resolved **Wallpaper Clip** list is unchanged, so fixing a
        // corrupt clip or adding an unsupported file updates the UI.
        let clips_changed = scan.clips != self.clips;
        let (playable, probe_skipped) = probe_clips(&scan.clips);
        self.skipped_files = merge_skipped(scan.skipped, probe_skipped);
        self.playable_clip_count = playable.len();
        // A **Wallpaper Playlist** rebuild re-probes the **Clip Folder** and
        // re-issues the merged repeats, so it only runs when the resolved clip
        // list actually changed; a **Mute** or **Fit Mode** edit leaves
        // playback uninterrupted.
        if clips_changed {
            self.playing = apply_playlist(self.mpv, &playable);
            self.clips = scan.clips;
        }
    }

    fn reload_and_has_frame(&mut self) -> bool {
        self.reload_config_if_changed();
        unsafe {
            mpv_sys::mpv_render_context_update(self.render)
                & (mpv_sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64)
                != 0
        }
    }

    fn status(&self) -> ui::EngineStatus {
        ui::EngineStatus {
            playable_clip_count: self.playable_clip_count,
            skipped_files: self.skipped_files.clone(),
            current_clip: self.current_clip(),
        }
    }

    fn current_clip(&self) -> Option<String> {
        if !self.playing {
            return None;
        }
        get_string(self.mpv, c"path")
    }
}

fn get_string(mpv: *mut mpv_sys::mpv_handle, name: &CStr) -> Option<String> {
    let value = unsafe { mpv_sys::mpv_get_property_string(mpv, name.as_ptr()) };
    if value.is_null() {
        return None;
    }
    let text = unsafe { CStr::from_ptr(value) }
        .to_string_lossy()
        .into_owned();
    unsafe { mpv_sys::mpv_free(value as *mut c_void) };
    (!text.is_empty()).then_some(text)
}

struct Config {
    clip_dir: Option<PathBuf>,
    mute: bool,
    fit_mode: FitMode,
}

pub fn log_warn(message: &str) {
    eprintln!("wallpaper_engine: {message}");
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

pub fn default_config_path() -> Option<PathBuf> {
    home_dir().map(|home| home.join(DEFAULT_CONFIG_RELATIVE))
}

/// The persisted **Engine Configuration** exchanged with the **Engine Settings UI**.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct EngineConfiguration {
    pub clip_dir: Option<String>,
    pub mute: bool,
    pub fit_mode: FitMode,
}

/// Reads the **Engine Configuration** from `path`, applying defaults for
/// missing values.
pub fn read_engine_configuration(path: &Path) -> EngineConfiguration {
    let config = load_config(path);
    EngineConfiguration {
        clip_dir: config
            .clip_dir
            .map(|dir| dir.to_string_lossy().into_owned()),
        mute: config.mute,
        fit_mode: config.fit_mode,
    }
}

/// Writes the **Engine Configuration** to `path` atomically: a temporary file
/// in the same directory is renamed over the destination.
pub fn write_engine_configuration(path: &Path, config: &EngineConfiguration) -> Result<(), String> {
    if let Some(clip_dir) = &config.clip_dir
        && (clip_dir.contains('\n') || clip_dir.contains('\r'))
    {
        return Err("clip_dir must be a single line".to_string());
    }
    let mut contents = String::new();
    if let Some(clip_dir) = &config.clip_dir {
        contents.push_str(&format!("clip_dir={clip_dir}\n"));
    }
    contents.push_str(&format!("mute={}\n", config.mute));
    contents.push_str(&format!("fit_mode={}\n", config.fit_mode.as_str()));
    atomic_write(path, contents.as_bytes())
}

fn atomic_write(path: &Path, contents: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create config directory {}: {err}", parent.display()))?;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let mut temp_name = path.as_os_str().to_os_string();
    temp_name.push(format!(".tmp.{}.{nonce}", std::process::id()));
    let temp_path = PathBuf::from(temp_name);
    if let Err(err) = fs::write(&temp_path, contents) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("cannot write {}: {err}", temp_path.display()));
    }
    if let Err(err) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(format!("cannot replace {}: {err}", path.display()));
    }
    Ok(())
}

pub fn expand_home(value: &str) -> PathBuf {
    if (value == "~" || value.starts_with("~/"))
        && let Some(home) = home_dir()
    {
        return match value.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => home,
        };
    }
    PathBuf::from(value)
}

fn load_config(path: &Path) -> Config {
    let mut config = Config {
        clip_dir: None,
        mute: true,
        fit_mode: FitMode::Cover,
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
            "fit_mode" => match value {
                "cover" => config.fit_mode = FitMode::Cover,
                _ => log_warn(&format!(
                    "invalid fit_mode value '{value}' in {} (expected cover); defaulting to cover",
                    path.display()
                )),
            },
            _ => log_warn(&format!("unknown config key '{key}' in {}", path.display())),
        }
    }
    config
}

#[derive(Default)]
struct ClipScan {
    clips: Vec<PathBuf>,
    skipped: Vec<String>,
}

fn skipped_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn scan_clip_folder(dir: &Path) -> ClipScan {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            log_warn(&format!("cannot open Clip Folder {}: {err}", dir.display()));
            return ClipScan::default();
        }
    };
    let mut scan = ClipScan::default();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            continue;
        }
        if !path.is_file() {
            log_warn(&format!("skipping {name}: not a regular file"));
            scan.skipped.push(name.into_owned());
            continue;
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
            log_warn(&format!("skipping {name}: unsupported extension '.{ext}'"));
            scan.skipped.push(name.into_owned());
            continue;
        }
        scan.clips.push(path);
    }
    scan.clips.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    scan
}

/// # Safety
/// `config_path`, if non-null, must be a valid NUL-terminated C string.
unsafe fn resolve_config_path(config_path: *const c_char) -> Option<PathBuf> {
    if config_path.is_null() {
        return default_config_path();
    }
    let value = unsafe { CStr::from_ptr(config_path) };
    if value.to_bytes().is_empty() {
        default_config_path()
    } else {
        Some(PathBuf::from(OsStr::from_bytes(value.to_bytes())))
    }
}

fn clips_from_config(path: &Path, config: &Config) -> ClipScan {
    let Some(dir) = &config.clip_dir else {
        log_warn(&format!(
            "no clip_dir configured in {}; leaving render surface transparent",
            path.display()
        ));
        return ClipScan::default();
    };
    let scan = scan_clip_folder(dir);
    if scan.clips.is_empty() {
        log_warn(&format!(
            "no candidate Wallpaper Clips in {}; leaving render surface transparent",
            dir.display()
        ));
    }
    scan
}

pub fn config_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn merge_skipped(scan_skipped: Vec<String>, probe_skipped: Vec<String>) -> Vec<String> {
    let mut skipped = scan_skipped;
    skipped.extend(probe_skipped);
    skipped
}

struct EngineSpec {
    config_path: Option<PathBuf>,
    config_mtime: Option<SystemTime>,
    clips: Vec<PathBuf>,
    skipped: Vec<String>,
    mute: bool,
    fit_mode: FitMode,
}

impl EngineSpec {
    fn from_clip(clip: PathBuf) -> Self {
        Self {
            config_path: None,
            config_mtime: None,
            clips: vec![clip],
            skipped: Vec::new(),
            mute: true,
            fit_mode: FitMode::Cover,
        }
    }

    /// # Safety
    /// `config_path`, if non-null, must be a valid NUL-terminated C string.
    unsafe fn from_config(config_path: *const c_char) -> Self {
        let Some(path) = (unsafe { resolve_config_path(config_path) }) else {
            log_warn("HOME is not set; cannot locate config");
            return Self {
                config_path: None,
                config_mtime: None,
                clips: Vec::new(),
                skipped: Vec::new(),
                mute: true,
                fit_mode: FitMode::Cover,
            };
        };
        // Read the mtime before the contents so a write that lands mid-load
        // is picked up by the next poll instead of being treated as seen.
        let mtime = config_mtime(&path);
        let config = load_config(&path);
        let scan = clips_from_config(&path, &config);
        Self {
            config_path: Some(path),
            config_mtime: mtime,
            clips: scan.clips,
            skipped: scan.skipped,
            mute: config.mute,
            fit_mode: config.fit_mode,
        }
    }
}

fn path_to_cstring(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

fn set_option_string(mpv: *mut mpv_sys::mpv_handle, name: &str, value: &str) -> bool {
    let Ok(name) = CString::new(name) else {
        return false;
    };
    let Ok(value) = CString::new(value) else {
        return false;
    };
    unsafe { mpv_sys::mpv_set_property_string(mpv, name.as_ptr(), value.as_ptr()) >= 0 }
}

fn engine_options(mute: bool, fit_mode: FitMode, gl: bool) -> Vec<(&'static str, &'static str)> {
    let mut options = vec![
        ("config", "no"),
        ("vo", "libmpv"),
        ("loop-file", "no"),
        ("merge-files", "yes"),
        ("loop-playlist", "inf"),
        ("mute", if mute { "yes" } else { "no" }),
        ("panscan", fit_mode.panscan()),
        ("hwdec", "auto-safe"),
        ("msg-level", "all=warn"),
    ];
    // Headless software engines discard audio. GL engines keep mpv's default
    // audio output and rely on the `mute` property so live unmuting is audible.
    if !gl {
        options.push(("ao", "null"));
    }
    options
}

fn load_clip(mpv: *mut mpv_sys::mpv_handle, clip_path: &Path, flag: &CStr) -> bool {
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

fn get_int64(mpv: *mut mpv_sys::mpv_handle, name: &CStr) -> Option<i64> {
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

fn wait_for_video_dimensions(
    mpv: *mut mpv_sys::mpv_handle,
    expected_path: Option<&Path>,
    timeout: Duration,
) -> Option<Dimensions> {
    let expected_path = expected_path.map(|path| path.to_string_lossy().into_owned());
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let path_matches = match &expected_path {
            Some(expected) => get_string(mpv, c"path").as_deref() == Some(expected.as_str()),
            None => true,
        };
        if path_matches
            && let (Some(w), Some(h)) = (
                get_int64(mpv, c"video-params/w"),
                get_int64(mpv, c"video-params/h"),
            )
            && w > 0
            && h > 0
        {
            return Some(Dimensions {
                width: w as i32,
                height: h as i32,
            });
        }
        thread::sleep(Duration::from_millis(1));
    }
    None
}

fn playlist_sequence<'a>(playable: &'a [&'a PathBuf]) -> Vec<&'a PathBuf> {
    // Merged repeated entries avoid the seek (and held last frame) that
    // --loop-playlist=inf introduces at every cycle boundary. A single clip
    // reduces to MERGED_REPEATS copies; multiple clips repeat the sorted
    // sequence so every transition, including the last clip back to the
    // first, stays seamless.
    let cycles = (MERGED_REPEATS / playable.len()).max(1);
    let total_entries = cycles * playable.len();
    (0..total_entries)
        .map(|index| playable[index % playable.len()])
        .collect()
}

fn load_playlist(mpv: *mut mpv_sys::mpv_handle, playable: &[&PathBuf]) -> bool {
    if playable.is_empty() {
        return false;
    }
    let sequence = playlist_sequence(playable);
    if !load_clip(mpv, sequence[0], c"replace") {
        return false;
    }
    for clip in &sequence[1..] {
        if !load_clip(mpv, clip, c"append") {
            return false;
        }
    }
    true
}

fn stop_playback(mpv: *mut mpv_sys::mpv_handle) {
    let mut args = [c"stop".as_ptr(), ptr::null()];
    unsafe { mpv_sys::mpv_command(mpv, args.as_mut_ptr()) };
}

fn apply_playlist(mpv: *mut mpv_sys::mpv_handle, playable: &[&PathBuf]) -> bool {
    if playable.is_empty() {
        log_warn("no playable Wallpaper Clips after config reload; stopping playback");
        stop_playback(mpv);
        return false;
    }
    if !load_playlist(mpv, playable) {
        log_warn("failed to load the reloaded Wallpaper Playlist");
        return false;
    }
    true
}

fn probe_clips(clips: &[PathBuf]) -> (Vec<&PathBuf>, Vec<String>) {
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
            return (
                Vec::new(),
                clips.iter().map(|clip| skipped_name(clip)).collect(),
            );
        }
    };

    let mut playable = Vec::new();
    let mut skipped = Vec::new();
    for clip in clips {
        if !load_clip(mpv.ctx.as_ptr(), clip, c"replace") {
            skipped.push(skipped_name(clip));
            continue;
        }
        if wait_for_video_dimensions(mpv.ctx.as_ptr(), Some(clip), PROBE_TIMEOUT).is_some() {
            playable.push(clip);
        } else {
            log_warn(&format!(
                "skipping {}: no decodable video stream",
                clip.display()
            ));
            skipped.push(skipped_name(clip));
        }
    }
    (playable, skipped)
}

unsafe fn create_engine(spec: &EngineSpec, gl_context: Option<GlContext>) -> *mut c_void {
    let (playable, probe_skipped) = probe_clips(&spec.clips);
    let skipped = merge_skipped(spec.skipped.clone(), probe_skipped);
    if playable.is_empty() {
        log_warn("no playable Wallpaper Clips found; leaving render surface transparent");
        return ptr::null_mut();
    }

    let gl = gl_context.is_some();
    let mpv = unsafe { mpv_sys::mpv_create() };
    if mpv.is_null() {
        log_warn("mpv_create failed");
        return ptr::null_mut();
    }
    let mut engine = Engine {
        mpv,
        render: ptr::null_mut(),
        gl,
        dimensions: Dimensions {
            width: 0,
            height: 0,
        },
        config_path: spec.config_path.clone(),
        config_mtime: spec.config_mtime,
        last_config_poll: Instant::now(),
        clips: spec.clips.clone(),
        skipped_files: skipped,
        playable_clip_count: playable.len(),
        mute: spec.mute,
        fit_mode: spec.fit_mode,
        playing: false,
    };

    for (name, value) in engine_options(spec.mute, spec.fit_mode, gl) {
        if !set_option_string(engine.mpv, name, value) {
            log_warn(&format!("failed to set {name}"));
            return ptr::null_mut();
        }
    }

    // The render context must exist before mpv_initialize so libmpv does not
    // fall back to opening its own window.
    let api_type = if gl { c"opengl" } else { c"sw" };
    let init_params = mpv_sys::mpv_opengl_init_params {
        get_proc_address: gl_context.as_ref().map(|ctx| ctx.get_proc_address),
        get_proc_address_ctx: gl_context
            .as_ref()
            .map_or(ptr::null_mut(), |ctx| ctx.get_proc_address_ctx),
    };
    let mut params = vec![mpv_sys::mpv_render_param {
        type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_API_TYPE,
        data: api_type.as_ptr() as *mut c_void,
    }];
    if let Some(gl_context) = &gl_context {
        params.push(mpv_sys::mpv_render_param {
            type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_INIT_PARAMS,
            data: (&init_params as *const mpv_sys::mpv_opengl_init_params) as *mut c_void,
        });
        if !gl_context.wl_display.is_null() {
            params.push(mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_WL_DISPLAY,
                data: gl_context.wl_display,
            });
        }
    }
    params.push(mpv_sys::mpv_render_param {
        type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
        data: ptr::null_mut(),
    });
    let mut render: *mut mpv_sys::mpv_render_context = ptr::null_mut();
    if unsafe { mpv_sys::mpv_render_context_create(&mut render, engine.mpv, params.as_mut_ptr()) }
        < 0
    {
        log_warn("mpv_render_context_create failed");
        return ptr::null_mut();
    }
    engine.render = render;

    if unsafe { mpv_sys::mpv_initialize(engine.mpv) } < 0 {
        log_warn("mpv_initialize failed");
        return ptr::null_mut();
    }

    if !load_playlist(engine.mpv, &playable) {
        return ptr::null_mut();
    }

    let Some(dimensions) = wait_for_video_dimensions(engine.mpv, None, Duration::from_secs(3))
    else {
        log_warn("timed out waiting for video dimensions");
        return ptr::null_mut();
    };
    engine.dimensions = dimensions;
    engine.playing = true;
    Box::into_raw(Box::new(engine)) as *mut c_void
}

/// The live **Engine Status** of a running engine.
///
/// # Safety
/// `engine` must be a live handle returned by a `we_engine_*` create function,
/// or null.
pub unsafe fn engine_status(engine: *mut c_void) -> ui::EngineStatus {
    if engine.is_null() {
        return ui::EngineStatus::default();
    }
    let engine = unsafe { &*(engine as *const Engine) };
    engine.status()
}

/// The **Engine Status** of the **Engine Configuration** at `path`, used when
/// no engine is running yet.
pub fn engine_status_from_config(path: &Path) -> ui::EngineStatus {
    let config = load_config(path);
    let scan = clips_from_config(path, &config);
    let (playable, probe_skipped) = probe_clips(&scan.clips);
    let skipped = merge_skipped(scan.skipped, probe_skipped);
    ui::EngineStatus {
        playable_clip_count: playable.len(),
        skipped_files: skipped,
        current_clip: None,
    }
}

unsafe fn clip_path_from_c(clip_path: *const c_char) -> Option<PathBuf> {
    if clip_path.is_null() {
        return None;
    }
    let clip_path = unsafe { CStr::from_ptr(clip_path) };
    if clip_path.to_bytes().is_empty() {
        return None;
    }
    Some(PathBuf::from(OsStr::from_bytes(clip_path.to_bytes())))
}

unsafe fn create_gl_engine(
    spec: &EngineSpec,
    get_proc_address: Option<GetProcAddressFn>,
    get_proc_address_ctx: *mut c_void,
    wl_display: *mut c_void,
) -> *mut c_void {
    let Some(get_proc_address) = get_proc_address else {
        return ptr::null_mut();
    };
    unsafe {
        create_engine(
            spec,
            Some(GlContext {
                get_proc_address,
                get_proc_address_ctx,
                wl_display,
            }),
        )
    }
}

/// # Safety
/// `clip_path` must be a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create(clip_path: *const c_char) -> *mut c_void {
    let Some(clip) = (unsafe { clip_path_from_c(clip_path) }) else {
        return ptr::null_mut();
    };
    let spec = EngineSpec::from_clip(clip);
    unsafe { create_engine(&spec, None) }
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
    let Some(clip) = (unsafe { clip_path_from_c(clip_path) }) else {
        return ptr::null_mut();
    };
    let spec = EngineSpec::from_clip(clip);
    unsafe { create_gl_engine(&spec, get_proc_address, get_proc_address_ctx, wl_display) }
}

/// # Safety
/// `config_path`, if non-null, must be a valid NUL-terminated C string. A null
/// or empty path selects `~/.config/wallpaper_engine/config`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_create_from_config(config_path: *const c_char) -> *mut c_void {
    let spec = unsafe { EngineSpec::from_config(config_path) };
    unsafe { create_engine(&spec, None) }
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
    let spec = unsafe { EngineSpec::from_config(config_path) };
    unsafe { create_gl_engine(&spec, get_proc_address, get_proc_address_ctx, wl_display) }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_resize(engine: *mut c_void, width: i32, height: i32) -> i32 {
    if engine.is_null() || width <= 0 || height <= 0 {
        return -1;
    }
    let engine = unsafe { &mut *(engine as *mut Engine) };
    engine.dimensions = Dimensions { width, height };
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
    let required = (engine.dimensions.width as usize) * (engine.dimensions.height as usize) * 4;
    if required == 0 || buffer_len < required {
        return -1;
    }
    if !engine.reload_and_has_frame() {
        return 1;
    }

    unsafe {
        let size = [engine.dimensions.width, engine.dimensions.height];
        let format = c"rgb0";
        let stride = (engine.dimensions.width as usize) * 4;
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
        if mpv_sys::mpv_render_context_render(engine.render, params.as_mut_ptr()) < 0 {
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
    if !engine.reload_and_has_frame() {
        return 1;
    }

    unsafe {
        let target = mpv_sys::mpv_opengl_fbo {
            fbo,
            w: width,
            h: height,
            internal_format,
        };
        let mut params = [
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_OPENGL_FBO,
                data: (&target as *const mpv_sys::mpv_opengl_fbo) as *mut c_void,
            },
            mpv_sys::mpv_render_param {
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_INVALID,
                data: ptr::null_mut(),
            },
        ];
        if mpv_sys::mpv_render_context_render(engine.render, params.as_mut_ptr()) < 0 {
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
        let value = mpv_sys::mpv_get_property_string(engine.mpv, c"mute".as_ptr());
        if value.is_null() {
            return 1;
        }
        let muted = CStr::from_ptr(value).to_bytes() == b"yes";
        mpv_sys::mpv_free(value as *mut c_void);
        i32::from(muted)
    }
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_is_playing(engine: *mut c_void) -> i32 {
    if engine.is_null() {
        return 0;
    }
    let engine = unsafe { &*(engine as *const Engine) };
    i32::from(engine.playing)
}

/// # Safety
/// `engine` must be a live handle returned by `we_engine_create` or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_destroy(engine: *mut c_void) {
    if !engine.is_null() {
        unsafe { drop(Box::from_raw(engine as *mut Engine)) };
    }
}
