//! The `wallpaper-engine daemon`: one **Background Surface** per output on the
//! `zwlr_layer_shell_v1` background layer, rendering the **Wallpaper Playlist**
//! through the engine's OpenGL render path.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use calloop::EventLoop;
use khronos_egl as egl;
use ksni::blocking::TrayMethods;
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{Mode, OutputHandler, OutputInfo, OutputState};
use smithay_client_toolkit::reexports::calloop_wayland_source::WaylandSource;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::{delegate_dispatch2, delegate_registry, registry_handlers};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_output, wl_surface};
use wayland_client::{Connection, Proxy, QueueHandle};
use wayland_egl::WlEglSurface;

use wallpaper_engine_ai::ui::{UiSession, UiState, open_in_browser};
use wallpaper_engine_ai::{
    config_mtime, default_config_path, engine_clips, engine_snapshot_from_config, engine_status,
    is_plasma_session, log_warn, we_engine_create_from_config_gl, we_engine_destroy,
    we_engine_has_frame, we_engine_is_playing, we_engine_render_gl, we_engine_resize,
    we_engine_revision,
};

const SURFACE_NAMESPACE: &str = "wallpaper-engine";

/// KWin maps the layer-shell Background layer to its DesktopLayer, where it is
/// stacked below Plasma's desktop window and hidden by Plasma's own wallpaper.
/// On Plasma the Bottom layer presents above that desktop window (covering
/// desktop icons) and below normal windows.
fn background_surface_layer() -> Layer {
    if is_plasma_session() {
        Layer::Bottom
    } else {
        Layer::Background
    }
}

/// The longest the event loop waits before running a tick: a render tick paid
/// at the fastest output's refresh rate, and a poll every [`POLL_INTERVAL`].
const TICK_INTERVAL: Duration = Duration::from_millis(8);
/// How often the daemon re-checks an engine that has no playable **Wallpaper
/// Clips**.
const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Render interval used when no output reports a refresh rate.
const DEFAULT_REFRESH_INTERVAL: Duration = Duration::from_millis(16);

// An alpha channel lets an unplayable **Clip Folder** present a transparent
// frame instead of detaching the surface's buffer.
const EGL_CONFIG_ATTRIBUTES: [egl::Int; 13] = [
    egl::SURFACE_TYPE,
    egl::WINDOW_BIT,
    egl::RENDERABLE_TYPE,
    egl::OPENGL_BIT,
    egl::RED_SIZE,
    8,
    egl::GREEN_SIZE,
    8,
    egl::BLUE_SIZE,
    8,
    egl::ALPHA_SIZE,
    8,
    egl::NONE,
];

// The `gl` crate binds desktop OpenGL 4.5 core entry points, and mpv renders
// through OpenGL 3.3 core, so ask for a core profile context.
const EGL_CONTEXT_ATTRIBUTES: [egl::Int; 7] = [
    egl::CONTEXT_MAJOR_VERSION,
    3,
    egl::CONTEXT_MINOR_VERSION,
    3,
    egl::CONTEXT_OPENGL_PROFILE_MASK,
    egl::CONTEXT_OPENGL_CORE_PROFILE_BIT,
    egl::NONE,
];

type Egl = egl::DynamicInstance<egl::EGL1_5>;

static SHUTDOWN_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Async-signal-safe: only stores to an atomic, and the tick checks it.
extern "C" fn request_shutdown(_signal: c_int) {
    SHUTDOWN_REQUESTED.store(true, Ordering::Relaxed);
}

fn install_signal_handlers() -> Result<(), String> {
    let handler = request_shutdown as extern "C" fn(c_int) as usize;
    // SAFETY: `request_shutdown` is async-signal-safe and `handler` is a valid
    // function pointer for `SIGTERM` and `SIGINT`.
    let result = unsafe {
        libc::signal(libc::SIGTERM, handler) == libc::SIG_ERR
            || libc::signal(libc::SIGINT, handler) == libc::SIG_ERR
    };
    if result {
        return Err("cannot handle SIGTERM and SIGINT".to_string());
    }
    Ok(())
}

/// The `ksni` tray icon: left-click opens the **Engine Settings UI**;
/// right-click offers **Configure…** and **Quit**.
struct EngineTray {
    settings_url: Option<String>,
}

impl EngineTray {
    fn open_settings_ui(url: Option<String>) {
        let Some(url) = url else {
            log_warn("the Engine Settings UI is unavailable; cannot open it from the tray");
            return;
        };
        // `xdg-open` may wait for the browser, so keep it off the tray callback.
        std::thread::spawn(move || {
            if let Err(err) = open_in_browser(&url) {
                log_warn(&format!("cannot open the Engine Settings UI: {err}"));
            }
        });
    }
}

impl ksni::Tray for EngineTray {
    fn id(&self) -> String {
        "wallpaper-engine".into()
    }

    fn title(&self) -> String {
        "Wallpaper Engine".into()
    }

    fn icon_name(&self) -> String {
        "video-x-generic".into()
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        Self::open_settings_ui(self.settings_url.clone());
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        let settings_url = self.settings_url.clone();
        vec![
            StandardItem {
                label: "Configure…".into(),
                activate: Box::new(move |_this, _token| {
                    Self::open_settings_ui(settings_url.clone())
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_this, _token| {
                    SHUTDOWN_REQUESTED.store(true, Ordering::Relaxed);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }

    fn tray_unavailable(&self, reason: ksni::Error) -> bool {
        log_warn(&format!("tray is unavailable: {reason}"));
        true
    }

    fn tray_available(&self) {
        log_warn("tray is available");
    }
}

fn current_mode(info: &OutputInfo) -> Option<&Mode> {
    info.modes
        .iter()
        .find(|mode| mode.current)
        .or_else(|| info.modes.iter().find(|mode| mode.preferred))
}

fn current_mode_size(info: Option<&OutputInfo>) -> Option<(i32, i32)> {
    let (width, height) = current_mode(info?)?.dimensions;
    (width > 0 && height > 0).then_some((width, height))
}

fn current_mode_refresh(info: &OutputInfo) -> Option<i32> {
    let refresh_millihertz = current_mode(info)?.refresh_rate;
    (refresh_millihertz > 0).then_some(refresh_millihertz)
}

fn refresh_interval(info: Option<&OutputInfo>) -> Duration {
    match info.and_then(current_mode_refresh) {
        Some(millihertz) => Duration::from_millis(1000) / (millihertz / 1000).max(1) as u32,
        None => DEFAULT_REFRESH_INTERVAL,
    }
}

/// `get_proc_address` callback handed to the engine; `ctx` is the `&'static Egl`.
unsafe extern "C" fn get_proc_address(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    // SAFETY: the daemon always passes its leaked EGL instance as the context.
    let egl = unsafe { &*(ctx as *const Egl) };
    // SAFETY: the engine passes a valid NUL-terminated function name.
    let Ok(name) = (unsafe { CStr::from_ptr(name) }).to_str() else {
        return ptr::null_mut();
    };
    match egl.get_proc_address(name) {
        Some(function) => function as *const c_void as *mut c_void,
        None => ptr::null_mut(),
    }
}

struct Daemon {
    registry_state: RegistryState,
    output_state: OutputState,
    compositor_state: CompositorState,
    layer_shell: LayerShell,
    egl: &'static Egl,
    egl_display: egl::Display,
    egl_config: egl::Config,
    wl_display: *mut c_void,
    config_path: Option<PathBuf>,
    surfaces: Vec<BackgroundSurface>,
    ui_state: Arc<Mutex<UiState>>,
    /// Whether the status was computed from the config file's current mtime.
    status_refreshed: bool,
    /// Config mtime the last config-based status refresh used.
    status_refreshed_config_mtime: Option<SystemTime>,
    /// Engine pointer and revision the published status/clips were read at.
    status_engine: Option<(usize, u64)>,
    last_poll: Instant,
    last_render: Instant,
    fps_window_start: Instant,
    fps_frames: u64,
    running: bool,
}

struct BackgroundSurface {
    // `renderer` must drop before `layer_surface`: the `wl_egl_window` has to
    // be destroyed before the `wl_surface` it wraps.
    renderer: Option<Renderer>,
    layer_surface: LayerSurface,
    output: wl_output::WlOutput,
    /// Size in surface-local coordinates from the last configure.
    logical_size: (u32, u32),
    scale: u32,
    presentation: Presentation,
    needs_present: bool,
    refresh_interval: Duration,
}

/// What a **Background Surface** currently shows.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Presentation {
    /// No buffer has been committed yet.
    Unpresented,
    /// A fully transparent frame, so the compositor's own background shows.
    Transparent,
    /// A frame of the **Wallpaper Playlist**.
    Playlist,
}

struct Renderer {
    egl: &'static Egl,
    egl_display: egl::Display,
    egl_surface: egl::Surface,
    egl_context: egl::Context,
    wl_egl_window: WlEglSurface,
    pixel_size: (u32, u32),
    /// `null` while the **Clip Folder** has no playable **Wallpaper Clip**.
    engine: *mut c_void,
    /// Config mtime at the last engine creation attempt; gates retries so an
    /// unchanged or missing **Engine Configuration** does not re-probe forever.
    engine_retry_config_mtime: Option<SystemTime>,
    /// Set after a render failure so a broken surface logs once, not per frame.
    reported_failure: bool,
}

pub fn run() -> Result<(), String> {
    // A plain handler plus the tick's atomic check is used instead of a
    // signalfd source: a signalfd stopped waking the loop after libmpv quit
    // its playback core on an unplayable reload.
    install_signal_handlers()?;

    let conn = Connection::connect_to_env()
        .map_err(|err| format!("cannot connect to the Wayland compositor: {err}"))?;
    let (globals, event_queue) = registry_queue_init::<Daemon>(&conn)
        .map_err(|err| format!("cannot read the Wayland registry: {err}"))?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)
        .map_err(|err| format!("wl_compositor is not available: {err}"))?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|err| {
        format!("zwlr_layer_shell_v1 is not available; this compositor lacks layer shell: {err}")
    })?;

    // The EGL instance outlives every renderer and the engine's
    // `get_proc_address` callback holds a pointer to it, so leak it.
    let egl = Box::leak(Box::new(
        unsafe { Egl::load_required() }.map_err(|err| format!("cannot load libEGL: {err}"))?,
    ));
    let wl_display = conn.display().id().as_ptr() as *mut c_void;
    let egl_display = unsafe { egl.get_display(wl_display) }
        .ok_or_else(|| "cannot get an EGL display for the Wayland display".to_string())?;
    egl.initialize(egl_display)
        .map_err(|err| format!("cannot initialize EGL: {err:?}"))?;
    egl.bind_api(egl::OPENGL_API)
        .map_err(|err| format!("cannot select the OpenGL API: {err:?}"))?;
    let egl_config = egl
        .choose_first_config(egl_display, &EGL_CONFIG_ATTRIBUTES)
        .map_err(|err| format!("cannot choose an EGL config: {err:?}"))?
        .ok_or_else(|| "no EGL config supports OpenGL window surfaces".to_string())?;
    // Every context the daemon creates uses the same driver, so the entry
    // points behind the `gl` crate are loaded once.
    gl::load_with(|name| match egl.get_proc_address(name) {
        Some(function) => function as *const c_void,
        None => ptr::null(),
    });

    let ui_state = Arc::new(Mutex::new(UiState::default()));
    let _settings_ui = match default_config_path() {
        Some(config_path) => {
            let session = UiSession::start(config_path, Arc::clone(&ui_state))?;
            log_warn(&format!(
                "Engine Settings UI listening on 127.0.0.1:{}",
                session.port()
            ));
            Some(session)
        }
        None => {
            log_warn("HOME is not set; not starting the Engine Settings UI");
            None
        }
    };

    let engine_tray = EngineTray {
        settings_url: _settings_ui.as_ref().map(UiSession::url),
    };
    // Best-effort: a missing tray watcher is reported by `tray_unavailable`
    // while the icon registers once a watcher starts later.
    let _tray_handle = match engine_tray.assume_sni_available(true).spawn() {
        Ok(handle) => Some(handle),
        Err(err) => {
            log_warn(&format!(
                "tray is unavailable: {err}; continuing without a tray icon"
            ));
            None
        }
    };

    let mut daemon = Daemon {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        compositor_state,
        layer_shell,
        egl,
        egl_display,
        egl_config,
        wl_display,
        config_path: default_config_path(),
        surfaces: Vec::new(),
        ui_state,
        status_refreshed: false,
        status_refreshed_config_mtime: None,
        status_engine: None,
        last_poll: Instant::now(),
        last_render: Instant::now(),
        fps_window_start: Instant::now(),
        fps_frames: 0,
        running: true,
    };

    let mut event_loop: EventLoop<Daemon> =
        EventLoop::try_new().map_err(|err| format!("cannot create the event loop: {err}"))?;
    let loop_handle = event_loop.handle();
    let loop_signal = event_loop.get_signal();

    WaylandSource::new(conn.clone(), event_queue)
        .insert(loop_handle.clone())
        .map_err(|err| format!("cannot register the Wayland source: {err}"))?;

    // `run` calls the callback after each dispatch and at least once per
    // `TICK_INTERVAL`, which paces rendering without a separate timer source.
    let run_result = event_loop.run(Some(TICK_INTERVAL), &mut daemon, |daemon| {
        if !daemon.running {
            loop_signal.stop();
            return;
        }
        daemon.tick();
    });

    // Destroy the Background Surfaces explicitly so the compositor sees the
    // destroys before the connection goes away.
    daemon.surfaces.clear();
    let _ = conn.roundtrip();
    let _ = daemon.egl.terminate(daemon.egl_display);
    run_result.map_err(|err| format!("the Wayland event loop failed: {err}"))
}

impl Daemon {
    fn create_background_surface(
        &mut self,
        output: &wl_output::WlOutput,
        qh: &QueueHandle<Self>,
    ) -> Result<BackgroundSurface, String> {
        let wl_surface = self.compositor_state.create_surface(qh);
        let layer_surface = self.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            background_surface_layer(),
            Some(SURFACE_NAMESPACE),
            Some(output),
        );
        layer_surface.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer_surface.set_exclusive_zone(0);
        layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
        // A zero size anchored to every edge means "fill the available area";
        // the compositor answers with a configure carrying the actual size.
        layer_surface.set_size(0, 0);
        // An empty input region keeps the Background Surface from capturing input.
        let input_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("cannot create an empty input region: {err}"))?;
        layer_surface.set_input_region(Some(input_region.wl_region()));
        // An empty opaque region marks the surface as per-pixel transparent,
        // which is what lets the compositor's own background show through a
        // transparent frame.
        let opaque_region = Region::new(&self.compositor_state)
            .map_err(|err| format!("cannot create an empty opaque region: {err}"))?;
        layer_surface.set_opaque_region(Some(opaque_region.wl_region()));
        // The initial commit maps the surface and asks for a configure.
        layer_surface.commit();
        log_warn(&format!(
            "created a Background Surface for {}",
            self.output_label(output)
        ));
        Ok(BackgroundSurface {
            renderer: None,
            layer_surface,
            output: output.clone(),
            logical_size: (0, 0),
            scale: 1,
            presentation: Presentation::Unpresented,
            needs_present: false,
            refresh_interval: DEFAULT_REFRESH_INTERVAL,
        })
    }

    fn output_label(&self, output: &wl_output::WlOutput) -> String {
        match self.output_state.info(output) {
            Some(info) => match info.name {
                Some(name) => name,
                None => format!("output {}", info.id),
            },
            None => "an unknown output".to_string(),
        }
    }

    fn surface_index(&self, wl_surface: &wl_surface::WlSurface) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|surface| surface.layer_surface.wl_surface() == wl_surface)
    }

    fn layer_surface_index(&self, layer: &LayerSurface) -> Option<usize> {
        self.surfaces
            .iter()
            .position(|surface| &surface.layer_surface == layer)
    }

    /// Runs every event-loop iteration, at least once per [`TICK_INTERVAL`]:
    /// renders at the fastest output's refresh rate and polls ([`POLL_INTERVAL`])
    /// for an engine that has no playable **Wallpaper Clips** yet.
    fn tick(&mut self) {
        if SHUTDOWN_REQUESTED.swap(false, Ordering::Relaxed) {
            log_warn("shutdown requested; destroying Background Surfaces");
            self.running = false;
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_poll) >= POLL_INTERVAL {
            self.last_poll = now;
            for index in 0..self.surfaces.len() {
                self.poll_surface(index);
            }
            self.refresh_status();
        }
        if now.duration_since(self.last_render) >= self.render_interval() {
            self.last_render = now;
            for index in 0..self.surfaces.len() {
                self.render_at(index);
            }
        }
        let fps_elapsed = self.fps_window_start.elapsed();
        if fps_elapsed >= Duration::from_secs(1) {
            let fps = self.fps_frames as f64 / fps_elapsed.as_secs_f64();
            if let Ok(mut ui) = self.ui_state.lock() {
                ui.fps = fps;
            }
            self.fps_window_start = Instant::now();
            self.fps_frames = 0;
        }
    }

    /// The interval between render ticks: the fastest output refresh rate, or
    /// 60 Hz when no output reports a mode.
    fn render_interval(&self) -> Duration {
        self.surfaces
            .iter()
            .map(|surface| surface.refresh_interval)
            .min()
            .unwrap_or(DEFAULT_REFRESH_INTERVAL)
    }

    /// Updates the **Engine Status** shown in the **Engine Settings UI**.
    fn refresh_status(&mut self) {
        let engine = self
            .surfaces
            .iter()
            .filter_map(|surface| surface.renderer.as_ref())
            .map(|renderer| renderer.engine)
            .find(|engine| !engine.is_null());
        if let Some(engine) = engine {
            // SAFETY: the engine lives in a Renderer owned by the daemon and is
            // only read from the daemon thread.
            let identity = (engine as usize, unsafe { we_engine_revision(engine) });
            if self.status_engine == Some(identity) {
                return;
            }
            self.status_engine = Some(identity);
            let status = unsafe { engine_status(engine) };
            let clips = unsafe { engine_clips(engine) };
            if let Ok(mut ui) = self.ui_state.lock() {
                ui.status = status;
                ui.clips = clips;
            }
            return;
        }
        self.status_engine = None;
        let mtime = self.config_path.as_deref().and_then(config_mtime);
        if self.status_refreshed && self.status_refreshed_config_mtime == mtime {
            return;
        }
        self.status_refreshed = true;
        self.status_refreshed_config_mtime = mtime;
        let (status, clips) = match self.config_path.as_deref() {
            Some(path) => engine_snapshot_from_config(path),
            None => (Default::default(), Vec::new()),
        };
        if let Ok(mut ui) = self.ui_state.lock() {
            ui.status = status;
            ui.clips = clips;
        }
    }

    fn poll_surface(&mut self, index: usize) {
        let config_path = self.config_path.as_deref();
        let wl_display = self.wl_display;
        let Some(mtime) = config_path.and_then(config_mtime) else {
            return;
        };
        // Retry once the Engine Configuration changes; an unchanged or missing
        // config finds no new mtime and leaves the surface transparent without
        // re-probing the Clip Folder every poll.
        let should_retry = {
            let Some(renderer) = self.surfaces[index].renderer.as_ref() else {
                return;
            };
            renderer.engine.is_null() && renderer.engine_retry_config_mtime != Some(mtime)
        };
        if !should_retry {
            return;
        }
        if let Some(renderer) = self.surfaces[index].renderer.as_mut() {
            renderer.engine_retry_config_mtime = Some(mtime);
            renderer.create_engine(wl_display, config_path);
        }
    }

    /// Renders one **Background Surface**: presents a new frame when libmpv
    /// has one, and a transparent frame when nothing is playable.
    fn render_at(&mut self, index: usize) {
        let presentation = self.surfaces[index].presentation;
        let needs_present = std::mem::take(&mut self.surfaces[index].needs_present);
        let outcome = {
            let Some(renderer) = self.surfaces[index].renderer.as_mut() else {
                return;
            };
            if renderer.is_playing() {
                if renderer.present_playlist_frame() {
                    Outcome::Playlist
                } else {
                    Outcome::Unchanged
                }
            } else if presentation != Presentation::Transparent || needs_present {
                if renderer.present_transparent_frame() {
                    Outcome::Transparent
                } else {
                    Outcome::Unchanged
                }
            } else {
                // Nothing playable and already transparent: still call into the
                // engine, whose render entry point reloads the Engine
                // Configuration.
                renderer.pump_engine();
                Outcome::Unchanged
            }
        };
        match outcome {
            Outcome::Playlist => {
                self.fps_frames = self.fps_frames.saturating_add(1);
                if presentation != Presentation::Playlist {
                    let label = self.output_label(&self.surfaces[index].output);
                    log_warn(&format!("showing the Wallpaper Playlist on {label}"));
                }
                self.surfaces[index].presentation = Presentation::Playlist;
            }
            Outcome::Transparent => {
                if presentation != Presentation::Transparent {
                    let label = self.output_label(&self.surfaces[index].output);
                    log_warn(&format!(
                        "no playable Wallpaper Clips for {label}; leaving it transparent"
                    ));
                }
                self.surfaces[index].presentation = Presentation::Transparent;
            }
            Outcome::Unchanged => {}
        }
    }

    /// Applies the configured size and scale: resizes the `wl_egl_window` and
    /// the engine, or creates the EGL/GL renderer on the first configure.
    fn apply_surface_size(&mut self, index: usize) {
        let (logical_size, scale) = {
            let surface = &mut self.surfaces[index];
            // wl_surface v3+ carries the buffer scale; older surfaces ignore it.
            let _ = surface.layer_surface.set_buffer_scale(surface.scale);
            (surface.logical_size, surface.scale)
        };
        if logical_size.0 == 0 || logical_size.1 == 0 {
            return;
        }
        let pixel_size = (logical_size.0 * scale, logical_size.1 * scale);
        if self.surfaces[index].renderer.is_none() {
            if let Err(err) = self.create_renderer(index, pixel_size) {
                log_warn(&format!(
                    "cannot render a Background Surface: {err}; leaving it transparent"
                ));
                return;
            }
        } else if self.surfaces[index]
            .renderer
            .as_mut()
            .is_some_and(|renderer| renderer.resize(pixel_size))
        {
            self.surfaces[index].needs_present = true;
        }
        self.render_at(index);
    }

    fn create_renderer(&mut self, index: usize, pixel_size: (u32, u32)) -> Result<(), String> {
        let egl = self.egl;
        let egl_display = self.egl_display;
        let egl_config = self.egl_config;
        let wl_display = self.wl_display;
        let config_path = self.config_path.as_deref();
        let wl_egl_window = WlEglSurface::new(
            self.surfaces[index].layer_surface.wl_surface().id(),
            pixel_size.0 as i32,
            pixel_size.1 as i32,
        )
        .map_err(|err| format!("cannot create the wl_egl_window: {err}"))?;
        let egl_surface = unsafe {
            egl.create_window_surface(
                egl_display,
                egl_config,
                wl_egl_window.ptr() as egl::NativeWindowType,
                None,
            )
        }
        .map_err(|err| format!("cannot create the EGL window surface: {err:?}"))?;
        let egl_context =
            match egl.create_context(egl_display, egl_config, None, &EGL_CONTEXT_ATTRIBUTES) {
                Ok(context) => context,
                Err(err) => {
                    let _ = egl.destroy_surface(egl_display, egl_surface);
                    return Err(format!("cannot create the EGL context: {err:?}"));
                }
            };
        if let Err(err) = egl.make_current(
            egl_display,
            Some(egl_surface),
            Some(egl_surface),
            Some(egl_context),
        ) {
            // Nothing was presented yet, so tear the half-built renderer down.
            let _ = egl.destroy_context(egl_display, egl_context);
            let _ = egl.destroy_surface(egl_display, egl_surface);
            return Err(format!("cannot make the EGL context current: {err:?}"));
        }
        let mut renderer = Renderer {
            egl,
            egl_display,
            egl_surface,
            egl_context,
            wl_egl_window,
            pixel_size,
            engine: ptr::null_mut(),
            engine_retry_config_mtime: config_path.and_then(config_mtime),
            reported_failure: false,
        };
        renderer.create_engine(wl_display, config_path);
        self.surfaces[index].renderer = Some(renderer);
        Ok(())
    }
}

/// What a render tick did to a **Background Surface**.
enum Outcome {
    Unchanged,
    Playlist,
    Transparent,
}

impl Renderer {
    fn resize(&mut self, pixel_size: (u32, u32)) -> bool {
        if self.pixel_size == pixel_size {
            return false;
        }
        self.wl_egl_window
            .resize(pixel_size.0 as i32, pixel_size.1 as i32, 0, 0);
        self.pixel_size = pixel_size;
        if !self.engine.is_null() {
            unsafe { we_engine_resize(self.engine, pixel_size.0 as i32, pixel_size.1 as i32) };
        }
        true
    }

    fn is_playing(&self) -> bool {
        !self.engine.is_null() && unsafe { we_engine_is_playing(self.engine) } != 0
    }

    fn create_engine(&mut self, wl_display: *mut c_void, config_path: Option<&Path>) {
        let config_path =
            config_path.and_then(|path| CString::new(path.as_os_str().as_bytes()).ok());
        let config_path_ptr = config_path
            .as_ref()
            .map_or(ptr::null(), |path| path.as_ptr());
        let engine = unsafe {
            we_engine_create_from_config_gl(
                config_path_ptr,
                Some(get_proc_address),
                self.egl as *const Egl as *mut c_void,
                wl_display,
            )
        };
        if engine.is_null() {
            log_warn("no playable Wallpaper Clips yet; leaving the Background Surface transparent");
        }
        self.engine = engine;
    }

    /// Renders the next **Wallpaper Clip** frame when libmpv has one ready and
    /// presents it; returns whether a frame was presented.
    fn present_playlist_frame(&mut self) -> bool {
        if self.engine.is_null() {
            // Nothing to render; the poll retries engine creation on config change.
            return false;
        }
        if unsafe { we_engine_has_frame(self.engine) } != 1 {
            return false;
        }
        if let Err(problem) = self.make_context_current() {
            self.report_failure(format!("cannot make the EGL context current: {problem}"));
            return false;
        }
        let (width, height) = (self.pixel_size.0 as i32, self.pixel_size.1 as i32);
        // Clear first so any area the Wallpaper Clip does not cover stays black
        // instead of showing a previous or transparent frame.
        unsafe {
            gl::ClearColor(0.0, 0.0, 0.0, 1.0);
            gl::Clear(gl::COLOR_BUFFER_BIT);
        }
        let status =
            unsafe { we_engine_render_gl(self.engine, 0, gl::RGBA8 as i32, width, height) };
        match status {
            // A new frame was rendered into the default framebuffer.
            0 => {}
            // libmpv has no new frame ready yet.
            1 => return false,
            _ => {
                self.report_failure(format!("rendering the Wallpaper Clip failed ({status})"));
                return false;
            }
        }
        if let Err(err) = self.egl.swap_buffers(self.egl_display, self.egl_surface) {
            self.report_failure(format!("cannot present the rendered frame: {err:?}"));
            return false;
        }
        self.reported_failure = false;
        true
    }

    /// Presents a fully transparent frame so the compositor's own background
    /// shows through while the **Background Surface** stays mapped.
    fn present_transparent_frame(&mut self) -> bool {
        if let Err(problem) = self.make_context_current() {
            self.report_failure(format!("cannot make the EGL context current: {problem}"));
            return false;
        }
        // SAFETY: the GL entry points were loaded at startup and the context is
        // current on this thread.
        unsafe {
            gl::ClearColor(0.0, 0.0, 0.0, 0.0);
            gl::Clear(gl::COLOR_BUFFER_BIT);
        }
        if let Err(err) = self.egl.swap_buffers(self.egl_display, self.egl_surface) {
            self.report_failure(format!("cannot present a transparent frame: {err:?}"));
            return false;
        }
        self.reported_failure = false;
        true
    }

    /// Calls into the engine without presenting anything. Its has-frame entry
    /// point is where an **Engine Configuration** change reloads the
    /// **Wallpaper Playlist**, so a stopped engine still needs this.
    fn pump_engine(&mut self) {
        if self.engine.is_null() {
            return;
        }
        let _ = unsafe { we_engine_has_frame(self.engine) };
    }

    /// Logs a render failure once until the next frame is presented.
    fn report_failure(&mut self, message: String) {
        if !self.reported_failure {
            log_warn(&message);
            self.reported_failure = true;
        }
    }

    fn make_context_current(&self) -> Result<(), String> {
        self.egl
            .make_current(
                self.egl_display,
                Some(self.egl_surface),
                Some(self.egl_surface),
                Some(self.egl_context),
            )
            .map_err(|err| format!("{err:?}"))
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // libmpv releases its GL objects through the context it was created
        // with, so make sure that context is current before destroying it.
        // Teardown: a failure here only means the EGL display is already gone.
        let _ = self.make_context_current();
        if !self.engine.is_null() {
            unsafe { we_engine_destroy(self.engine) };
            self.engine = ptr::null_mut();
        }
        let _ = self.egl.make_current(self.egl_display, None, None, None);
        let _ = self.egl.destroy_surface(self.egl_display, self.egl_surface);
        let _ = self.egl.destroy_context(self.egl_display, self.egl_context);
        // `wl_egl_window` drops after this, before the layer surface's wl_surface.
    }
}

impl CompositorHandler for Daemon {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        wl_surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        let Some(index) = self.surface_index(wl_surface) else {
            return;
        };
        self.surfaces[index].scale = new_factor.max(1) as u32;
        self.apply_surface_size(index);
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _wl_surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
        // The compositor rotates the buffer on scanout; no client-side change.
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _wl_surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        // Rendering is paced by the daemon's own render tick, not wl frame
        // callbacks: a callback armed after a commit never fires when the
        // compositor has no new frame to paint.
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _wl_surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _wl_surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Daemon {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        // `wl_output` and `zxdg_output_v1` can both report the same output.
        if self.surfaces.iter().any(|surface| surface.output == output) {
            return;
        }
        match self.create_background_surface(&output, qh) {
            Ok(surface) => self.surfaces.push(surface),
            Err(err) => log_warn(&format!(
                "cannot create a Background Surface for {}: {err}",
                self.output_label(&output)
            )),
        }
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        // A mode or scale change makes the compositor send a new configure.
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        let before = self.surfaces.len();
        self.surfaces.retain(|surface| surface.output != output);
        if self.surfaces.len() < before {
            log_warn("destroyed the Background Surface of a removed output");
        }
    }
}

impl LayerShellHandler for Daemon {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, layer: &LayerSurface) {
        let Some(index) = self.layer_surface_index(layer) else {
            return;
        };
        self.surfaces.remove(index);
        log_warn("the compositor closed a Background Surface; destroyed it");
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        let Some(index) = self.layer_surface_index(layer) else {
            return;
        };
        let output = self.surfaces[index].output.clone();
        let info = self.output_state.info(&output);
        let scale = info
            .as_ref()
            .map_or(1, |info| info.scale_factor.max(1) as u32);
        let (width, height) = configure.new_size;
        let logical_size = if width > 0 && height > 0 {
            (width, height)
        } else {
            // The compositor left the size to us: fill the output's current mode.
            let Some((mode_width, mode_height)) = current_mode_size(info.as_ref()) else {
                log_warn("Background Surface configured without a usable size");
                return;
            };
            (
                (mode_width / scale as i32).max(1) as u32,
                (mode_height / scale as i32).max(1) as u32,
            )
        };
        self.surfaces[index].logical_size = logical_size;
        self.surfaces[index].scale = scale;
        self.surfaces[index].refresh_interval = refresh_interval(info.as_ref());
        self.apply_surface_size(index);
    }
}

impl ProvidesRegistryState for Daemon {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    registry_handlers![OutputState];
}

delegate_registry!(Daemon);
delegate_dispatch2!(Daemon);
