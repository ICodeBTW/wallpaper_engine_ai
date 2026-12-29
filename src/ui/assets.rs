use std::fs;
use std::path::{Component, Path, PathBuf};

use tiny_http::{Request, Response};

use super::embedded_ui::EMBEDDED_UI;
use super::http_support::{content_type, header, percent_decode, respond_plain};
use crate::{home_dir, log_warn};

/// The installed **Engine Settings UI** build directory.
pub(super) fn default_ui_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("WALLPAPER_ENGINE_UI_DIR").filter(|value| !value.is_empty())
    {
        return Some(PathBuf::from(dir));
    }
    home_dir().map(|home| home.join(".local/share/wallpaper_engine/ui"))
}

pub(super) fn ui_index_present(ui_dir: Option<&Path>) -> bool {
    ui_dir.is_some_and(|dir| dir.join("index.html").is_file())
}

pub(super) fn warn_if_ui_missing(ui_dir: Option<&Path>) {
    if ui_index_present(ui_dir) {
        return;
    }
    let location = ui_dir
        .map(|dir| dir.display().to_string())
        .unwrap_or_else(|| "<unset>".to_string());
    log_warn(&format!(
        "Engine Settings UI build not found at {location}; serving the built-in fallback (run scripts/build-ui.sh)"
    ));
}

/// Serves the installed `index.html`, or the embedded fallback page when the
/// React build is missing.
pub(super) fn respond_index(request: Request, ui_dir: Option<&Path>) {
    let index = ui_dir
        .map(|dir| dir.join("index.html"))
        .and_then(|path| fs::read(path).ok());
    let (status, body) = match index {
        Some(body) => (200, body),
        None => (503, EMBEDDED_UI.as_bytes().to_vec()),
    };
    let response = Response::from_data(body)
        .with_status_code(status)
        .with_header(header("Content-Type", "text/html; charset=utf-8"))
        .with_header(header("Cache-Control", "no-store"));
    let _ = request.respond(response);
}

/// Serves one static file from the installed **Engine Settings UI** build.
pub(super) fn respond_static(request: Request, ui_dir: Option<&Path>, raw_path: &str) {
    let Some(dir) = ui_dir else {
        respond_plain(request, 404, "not found".to_string());
        return;
    };
    let decoded = percent_decode(raw_path, false);
    let relative = decoded.trim_start_matches('/');
    if relative.is_empty() {
        respond_plain(request, 404, "not found".to_string());
        return;
    }
    let mut full = dir.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => full.push(part),
            _ => {
                respond_plain(request, 404, "not found".to_string());
                return;
            }
        }
    }
    if !full.is_file() {
        respond_plain(request, 404, "not found".to_string());
        return;
    }
    let Ok(body) = fs::read(&full) else {
        respond_plain(request, 404, "not found".to_string());
        return;
    };
    let cache = if relative.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let response = Response::from_data(body)
        .with_status_code(200)
        .with_header(header("Content-Type", content_type(relative)))
        .with_header(header("Cache-Control", cache));
    let _ = request.respond(response);
}
