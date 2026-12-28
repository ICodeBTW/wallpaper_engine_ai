//! The **Engine Settings UI**: an embedded local web page and JSON API served
//! on `127.0.0.1` with a per-session token required on API requests.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use serde::{Deserialize, Serialize};
use tiny_http::{Header, Request, Response, Server};

use crate::{
    EngineConfiguration, default_config_path, read_engine_configuration, write_engine_configuration,
};

/// The live state shown in the **Engine Settings UI**.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EngineStatus {
    pub playable_clip_count: usize,
    pub skipped_files: Vec<String>,
    pub current_clip: Option<String>,
}

struct ServerState {
    config_path: PathBuf,
    status: Arc<Mutex<EngineStatus>>,
}

/// A running **Engine Settings UI** server. Bind it, then call [`Self::spawn`]
/// to accept requests on a background thread.
pub struct SettingsServer {
    server: Arc<Server>,
    port: u16,
    token: String,
    state: Arc<ServerState>,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl SettingsServer {
    /// Binds the server on `127.0.0.1:<port>` (`0` picks an ephemeral port) and
    /// generates a fresh per-session token.
    pub fn bind(
        config_path: PathBuf,
        status: Arc<Mutex<EngineStatus>>,
        port: u16,
    ) -> Result<Self, String> {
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
            port,
            token,
            state: Arc::new(ServerState {
                config_path,
                status,
            }),
            handle: Mutex::new(None),
        })
    }

    /// The port the server is listening on.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The per-session token API requests and the browser URL must carry.
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Starts accepting requests on a background thread.
    pub fn spawn(&self) {
        let mut handle = self.handle.lock().expect("settings server handle lock");
        if handle.is_some() {
            return;
        }
        let server = Arc::clone(&self.server);
        let state = Arc::clone(&self.state);
        let token = self.token.clone();
        *handle = Some(thread::spawn(move || {
            while let Ok(request) = server.recv() {
                handle_request(request, &state, &token);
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

    if path == "/" && method == "GET" {
        let response = Response::from_string(EMBEDDED_UI).with_header(
            Header::from_bytes("Content-Type", "text/html; charset=utf-8")
                .expect("valid content-type"),
        );
        let _ = request.respond(response);
        return;
    }

    if path.starts_with("/api/") && !authorized(&params, token) {
        respond_json(request, 401, &serde_json::json!({"error": "unauthorized"}));
        return;
    }

    match (method.as_str(), path) {
        ("GET", "/api/status") => {
            let status = state
                .status
                .lock()
                .map(|status| status.clone())
                .unwrap_or_default();
            respond_json(request, 200, &status);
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
        _ => respond_json(request, 404, &serde_json::json!({"error": "not found"})),
    }
}

const MAX_CONFIG_BODY: usize = 64 * 1024;

fn authorized(params: &[(String, String)], token: &str) -> bool {
    params
        .iter()
        .any(|(name, value)| name == "token" && value == token)
}

#[derive(Serialize)]
struct FsListing {
    path: String,
    parent: Option<String>,
    directories: Vec<DirectoryEntry>,
}

#[derive(Serialize)]
struct DirectoryEntry {
    name: String,
    path: String,
}

fn respond_fs(request: Request, params: &[(String, String)]) {
    let requested = params
        .iter()
        .find(|(name, _)| name == "path")
        .map(|(_, value)| value.as_str());
    let path = resolve_fs_path(requested);
    let metadata = match fs::metadata(&path) {
        Ok(metadata) => metadata,
        Err(_) => {
            respond_json(
                request,
                404,
                &serde_json::json!({"error": "directory not found"}),
            );
            return;
        }
    };
    if !metadata.is_dir() {
        respond_json(
            request,
            400,
            &serde_json::json!({"error": "path is not a directory"}),
        );
        return;
    }
    let entries = match fs::read_dir(&path) {
        Ok(entries) => entries,
        Err(err) => {
            respond_json(
                request,
                500,
                &serde_json::json!({"error": format!("cannot list directory: {err}")}),
            );
            return;
        }
    };
    let mut directories: Vec<DirectoryEntry> = entries
        .flatten()
        .filter_map(|entry| {
            let entry_path = entry.path();
            if !entry_path.is_dir() {
                return None;
            }
            Some(DirectoryEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                path: entry_path.to_string_lossy().into_owned(),
            })
        })
        .collect();
    directories.sort_by(|left, right| left.name.cmp(&right.name));

    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(|parent| parent.to_string_lossy().into_owned());
    respond_json(
        request,
        200,
        &FsListing {
            path: path.to_string_lossy().into_owned(),
            parent,
            directories,
        },
    );
}

fn resolve_fs_path(requested: Option<&str>) -> PathBuf {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    match requested {
        Some("") | None => home().unwrap_or_else(|| PathBuf::from("/")),
        Some("~") => home().unwrap_or_else(|| PathBuf::from("/")),
        Some(value) if value.starts_with("~/") => home()
            .map(|home| home.join(&value[2..]))
            .unwrap_or_else(|| PathBuf::from(value)),
        Some(value) => PathBuf::from(value),
    }
}

fn respond_json<T: Serialize>(request: Request, status: u16, body: &T) {
    let data = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let response = Response::from_data(data)
        .with_status_code(status)
        .with_header(
            Header::from_bytes("Content-Type", "application/json").expect("valid content-type"),
        );
    let _ = request.respond(response);
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (percent_decode(name), percent_decode(value))
        })
        .collect()
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'%' if index + 2 < bytes.len() => {
                let high = hex_value(bytes[index + 1]);
                let low = hex_value(bytes[index + 2]);
                if let (Some(high), Some(low)) = (high, low) {
                    out.push(high * 16 + low);
                    index += 3;
                } else {
                    out.push(b'%');
                    index += 1;
                }
            }
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// The default port the **Engine Settings UI** listens on.
pub const DEFAULT_PORT: u16 = 8765;

/// The port the daemon binds, read from `WALLPAPER_ENGINE_PORT` when set.
pub fn settings_port() -> Result<u16, String> {
    match std::env::var("WALLPAPER_ENGINE_PORT") {
        Ok(value) => {
            let port = value
                .parse::<u16>()
                .map_err(|_| format!("invalid WALLPAPER_ENGINE_PORT value '{value}'"))?;
            if port == 0 {
                return Err("WALLPAPER_ENGINE_PORT must not be 0".to_string());
            }
            Ok(port)
        }
        Err(std::env::VarError::NotPresent) => Ok(DEFAULT_PORT),
        Err(err) => Err(format!("cannot read WALLPAPER_ENGINE_PORT: {err}")),
    }
}

/// The session file the daemon writes so `wallpaper-engine ui` can find the
/// listening port and the per-session token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub port: u16,
    pub token: String,
}

/// Writes the per-session token and port beside the **Engine Configuration**.
pub fn write_session(port: u16, token: &str) -> Result<PathBuf, String> {
    let config = default_config_path().ok_or_else(|| {
        "HOME is not set; cannot locate the Engine Settings UI session".to_string()
    })?;
    let path = config.with_file_name("session");
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    let contents = format!("port={port}\ntoken={token}\n");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    use std::io::Write as _;
    file.write_all(contents.as_bytes())
        .map_err(|err| format!("cannot write {}: {err}", path.display()))?;
    Ok(path)
}

/// Reads the session file written by the running daemon.
pub fn read_session() -> Result<SessionInfo, String> {
    let config = default_config_path().ok_or_else(|| {
        "HOME is not set; cannot locate the Engine Settings UI session".to_string()
    })?;
    let path = config.with_file_name("session");
    let contents = fs::read_to_string(&path).map_err(|err| {
        format!(
            "cannot read the Engine Settings UI session {} (is wallpaper-engine daemon running?): {err}",
            path.display()
        )
    })?;
    let mut port = None;
    let mut token = None;
    for line in contents.lines() {
        match line.split_once('=') {
            Some(("port", value)) => port = value.trim().parse::<u16>().ok(),
            Some(("token", value)) => token = Some(value.trim().to_string()),
            _ => {}
        }
    }
    let port = port.ok_or_else(|| format!("no port in {}", path.display()))?;
    let token = token
        .filter(|token| !token.is_empty())
        .ok_or_else(|| format!("no token in {}", path.display()))?;
    Ok(SessionInfo { port, token })
}

/// Removes the session file when the daemon stops.
pub fn remove_session() {
    if let Some(config) = default_config_path() {
        let _ = fs::remove_file(config.with_file_name("session"));
    }
}

/// The tokenized URL `wallpaper-engine ui` opens in the browser.
pub fn engine_settings_url(port: u16, token: &str) -> String {
    format!("http://127.0.0.1:{port}/?token={token}")
}

/// Opens the **Engine Settings UI** at the tokenized URL of the running
/// daemon.
pub fn open_engine_settings_ui() -> Result<(), String> {
    let session = read_session()?;
    let url = engine_settings_url(session.port, &session.token);
    open_in_browser(&url)
}

/// A running **Engine Settings UI** server plus the session file that
/// `wallpaper-engine ui` reads. Dropping it stops the server and removes the
/// session file.
pub struct UiSession {
    server: SettingsServer,
    session_path: PathBuf,
}

impl UiSession {
    /// Binds the configured port, writes the session file, and starts serving.
    pub fn start(config_path: PathBuf, status: Arc<Mutex<EngineStatus>>) -> Result<Self, String> {
        let port = settings_port()?;
        let server = SettingsServer::bind(config_path, status, port)?;
        let session_path = write_session(server.port(), server.token())?;
        server.spawn();
        Ok(Self {
            server,
            session_path,
        })
    }

    /// The port the server is listening on.
    pub fn port(&self) -> u16 {
        self.server.port()
    }

    /// The tokenized URL of the running **Engine Settings UI**.
    pub fn url(&self) -> String {
        engine_settings_url(self.server.port(), self.server.token())
    }
}

impl Drop for UiSession {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.session_path);
    }
}

/// Opens a URL in the user's browser.
pub fn open_in_browser(url: &str) -> Result<(), String> {
    let status = std::process::Command::new("xdg-open")
        .arg(url)
        .status()
        .map_err(|err| format!("cannot launch xdg-open: {err}"))?;
    if !status.success() {
        return Err(format!("xdg-open exited with {status}"));
    }
    Ok(())
}
const EMBEDDED_UI: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Engine Settings</title>
<style>
body { font-family: system-ui, sans-serif; max-width: 44rem; margin: 2rem auto; padding: 0 1rem; line-height: 1.4; }
h1 { font-size: 1.4rem; }
fieldset { border: 1px solid #bbb; padding: 1rem; margin: 0 0 1.5rem; }
.row { display: flex; gap: 0.5rem; align-items: center; margin: 0.5rem 0; }
.row input[type=text] { flex: 1; min-width: 0; }
.row label { min-width: 7rem; }
#browser { border: 1px solid #bbb; padding: 0.75rem; margin: 0.5rem 0; }
#browser ul { list-style: none; padding-left: 1rem; max-height: 16rem; overflow: auto; }
#browser li button { background: none; border: 0; color: #0645ad; cursor: pointer; padding: 0.1rem 0; text-align: left; }
#browser-path { font-family: monospace; word-break: break-all; }
dl { display: grid; grid-template-columns: max-content 1fr; gap: 0.25rem 1rem; }
dt { font-weight: 600; }
dd { margin: 0; word-break: break-all; }
</style>
</head>
<body>
<h1>Engine Settings</h1>
<fieldset>
<legend>Engine Configuration</legend>
<form id="config">
<div class="row">
<label for="clip_dir">Clip Folder</label>
<input id="clip_dir" name="clip_dir" type="text" placeholder="/home/user/Videos/clips">
<button id="browse" type="button">Browse</button>
</div>
<div id="browser" hidden>
<div id="browser-path"></div>
<ul id="browser-list"></ul>
<button id="browser-use" type="button">Use This Folder</button>
</div>
<div class="row">
<label for="mute">Mute</label>
<input id="mute" name="mute" type="checkbox">
</div>
<div class="row">
<label for="fit_mode">Fit Mode</label>
<select id="fit_mode" name="fit_mode">
<option value="cover">cover</option>
</select>
</div>
<div class="row">
<button type="submit">Save</button>
<span id="save-state"></span>
</div>
</form>
</fieldset>
<fieldset>
<legend>Engine Status</legend>
<dl>
<dt>Playable clip count</dt>
<dd id="playable">-</dd>
<dt>Skipped files</dt>
<dd id="skipped">-</dd>
<dt>Current Wallpaper Clip</dt>
<dd id="current">-</dd>
</dl>
</fieldset>
<script>
const token = new URLSearchParams(location.search).get('token') || '';
const configForm = document.getElementById('config');
const clipDir = document.getElementById('clip_dir');
const mute = document.getElementById('mute');
const fitMode = document.getElementById('fit_mode');
const saveState = document.getElementById('save-state');
const browser = document.getElementById('browser');
const browserPath = document.getElementById('browser-path');
const browserList = document.getElementById('browser-list');
const browserUse = document.getElementById('browser-use');
let browsing = null;

async function api(path, options) {
  const url = new URL(path, location.origin);
  url.searchParams.set('token', token);
  const response = await fetch(url, options);
  const data = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(data.error || ('HTTP ' + response.status));
  }
  return data;
}

async function loadConfig() {
  try {
    const config = await api('/api/config');
    clipDir.value = config.clip_dir || '';
    mute.checked = !!config.mute;
    fitMode.value = config.fit_mode || 'cover';
  } catch (err) {
    saveState.textContent = err.message;
  }
}

async function loadStatus() {
  try {
    const status = await api('/api/status');
    document.getElementById('playable').textContent = String(status.playable_clip_count);
    document.getElementById('skipped').textContent = status.skipped_files.length
      ? status.skipped_files.join(', ')
      : 'none';
    document.getElementById('current').textContent = status.current_clip || 'none';
  } catch (err) {
    document.getElementById('playable').textContent = err.message;
  }
}

function makeDirectoryButton(label, path, navigate) {
  const button = document.createElement('button');
  button.type = 'button';
  button.textContent = label;
  button.addEventListener('click', () => navigate(path));
  const item = document.createElement('li');
  item.appendChild(button);
  return item;
}

async function loadDirectories(path) {
  try {
    const listing = await api('/api/fs' + (path ? '?path=' + encodeURIComponent(path) : ''));
    browsing = listing.path;
    browserPath.textContent = listing.path;
    browserList.replaceChildren();
    if (listing.parent) {
      browserList.appendChild(makeDirectoryButton('..', listing.parent, loadDirectories));
    }
    for (const directory of listing.directories) {
      browserList.appendChild(
        makeDirectoryButton(directory.name + '/', directory.path, loadDirectories)
      );
    }
  } catch (err) {
    browsing = null;
    browserPath.textContent = err.message;
    browserList.replaceChildren();
  }
}

document.getElementById('browse').addEventListener('click', () => {
  browser.hidden = false;
  loadDirectories(clipDir.value || null);
});

browserUse.addEventListener('click', () => {
  if (browsing) {
    clipDir.value = browsing;
    browser.hidden = true;
  }
});

configForm.addEventListener('submit', async (event) => {
  event.preventDefault();
  saveState.textContent = 'Saving...';
  try {
    await api('/api/config', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({
        clip_dir: clipDir.value || null,
        mute: mute.checked,
        fit_mode: fitMode.value,
      }),
    });
    saveState.textContent = 'Saved';
    loadStatus();
  } catch (err) {
    saveState.textContent = err.message;
  }
});

loadConfig();
loadStatus();
setInterval(loadStatus, 1500);
</script>
</body>
</html>
"##;
