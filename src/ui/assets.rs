use std::fs;
use std::path::{Component, Path, PathBuf};

use tiny_http::{Header, Request, Response};

use super::embedded_ui::EMBEDDED_UI;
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
        respond_not_found(request);
        return;
    };
    let decoded = percent_decode_path(raw_path);
    let relative = decoded.trim_start_matches('/');
    if relative.is_empty() {
        respond_not_found(request);
        return;
    }
    let mut full = dir.to_path_buf();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => full.push(part),
            _ => {
                respond_not_found(request);
                return;
            }
        }
    }
    let Ok(body) = fs::read(&full) else {
        respond_not_found(request);
        return;
    };
    if !full.is_file() {
        respond_not_found(request);
        return;
    }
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

fn respond_not_found(request: Request) {
    let response = Response::from_string("not found")
        .with_status_code(404)
        .with_header(header("Content-Type", "text/plain; charset=utf-8"));
    let _ = request.respond(response);
}

fn header(name: &'static str, value: &'static str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("valid header")
}

fn content_type(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase());
    match extension.as_deref() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") | Some("mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("json") | Some("map") => "application/json",
        Some("woff") => "font/woff",
        Some("woff2") => "font/woff2",
        Some("ttf") => "font/ttf",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn percent_decode_path(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            out.push(high * 16 + low);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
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
