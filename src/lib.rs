use std::ffi::{CStr, CString, OsStr, c_char, c_void};
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use libmpv2::Mpv;
use libmpv2_sys as mpv_sys;
use serde::{Deserialize, Serialize};

pub mod ui;

// Merged repeats give an exact-frame loop without --loop-file=inf's seek,
// which drops the first frame on every repeat.
const MERGED_REPEATS: usize = 1000;
const MAX_SLOT_REPEATS: usize = 10_000;
const DEFAULT_CHANGE_FREQUENCY: u64 = 3600;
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

#[derive(Clone)]
struct PlayableClip {
    path: PathBuf,
    duration: f64,
}

static NEXT_ENGINE_REVISION: AtomicU64 = AtomicU64::new(1);

fn next_engine_revision() -> u64 {
    NEXT_ENGINE_REVISION.fetch_add(1, Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileSignature {
    len: u64,
    modified: Option<SystemTime>,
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
    file_signatures: Vec<FileSignature>,
    playable_clips: Vec<PlayableClip>,
    probe_skipped: Vec<String>,
    skipped_files: Vec<String>,
    playable_clip_count: usize,
    mute: bool,
    fit_mode: FitMode,
    change_frequency: u64,
    slot_index: usize,
    slot_deadline: Option<Instant>,
    slot_repeats: usize,
    playing: bool,
    revision: u64,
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
        // corrupt clip or adding an unsupported file updates the UI. Re-probe
        // only when the clip list or its files actually changed; a **Mute**,
        // **Fit Mode**, or **Change Frequency** edit reuses the existing probe
        // instead of blocking the render thread on a fresh libmpv probe.
        let clips_changed = scan.clips != self.clips;
        let frequency_changed = config.change_frequency != self.change_frequency;
        let files_changed = scan.signatures != self.file_signatures;
        if clips_changed || files_changed {
            let ProbeResult {
                playable,
                skipped: probe_skipped,
            } = probe_clips(&scan.clips);
            self.playable_clip_count = playable.len();
            self.playable_clips = playable;
            self.probe_skipped = probe_skipped;
            self.file_signatures = scan.signatures;
        }
        self.skipped_files = merge_skipped(scan.skipped, self.probe_skipped.clone());
        self.change_frequency = config.change_frequency;
        // A **Wallpaper Playlist** rebuild restarts the slots, so it only runs
        // when the resolved clip list actually changed; a **Mute**, **Fit
        // Mode**, or **Change Frequency** edit leaves playback uninterrupted.
        if clips_changed {
            self.clips = scan.clips;
            self.playing = self.start_playlist();
        } else if frequency_changed && self.playing {
            if self.slot_coverage_seconds() + 0.001 < self.change_frequency as f64 {
                // The loaded merged repeats cannot cover the longer slot;
                // reload the current clip with enough repeats.
                self.playing = self.load_current_slot();
            } else {
                self.reset_slot_deadline();
            }
        }
        self.revision = next_engine_revision();
    }

    fn start_playlist(&mut self) -> bool {
        if self.playable_clips.is_empty() {
            log_warn("no playable Wallpaper Clips after config reload; stopping playback");
            stop_playback(self.mpv);
            self.slot_index = 0;
            self.slot_deadline = None;
            self.revision = next_engine_revision();
            return false;
        }
        if self.playable_clips.len() == 1 {
            self.slot_index = 0;
            self.slot_deadline = None;
            self.slot_repeats = MERGED_REPEATS;
            let loaded = load_repeated_clip(self.mpv, &self.playable_clips[0].path, MERGED_REPEATS);
            if !loaded {
                log_warn("failed to load the Wallpaper Playlist");
            }
            self.revision = next_engine_revision();
            return loaded;
        }
        self.slot_index = 0;
        self.load_current_slot()
    }

    fn load_current_slot(&mut self) -> bool {
        let Some(clip) = self.playable_clips.get(self.slot_index).cloned() else {
            self.revision = next_engine_revision();
            return false;
        };
        let repeats = slot_repeats(clip.duration, self.change_frequency);
        self.slot_repeats = repeats;
        self.slot_deadline = None;
        let loaded = load_repeated_clip(self.mpv, &clip.path, repeats);
        if !loaded {
            log_warn("failed to load the next Wallpaper Clip");
        }
        self.revision = next_engine_revision();
        loaded
    }

    fn slot_coverage_seconds(&self) -> f64 {
        self.playable_clips
            .get(self.slot_index)
            .map(|clip| clip.duration * self.slot_repeats as f64)
            .unwrap_or(0.0)
    }

    fn reset_slot_deadline(&mut self) {
        self.slot_deadline = (self.playable_clips.len() > 1)
            .then(|| Instant::now() + Duration::from_secs(self.change_frequency));
    }

    fn advance_slot_if_due(&mut self) {
        if !self.playing || self.playable_clips.len() <= 1 {
            return;
        }
        let Some(deadline) = self.slot_deadline else {
            return;
        };
        if Instant::now() < deadline {
            return;
        }
        self.slot_index = (self.slot_index + 1) % self.playable_clips.len();
        self.load_current_slot();
        self.revision = next_engine_revision();
    }

    fn reload_and_has_frame(&mut self) -> bool {
        self.reload_config_if_changed();
        self.advance_slot_if_due();
        let has_frame = unsafe {
            mpv_sys::mpv_render_context_update(self.render)
                & (mpv_sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME as u64)
                != 0
        };
        // Start the slot when the first frame of its clip is actually
        // available, not when the load command was issued.
        if has_frame
            && self.playing
            && self.playable_clips.len() > 1
            && self.slot_deadline.is_none()
        {
            self.slot_deadline = Some(Instant::now() + Duration::from_secs(self.change_frequency));
        }
        has_frame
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
        self.playable_clips
            .get(self.slot_index)
            .or_else(|| self.playable_clips.first())
            .map(|clip| clip.path.to_string_lossy().into_owned())
    }
}

fn slot_repeats(duration: f64, change_frequency: u64) -> usize {
    if duration.is_finite() && duration > 0.0 {
        let repeats = (change_frequency as f64 / duration).ceil() as usize + 1;
        repeats.clamp(1, MAX_SLOT_REPEATS)
    } else {
        MERGED_REPEATS
    }
}

fn clip_info(index: usize, path: &Path) -> ui::ClipInfo {
    ui::ClipInfo {
        index,
        name: file_name(path),
        path: path.to_string_lossy().into_owned(),
    }
}

fn clip_infos(playable: &[PlayableClip]) -> Vec<ui::ClipInfo> {
    playable
        .iter()
        .enumerate()
        .map(|(index, clip)| clip_info(index, &clip.path))
        .collect()
}

fn get_double(mpv: *mut mpv_sys::mpv_handle, name: &CStr) -> Option<f64> {
    let mut value = 0f64;
    let rc = unsafe {
        mpv_sys::mpv_get_property(
            mpv,
            name.as_ptr(),
            mpv_sys::mpv_format_MPV_FORMAT_DOUBLE,
            &mut value as *mut _ as *mut c_void,
        )
    };
    (rc >= 0 && value.is_finite()).then_some(value)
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
    clip: Option<String>,
    mute: bool,
    fit_mode: FitMode,
    change_frequency: u64,
}

fn default_change_frequency() -> u64 {
    DEFAULT_CHANGE_FREQUENCY
}

pub fn log_warn(message: &str) {
    eprintln!("wallpaper_engine: {message}");
}

/// Whether the current session is KDE Plasma, where KWin stacks a
/// layer-shell Background surface below Plasma's desktop window.
pub fn is_plasma_session() -> bool {
    let looks_plasma = |value: &str| {
        value.split(':').any(|name| {
            name.eq_ignore_ascii_case("KDE") || name.to_ascii_lowercase().contains("plasma")
        })
    };
    let current_desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let session_desktop = std::env::var("XDG_SESSION_DESKTOP").unwrap_or_default();
    looks_plasma(&current_desktop)
        || looks_plasma(&session_desktop)
        || std::env::var_os("KDE_FULL_SESSION").is_some()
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
    #[serde(default)]
    pub clip: Option<String>,
    pub mute: bool,
    pub fit_mode: FitMode,
    #[serde(default = "default_change_frequency")]
    pub change_frequency: u64,
}

/// Reads the **Engine Configuration** from `path`, applying defaults for
/// missing values.
pub fn read_engine_configuration(path: &Path) -> EngineConfiguration {
    let config = load_config(path);
    EngineConfiguration {
        clip_dir: config
            .clip_dir
            .map(|dir| dir.to_string_lossy().into_owned()),
        clip: config.clip,
        mute: config.mute,
        fit_mode: config.fit_mode,
        change_frequency: config.change_frequency,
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
    if let Some(clip) = &config.clip
        && (clip.contains('\n') || clip.contains('\r'))
    {
        return Err("clip must be a single line".to_string());
    }
    if config.change_frequency == 0 {
        return Err("change_frequency must be at least 1 second".to_string());
    }
    let mut contents = String::new();
    if let Some(clip_dir) = &config.clip_dir {
        contents.push_str(&format!("clip_dir={clip_dir}\n"));
    }
    if let Some(clip) = &config.clip
        && !clip.is_empty()
    {
        contents.push_str(&format!("clip={clip}\n"));
    }
    contents.push_str(&format!("mute={}\n", config.mute));
    contents.push_str(&format!("fit_mode={}\n", config.fit_mode.as_str()));
    contents.push_str(&format!("change_frequency={}\n", config.change_frequency));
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
        clip: None,
        mute: true,
        fit_mode: FitMode::Cover,
        change_frequency: DEFAULT_CHANGE_FREQUENCY,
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
            "clip" => {
                config.clip = (!value.is_empty()).then(|| value.to_string());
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
            "change_frequency" => match value.parse::<u64>() {
                Ok(seconds) if seconds > 0 => config.change_frequency = seconds,
                _ => log_warn(&format!(
                    "invalid change_frequency value '{value}' in {} (expected whole seconds >= 1); defaulting to {DEFAULT_CHANGE_FREQUENCY}",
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
    signatures: Vec<FileSignature>,
    skipped: Vec<String>,
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

fn scan_clip_folder(dir: &Path, report_skips: bool) -> ClipScan {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            if report_skips {
                log_warn(&format!("cannot open Clip Folder {}: {err}", dir.display()));
            }
            return ClipScan::default();
        }
    };
    let mut scan = ClipScan::default();
    let mut files: Vec<(PathBuf, FileSignature)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => {
                if report_skips {
                    log_warn(&format!("skipping {name}: not a regular file"));
                    scan.skipped.push(name.into_owned());
                }
                continue;
            }
        };
        if metadata.is_dir() {
            continue;
        }
        if !metadata.is_file() {
            if report_skips {
                log_warn(&format!("skipping {name}: not a regular file"));
                scan.skipped.push(name.into_owned());
            }
            continue;
        }
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !SUPPORTED_EXTENSIONS.contains(&ext.as_str()) {
            if report_skips {
                log_warn(&format!("skipping {name}: unsupported extension '.{ext}'"));
                scan.skipped.push(name.into_owned());
            }
            continue;
        }
        files.push((
            path,
            FileSignature {
                len: metadata.len(),
                modified: metadata.modified().ok(),
            },
        ));
    }
    files.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
    scan.clips.reserve(files.len());
    scan.signatures.reserve(files.len());
    for (path, signature) in files {
        scan.clips.push(path);
        scan.signatures.push(signature);
    }
    scan
}

/// Candidate **Wallpaper Clips** in a **Clip Folder**, by filename, in
/// **Wallpaper Playlist** order. Used by the **Engine Settings UI** picker.
pub fn clip_folder_candidates(dir: &Path) -> Vec<String> {
    scan_clip_folder(dir, false)
        .clips
        .iter()
        .map(|path| file_name(path))
        .collect()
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
    let scan = scan_clip_folder(dir, true);
    if let Some(selected) = &config.clip {
        let selected_path = scan
            .clips
            .iter()
            .find(|clip| clip.file_name() == Some(OsStr::new(selected)))
            .cloned();
        return match selected_path {
            Some(clip_path) => {
                let signature = scan
                    .signatures
                    .iter()
                    .zip(scan.clips.iter())
                    .find(|(_, clip)| *clip == &clip_path)
                    .map(|(signature, _)| signature.clone())
                    .unwrap_or(FileSignature {
                        len: 0,
                        modified: None,
                    });
                ClipScan {
                    clips: vec![clip_path],
                    signatures: vec![signature],
                    skipped: Vec::new(),
                }
            }
            None => {
                log_warn(&format!(
                    "Selected Clip '{selected}' is not a playable candidate in {}; leaving render surface transparent",
                    dir.display()
                ));
                ClipScan {
                    clips: Vec::new(),
                    signatures: Vec::new(),
                    skipped: vec![selected.clone()],
                }
            }
        };
    }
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
    signatures: Vec<FileSignature>,
    skipped: Vec<String>,
    mute: bool,
    fit_mode: FitMode,
    change_frequency: u64,
}

impl EngineSpec {
    fn from_clip(clip: PathBuf) -> Self {
        Self {
            config_path: None,
            config_mtime: None,
            clips: vec![clip],
            signatures: Vec::new(),
            skipped: Vec::new(),
            mute: true,
            fit_mode: FitMode::Cover,
            change_frequency: DEFAULT_CHANGE_FREQUENCY,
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
                signatures: Vec::new(),
                skipped: Vec::new(),
                mute: true,
                fit_mode: FitMode::Cover,
                change_frequency: DEFAULT_CHANGE_FREQUENCY,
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
            signatures: scan.signatures,
            skipped: scan.skipped,
            mute: config.mute,
            fit_mode: config.fit_mode,
            change_frequency: config.change_frequency,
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
        // The daemon only decodes local clips and takes no input; skip mpv's
        // built-in Lua scripts, input bindings, OSD, and ytdl hook.
        ("load-scripts", "no"),
        ("ytdl", "no"),
        ("load-commands", "no"),
        ("load-console", "no"),
        ("load-context-menu", "no"),
        ("load-positioning", "no"),
        ("load-select", "no"),
        ("input-default-bindings", "no"),
        ("osc", "no"),
        ("osd-level", "0"),
        // Local files do not need mpv's large default demuxer buffer.
        ("demuxer-max-bytes", "16MiB"),
        ("demuxer-max-back-bytes", "8MiB"),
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

fn load_repeated_clip(mpv: *mut mpv_sys::mpv_handle, clip: &Path, repeats: usize) -> bool {
    if repeats == 0 {
        return false;
    }
    if repeats == 1 {
        return load_clip(mpv, clip, c"replace");
    }
    // `loadlist` runs mpv's playlist preparation, which merges repeated
    // entries into one EDL at runtime; appending via `loadfile` after playback
    // has started skips that merge and leaves a Loop Boundary glitch.
    let Ok(clip_text) = fs::canonicalize(clip).and_then(|path| {
        path.into_os_string()
            .into_string()
            .map_err(|_| std::io::Error::new(std::io::ErrorKind::InvalidData, "non-UTF-8 path"))
    }) else {
        log_warn(&format!(
            "failed to load {}: path is not valid UTF-8",
            clip.display()
        ));
        return false;
    };
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    let temp_path = std::env::temp_dir().join(format!(
        "wallpaper-engine-playlist-{}-{nonce}.m3u",
        std::process::id()
    ));
    let mut contents = String::with_capacity(clip_text.len() * repeats.min(64) + repeats);
    for _ in 0..repeats {
        contents.push_str(&clip_text);
        contents.push('\n');
    }
    if let Err(err) = fs::write(&temp_path, contents) {
        log_warn(&format!(
            "failed to write temporary Wallpaper Playlist {}: {err}",
            temp_path.display()
        ));
        return false;
    }
    let Some(temp_c) = path_to_cstring(&temp_path) else {
        let _ = fs::remove_file(&temp_path);
        return false;
    };
    let mut args = [
        c"loadlist".as_ptr(),
        temp_c.as_ptr(),
        c"replace".as_ptr(),
        ptr::null(),
    ];
    let loaded = unsafe { mpv_sys::mpv_command(mpv, args.as_mut_ptr()) } >= 0;
    let _ = fs::remove_file(&temp_path);
    if !loaded {
        log_warn(&format!(
            "failed to load {}: libmpv rejected the playlist",
            clip.display()
        ));
    }
    loaded
}

fn stop_playback(mpv: *mut mpv_sys::mpv_handle) {
    let mut args = [c"stop".as_ptr(), ptr::null()];
    unsafe { mpv_sys::mpv_command(mpv, args.as_mut_ptr()) };
}

struct ProbeResult {
    playable: Vec<PlayableClip>,
    skipped: Vec<String>,
}

fn probe_clips(clips: &[PathBuf]) -> ProbeResult {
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
            return ProbeResult {
                playable: Vec::new(),
                skipped: clips.iter().map(|clip| file_name(clip)).collect(),
            };
        }
    };

    let mut playable = Vec::new();
    let mut skipped = Vec::new();
    for clip in clips {
        if !load_clip(mpv.ctx.as_ptr(), clip, c"replace") {
            skipped.push(file_name(clip));
            continue;
        }
        if wait_for_video_dimensions(mpv.ctx.as_ptr(), Some(clip), PROBE_TIMEOUT).is_some() {
            let mut duration = 0.0;
            let deadline = Instant::now() + Duration::from_millis(100);
            while Instant::now() < deadline {
                if let Some(value) = get_double(mpv.ctx.as_ptr(), c"duration")
                    && value > 0.0
                {
                    duration = value;
                    break;
                }
                thread::sleep(Duration::from_millis(1));
            }
            playable.push(PlayableClip {
                path: (*clip).clone(),
                duration,
            });
        } else {
            log_warn(&format!(
                "skipping {}: no decodable video stream",
                clip.display()
            ));
            skipped.push(file_name(clip));
        }
    }
    ProbeResult { playable, skipped }
}

unsafe fn create_engine(spec: &EngineSpec, gl_context: Option<GlContext>) -> *mut c_void {
    let ProbeResult {
        playable,
        skipped: probe_skipped,
    } = probe_clips(&spec.clips);
    let skipped = merge_skipped(spec.skipped.clone(), probe_skipped.clone());
    if playable.is_empty() {
        log_warn("no playable Wallpaper Clips found; leaving render surface transparent");
        return ptr::null_mut();
    }
    let playable_count = playable.len();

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
        file_signatures: spec.signatures.clone(),
        playable_clips: playable,
        probe_skipped,
        skipped_files: skipped,
        playable_clip_count: playable_count,
        mute: spec.mute,
        fit_mode: spec.fit_mode,
        change_frequency: spec.change_frequency,
        slot_index: 0,
        slot_deadline: None,
        slot_repeats: 0,
        playing: false,
        revision: next_engine_revision(),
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

    if !engine.start_playlist() {
        return ptr::null_mut();
    }

    let Some(dimensions) = wait_for_video_dimensions(engine.mpv, None, Duration::from_secs(3))
    else {
        log_warn("timed out waiting for video dimensions");
        return ptr::null_mut();
    };
    engine.dimensions = dimensions;
    engine.playing = true;
    engine.revision = next_engine_revision();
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

/// The playable **Wallpaper Clips** of a running engine, in **Wallpaper Playlist** order.
///
/// # Safety
/// `engine` must be a live handle returned by a `we_engine_*` create function,
/// or null.
pub unsafe fn engine_clips(engine: *mut c_void) -> Vec<ui::ClipInfo> {
    if engine.is_null() {
        return Vec::new();
    }
    let engine = unsafe { &*(engine as *const Engine) };
    engine
        .playable_clips
        .iter()
        .enumerate()
        .map(|(index, clip)| clip_info(index, &clip.path))
        .collect()
}

/// A monotonically increasing revision for the engine's **Engine Status**
/// and playable **Wallpaper Clips**, used by the daemon to refresh its UI
/// snapshot only when they change.
///
/// # Safety
/// `engine` must be a live handle returned by a `we_engine_*` create function,
/// or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_revision(engine: *mut c_void) -> u64 {
    if engine.is_null() {
        return 0;
    }
    let engine = unsafe { &*(engine as *const Engine) };
    engine.revision
}

/// The **Engine Status** and playable **Wallpaper Clips** of the **Engine
/// Configuration** at `path`, used when no engine is running yet.
pub fn engine_snapshot_from_config(path: &Path) -> (ui::EngineStatus, Vec<ui::ClipInfo>) {
    let config = load_config(path);
    let scan = clips_from_config(path, &config);
    let ProbeResult {
        playable,
        skipped: probe_skipped,
    } = probe_clips(&scan.clips);
    let skipped = merge_skipped(scan.skipped, probe_skipped);
    let status = ui::EngineStatus {
        playable_clip_count: playable.len(),
        skipped_files: skipped,
        current_clip: None,
    };
    (status, clip_infos(&playable))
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

/// Reports whether libmpv has a frame ready to render, reloading the Engine
/// Configuration first. Returns 1 when a frame is ready, 0 when not, and -1
/// when `engine` is null.
///
/// # Safety
/// `engine` must be a live handle returned by a `we_engine_*` create function,
/// or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn we_engine_has_frame(engine: *mut c_void) -> i32 {
    if engine.is_null() {
        return -1;
    }
    // SAFETY: the null check above and this function's contract guarantee a live handle.
    let engine = unsafe { &mut *(engine as *mut Engine) };
    i32::from(engine.reload_and_has_frame())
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

    let mut flip_y = i32::from(fbo == 0);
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
                type_: mpv_sys::mpv_render_param_type_MPV_RENDER_PARAM_FLIP_Y,
                data: (&mut flip_y as *mut i32) as *mut c_void,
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
