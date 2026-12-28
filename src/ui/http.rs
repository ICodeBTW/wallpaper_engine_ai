use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

use serde::{Deserialize, Serialize};
use tiny_http::{Header, Request, Response, Server};

use super::SessionInfo;
use super::embedded_ui::EMBEDDED_UI;
use super::fs_browser::respond_fs;
use crate::{EngineConfiguration, read_engine_configuration, write_engine_configuration};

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
    session: SessionInfo,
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
            session: SessionInfo { port, token },
            state: Arc::new(ServerState {
                config_path,
                status,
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

pub(super) fn respond_json<T: Serialize>(request: Request, status: u16, body: &T) {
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
