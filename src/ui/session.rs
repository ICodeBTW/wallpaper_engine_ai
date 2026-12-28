use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use super::http::{EngineStatus, SettingsServer};
use super::{SessionInfo, engine_settings_url};
use crate::default_config_path;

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

fn session_path() -> Result<PathBuf, String> {
    let config = default_config_path().ok_or_else(|| {
        "HOME is not set; cannot locate the Engine Settings UI session".to_string()
    })?;
    Ok(config.with_file_name("session"))
}

/// Writes the per-session token and port beside the **Engine Configuration**.
pub fn write_session(session: &SessionInfo) -> Result<PathBuf, String> {
    let path = session_path()?;
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("cannot create {}: {err}", parent.display()))?;
    }
    let contents = format!("port={}\ntoken={}\n", session.port, session.token);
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
    let path = session_path()?;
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
        let session_path = write_session(server.session_info())?;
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
        engine_settings_url(self.server.session_info())
    }
}

impl Drop for UiSession {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.session_path);
    }
}
