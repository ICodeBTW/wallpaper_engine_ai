use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use serde::{Deserialize, Serialize};
use tiny_http::{Request, Response, Server};

use super::SessionInfo;
use super::assets::{default_ui_dir, respond_index, respond_static, warn_if_ui_missing};
use super::clip_stream;
use super::fs_browser::respond_fs;
use super::http_support::{header, percent_decode};
use super::system::{self, CpuSampler};
use crate::{
    EngineConfiguration, clip_folder_candidates, expand_home, read_engine_configuration,
    write_engine_configuration,
};

/// The live state shown in the **Engine Settings UI**.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EngineStatus {
    pub playable_clip_count: usize,
    pub skipped_files: Vec<String>,
    pub current_clip: Option<String>,
}

/// One playable **Wallpaper Clip** in the running **Wallpaper Playlist**.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipInfo {
    pub index: usize,
    pub name: String,
    pub path: String,
}

/// The shared state the daemon publishes to the **Engine Settings UI**.
#[derive(Clone, Debug, Default)]
pub struct UiState {
    pub status: EngineStatus,
    pub clips: Vec<ClipInfo>,
    pub fps: f64,
}

struct ServerState {
    config_path: PathBuf,
    ui: Arc<Mutex<UiState>>,
    ui_dir: Option<PathBuf>,
    sampler: Mutex<CpuSampler>,
}

/// A running **Engine Settings UI** server. Bind it, then call [`Self::spawn`]
/// to accept requests on a background thread.
pub struct SettingsServer {
    server: Arc<Server>,
    session: SessionInfo,
    state: Arc<ServerState>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl SettingsServer {
    /// Binds the server on `127.0.0.1:<port>` (`0` picks an ephemeral port) and
    /// generates a fresh per-session token.
    pub fn bind(config_path: PathBuf, ui: Arc<Mutex<UiState>>, port: u16) -> Result<Self, String> {
        Self::bind_with_ui_dir(config_path, ui, port, default_ui_dir())
    }

    /// Binds the server using an explicit **Engine Settings UI** build
    /// directory (`None` forces the embedded fallback page).
    pub fn bind_with_ui_dir(
        config_path: PathBuf,
        ui: Arc<Mutex<UiState>>,
        port: u16,
        ui_dir: Option<PathBuf>,
    ) -> Result<Self, String> {
        warn_if_ui_missing(ui_dir.as_deref());
        let server = Server::http(("127.0.0.1", port))
            .map_err(|err| format!("cannot bind the Engine Settings UI server: {err}"))?;
        let port = server
            .server_addr()
            .to_ip()
            .map(|addr| addr.port())
            .ok_or_else(|| "the Engine Settings UI server has no IP address".to_string())?;
        let token = generate_token()?;
        Ok(Self {
            server: Arc::new(server),
            session: SessionInfo { port, token },
            state: Arc::new(ServerState {
                config_path,
                ui,
                ui_dir,
                sampler: Mutex::new(CpuSampler::default()),
            }),
            handle: Mutex::new(None),
        })
    }

    /// The port the server is listening on.
    pub fn port(&self) -> u16 {
        self.session.port
    }

    /// The per-session token API requests and the browser URL must carry.
    pub fn token(&self) -> &str {
        &self.session.token
    }

    pub(super) fn session_info(&self) -> &SessionInfo {
        &self.session
    }

    /// Starts accepting requests on a background thread.
    pub fn spawn(&self) {
        let mut handle = self.handle.lock().expect("settings server handle lock");
        if handle.is_some() {
            return;
        }
        let server = Arc::clone(&self.server);
        let state = Arc::clone(&self.state);
        let token = self.session.token.clone();
        *handle = Some(thread::spawn(move || {
            while let Ok(request) = server.recv() {
                // Each request runs on its own thread so a long-lived Wallpaper
                // Clip stream cannot block status polling and other API calls.
                let state = Arc::clone(&state);
                let token = token.clone();
                thread::spawn(move || handle_request(request, &state, &token));
            }
        }));
    }
}

impl Drop for SettingsServer {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(handle) = self.handle.lock().ok().and_then(|mut handle| handle.take()) {
            let _ = handle.join();
        }
    }
}

fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|err| format!("cannot generate the session token: {err}"))?;
    let mut token = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(token, "{byte:02x}");
    }
    Ok(token)
}

fn handle_request(mut request: Request, state: &ServerState, token: &str) {
    let url = request.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let params = parse_query(query);
    let method = request.method().as_str().to_string();

    if path == "/" {
        if method == "GET" || method == "HEAD" {
            respond_index(request, state.ui_dir.as_deref());
        } else {
            respond_method_not_allowed(request);
        }
        return;
    }

    if path.starts_with("/api/") && !authorized(&params, token) {
        respond_json(request, 401, &serde_json::json!({"error": "unauthorized"}));
        return;
    }

    if let Some(index) = clip_stream_index(path) {
        if method != "GET" && method != "HEAD" {
            respond_method_not_allowed(request);
            return;
        }
        let clip_path = state
            .ui
            .lock()
            .ok()
            .and_then(|ui| ui.clips.get(index).map(|clip| clip.path.clone()));
        match clip_path {
            Some(clip_path) => clip_stream::respond_clip_stream(request, &clip_path),
            None => respond_json(
                request,
                404,
                &serde_json::json!({"error": "unknown Wallpaper Clip"}),
            ),
        }
        return;
    }

    match (method.as_str(), path) {
        ("GET", "/api/status") => {
            let data = match state.ui.lock() {
                Ok(ui) => serde_json::to_vec(&ui.status).unwrap_or_else(|_| b"{}".to_vec()),
                Err(_) => b"{}".to_vec(),
            };
            respond_json_bytes(request, 200, data);
        }
        ("GET", "/api/clips") => {
            let data = match state.ui.lock() {
                Ok(ui) => serde_json::to_vec(&ClipsResponse { clips: &ui.clips })
                    .unwrap_or_else(|_| b"{\"clips\":[]}".to_vec()),
                Err(_) => b"{\"clips\":[]}".to_vec(),
            };
            respond_json_bytes(request, 200, data);
        }
        ("GET", "/api/system") => {
            let fps = state.ui.lock().map(|ui| ui.fps).unwrap_or(0.0);
            let info = match state.sampler.lock() {
                Ok(mut sampler) => system::collect(fps, &mut sampler),
                Err(_) => system::collect(fps, &mut CpuSampler::default()),
            };
            respond_json(request, 200, &info);
        }
        ("GET", "/api/config") => {
            let config = read_engine_configuration(&state.config_path);
            respond_json(request, 200, &config);
        }
        ("POST", "/api/config") => {
            let mut body = String::new();
            if request
                .as_reader()
                .take(MAX_CONFIG_BODY as u64)
                .read_to_string(&mut body)
                .is_err()
            {
                respond_json(
                    request,
                    400,
                    &serde_json::json!({"error": "cannot read the request body"}),
                );
                return;
            }
            let config: EngineConfiguration = match serde_json::from_str(&body) {
                Ok(config) => config,
                Err(err) => {
                    respond_json(
                        request,
                        400,
                        &serde_json::json!({"error": format!("invalid Engine Configuration: {err}")}),
                    );
                    return;
                }
            };
            match write_engine_configuration(&state.config_path, &config) {
                Ok(()) => respond_json(request, 200, &config),
                Err(err) => respond_json(request, 400, &serde_json::json!({"error": err})),
            }
        }
        ("GET", "/api/fs") => respond_fs(request, &params),
        ("GET", "/api/clip-folder") => {
            let dir = params
                .iter()
                .find(|(name, _)| name == "path")
                .map(|(_, value)| value.clone())
                .or_else(|| read_engine_configuration(&state.config_path).clip_dir);
            let clips = dir
                .filter(|dir| !dir.is_empty())
                .map(|dir| clip_folder_candidates(&expand_home(&dir)))
                .unwrap_or_default();
            respond_json(request, 200, &ClipNamesResponse { clips: &clips });
        }
        _ => {
            if (method == "GET" || method == "HEAD") && !path.starts_with("/api/") {
                respond_static(request, state.ui_dir.as_deref(), path);
            } else {
                respond_json(request, 404, &serde_json::json!({"error": "not found"}));
            }
        }
    }
}

#[derive(Serialize)]
struct ClipsResponse<'a> {
    clips: &'a [ClipInfo],
}

#[derive(Serialize)]
struct ClipNamesResponse<'a> {
    clips: &'a [String],
}

const MAX_CONFIG_BODY: usize = 64 * 1024;

fn clip_stream_index(path: &str) -> Option<usize> {
    let rest = path.strip_prefix("/api/clips/")?;
    let index = rest.strip_suffix("/media")?;
    if index.is_empty() || index.contains('/') {
        return None;
    }
    index.parse::<usize>().ok()
}

fn authorized(params: &[(String, String)], token: &str) -> bool {
    params
        .iter()
        .any(|(name, value)| name == "token" && value == token)
}

pub(super) fn respond_json<T: Serialize>(request: Request, status: u16, body: &T) {
    let data = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    respond_json_bytes(request, status, data);
}

fn respond_json_bytes(request: Request, status: u16, data: Vec<u8>) {
    let response = Response::from_data(data)
        .with_status_code(status)
        .with_header(header("Content-Type", "application/json"))
        .with_header(header("Cache-Control", "no-store"));
    let _ = request.respond(response);
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name, true), percent_decode(value, true))
        })
        .collect()
}

fn respond_method_not_allowed(request: Request) {
    respond_json(
        request,
        405,
        &serde_json::json!({"error": "method not allowed"}),
    );
}
