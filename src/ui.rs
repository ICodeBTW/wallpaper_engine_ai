//! The **Engine Settings UI**: a local web app and JSON API served on
//! `127.0.0.1` with a per-session token required on API requests.

mod assets;
mod browser;
mod clip_stream;
mod embedded_ui;
mod fs_browser;
mod http;
mod http_support;
mod session;
mod system;

pub use browser::{open_engine_settings_ui, open_in_browser};
pub use http::{ClipInfo, EngineStatus, SettingsServer, UiState};
pub use session::{DEFAULT_PORT, UiSession, read_session, settings_port, write_session};

/// The session file the daemon writes so `wallpaper-engine ui` can find the
/// listening port and the per-session token.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfo {
    pub port: u16,
    pub token: String,
}

/// The tokenized URL `wallpaper-engine ui` opens in the browser.
pub fn engine_settings_url(session: &SessionInfo) -> String {
    format!("http://127.0.0.1:{}/?token={}", session.port, session.token)
}
