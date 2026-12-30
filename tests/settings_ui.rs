use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use wallpaper_engine_ai::ui::{ClipInfo, EngineStatus, SettingsServer, UiState};

struct HttpResponse {
    status: u16,
    headers: String,
    body: String,
}

fn request(port: u16, method: &str, path: &str, body: Option<&str>) -> HttpResponse {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let body = body.unwrap_or("");
    let raw_request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(raw_request.as_bytes()).unwrap();

    let mut raw = Vec::new();
    let mut buffer = [0u8; 4096];
    let header_end = loop {
        if let Some(position) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            break position + 4;
        }
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "connection closed before response headers");
        raw.extend_from_slice(&buffer[..read]);
    };
    let headers = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())?
        })
        .unwrap_or(0);
    while raw.len() < header_end + content_length {
        let read = stream.read(&mut buffer).unwrap();
        assert!(read > 0, "connection closed before response body");
        raw.extend_from_slice(&buffer[..read]);
    }
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .expect("response status line");
    HttpResponse {
        status,
        headers,
        body: String::from_utf8_lossy(&raw[header_end..header_end + content_length]).into_owned(),
    }
}

fn temp_config(name: &str, body: &str) -> (PathBuf, PathBuf) {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/test-fixtures/settings")
        .join(format!("{name}-{nonce}"));
    fs::create_dir_all(&dir).unwrap();
    let config = dir.join("config");
    fs::write(&config, body).unwrap();
    (dir, config)
}

fn start_server(config: PathBuf, status: EngineStatus) -> SettingsServer {
    start_server_with_state(config, status, Vec::new(), None)
}

fn start_server_with_state(
    config: PathBuf,
    status: EngineStatus,
    clips: Vec<ClipInfo>,
    ui_dir: Option<PathBuf>,
) -> SettingsServer {
    let state = Arc::new(Mutex::new(UiState {
        status,
        clips,
        fps: 60.0,
    }));
    let server = SettingsServer::bind_with_ui_dir(config, state, 0, ui_dir)
        .expect("settings server should bind an ephemeral port");
    server.spawn();
    server
}

fn encode_query(value: &str) -> String {
    let mut encoded = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(byte as char)
            }
            byte => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    encoded
}

#[test]
fn api_requires_the_session_token_and_returns_engine_configuration() {
    let (dir, config) = temp_config("token", "clip_dir=/tmp/clips\nmute=false\nfit_mode=cover\n");
    let server = start_server(config, EngineStatus::default());
    let port = server.port();
    let token = server.token().to_string();

    let unauthorized = request(port, "GET", "/api/config", None);
    assert_eq!(
        unauthorized.status, 401,
        "API request without a token must be rejected"
    );
    let wrong = request(port, "GET", "/api/config?token=not-the-token", None);
    assert_eq!(
        wrong.status, 401,
        "API request with a wrong token must be rejected"
    );

    let authorized = request(port, "GET", &format!("/api/config?token={token}"), None);
    assert_eq!(authorized.status, 200);
    let body: Value = serde_json::from_str(&authorized.body).unwrap();
    assert_eq!(body["clip_dir"], "/tmp/clips");
    assert_eq!(body["mute"], false);
    assert_eq!(body["fit_mode"], "cover");

    let _ = fs::remove_dir_all(&dir);
}
#[test]
fn root_serves_the_fallback_ui_when_the_build_is_missing() {
    let (dir, config) = temp_config("root", "");
    let server = start_server(config, EngineStatus::default());
    let port = server.port();

    let response = request(port, "GET", "/", None);
    assert_eq!(response.status, 503);
    for marker in [
        "Engine Settings UI build failed",
        "Engine Settings",
        "Clip Folder",
        "Mute",
        "Fit Mode",
        "Engine Status",
        "playable",
        "skipped",
        "current",
    ] {
        assert!(
            response.body.contains(marker),
            "fallback UI should mention {marker:?}"
        );
    }
    assert!(
        response
            .headers
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn root_serves_the_installed_spa_and_static_assets() {
    let (dir, config) = temp_config("spa", "");
    let ui_dir = dir.join("ui");
    fs::create_dir_all(ui_dir.join("assets")).unwrap();
    fs::write(ui_dir.join("index.html"), "<div id=\"root\"></div>").unwrap();
    fs::write(ui_dir.join("assets/app-123.js"), "console.log('spa');").unwrap();
    fs::write(dir.join("secret.txt"), "not served from parent").unwrap();

    let server = start_server_with_state(config, EngineStatus::default(), Vec::new(), Some(ui_dir));
    let port = server.port();

    let index = request(port, "GET", "/", None);
    assert_eq!(index.status, 200);
    assert_eq!(index.body, "<div id=\"root\"></div>");
    assert!(
        index
            .headers
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );

    let asset = request(port, "GET", "/assets/app-123.js", None);
    assert_eq!(asset.status, 200);
    assert_eq!(asset.body, "console.log('spa');");
    let asset_headers = asset.headers.to_ascii_lowercase();
    assert!(asset_headers.contains("content-type: text/javascript"));
    assert!(asset_headers.contains("cache-control: public, max-age=31536000, immutable"));

    assert_eq!(request(port, "GET", "/assets/missing.js", None).status, 404);
    assert_eq!(request(port, "GET", "/../secret.txt", None).status, 404);
    assert_eq!(request(port, "GET", "/..%2fsecret.txt", None).status, 404);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn api_config_write_round_trips_atomically() {
    let (dir, config) = temp_config(
        "write",
        "clip_dir=/tmp/old
mute=true
fit_mode=cover
",
    );
    let server = start_server(config.clone(), EngineStatus::default());
    let port = server.port();
    let token = server.token().to_string();

    let unauthorized = request(
        port,
        "POST",
        "/api/config",
        Some("{\"clip_dir\":\"/tmp/hacked\",\"mute\":false,\"fit_mode\":\"cover\"}"),
    );
    assert_eq!(unauthorized.status, 401);
    assert!(
        fs::read_to_string(&config).unwrap().contains("/tmp/old"),
        "unauthenticated write must not change the Engine Configuration"
    );

    let update = serde_json::json!({
        "clip_dir": "/tmp/new clips",
        "clip": "beach.mp4",
        "mute": false,
        "fit_mode": "cover",
        "change_frequency": 7200
    })
    .to_string();
    let response = request(
        port,
        "POST",
        &format!("/api/config?token={token}"),
        Some(&update),
    );
    assert_eq!(response.status, 200);

    let read = request(port, "GET", &format!("/api/config?token={token}"), None);
    assert_eq!(read.status, 200);
    let body: Value = serde_json::from_str(&read.body).unwrap();
    assert_eq!(body["clip_dir"], "/tmp/new clips");
    assert_eq!(body["clip"], "beach.mp4");
    assert_eq!(body["mute"], false);
    assert_eq!(body["fit_mode"], "cover");
    assert_eq!(body["change_frequency"], 7200);

    let saved = fs::read_to_string(&config).unwrap();
    assert!(saved.contains("clip_dir=/tmp/new clips\n"));
    assert!(saved.contains("clip=beach.mp4\n"));
    assert!(saved.contains("mute=false\n"));
    assert!(saved.contains("fit_mode=cover\n"));
    assert!(saved.contains("change_frequency=7200\n"));
    let leftovers: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name != "config")
        .collect();
    assert!(
        leftovers.is_empty(),
        "atomic write should leave no temporary files: {leftovers:?}"
    );

    let invalid = request(
        port,
        "POST",
        &format!("/api/config?token={token}"),
        Some(
            "{\"clip_dir\":\"/tmp/x\",\"mute\":true,\"fit_mode\":\"stretch\",\"change_frequency\":3600}",
        ),
    );
    assert_eq!(invalid.status, 400);
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("/tmp/new clips"),
        "an invalid update must leave the Engine Configuration unchanged"
    );

    let invalid_frequency = request(
        port,
        "POST",
        &format!("/api/config?token={token}"),
        Some(
            "{\"clip_dir\":\"/tmp/x\",\"mute\":true,\"fit_mode\":\"cover\",\"change_frequency\":0}",
        ),
    );
    assert_eq!(invalid_frequency.status, 400);
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("change_frequency=7200\n"),
        "a zero Change Frequency must leave the Engine Configuration unchanged"
    );

    let invalid_clip = request(
        port,
        "POST",
        &format!("/api/config?token={token}"),
        Some(
            "{\"clip_dir\":\"/tmp/x\",\"clip\":\"bad\\nclip.mp4\",\"mute\":true,\"fit_mode\":\"cover\",\"change_frequency\":3600}",
        ),
    );
    assert_eq!(invalid_clip.status, 400);
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("clip=beach.mp4\n"),
        "a multi-line Selected Clip must leave the Engine Configuration unchanged"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn api_clip_folder_lists_candidate_clips() {
    let (dir, config) = temp_config("clip-folder", "");
    let folder = dir.join("clips");
    fs::create_dir_all(folder.join("nested")).unwrap();
    fs::write(folder.join("b.mp4"), b"clip").unwrap();
    fs::write(folder.join("a.mkv"), b"clip").unwrap();
    fs::write(folder.join("notes.txt"), b"notes").unwrap();
    fs::write(folder.join(".hidden.mp4"), b"clip").unwrap();
    let body = format!("clip_dir={}\n", folder.display());
    fs::write(&config, &body).unwrap();
    let server = start_server(config, EngineStatus::default());
    let port = server.port();
    let token = server.token().to_string();

    assert_eq!(request(port, "GET", "/api/clip-folder", None).status, 401);
    let response = request(
        port,
        "GET",
        &format!("/api/clip-folder?token={token}"),
        None,
    );
    assert_eq!(response.status, 200);
    let body: Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["clips"], serde_json::json!(["a.mkv", "b.mp4"]));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn api_clips_lists_playable_clips_and_clip_stream_supports_ranges() {
    let (dir, config) = temp_config("media", "");
    let clip = dir.join("clip.mp4");
    fs::write(&clip, b"0123456789abcdef").unwrap();
    let clips = vec![ClipInfo {
        index: 0,
        name: "clip.mp4".to_string(),
        path: clip.to_string_lossy().into_owned(),
    }];
    let server = start_server_with_state(config, EngineStatus::default(), clips, None);
    let port = server.port();
    let token = server.token().to_string();

    assert_eq!(request(port, "GET", "/api/clips", None).status, 401);
    assert_eq!(request(port, "GET", "/api/clips/0/media", None).status, 401);

    let list = request(port, "GET", &format!("/api/clips?token={token}"), None);
    assert_eq!(list.status, 200);
    let body: Value = serde_json::from_str(&list.body).unwrap();
    assert_eq!(body["clips"][0]["name"], "clip.mp4");
    assert_eq!(body["clips"][0]["path"], clip.to_string_lossy().as_ref());

    let full = request(
        port,
        "GET",
        &format!("/api/clips/0/media?token={token}"),
        None,
    );
    assert_eq!(full.status, 200);
    assert_eq!(full.body, "0123456789abcdef");
    let full_headers = full.headers.to_ascii_lowercase();
    assert!(full_headers.contains("content-type: video/mp4"));
    assert!(full_headers.contains("accept-ranges: bytes"));

    // A ranged request needs a custom header, so send it over a raw connection.
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let raw_request = format!(
        "GET /api/clips/0/media?token={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nRange: bytes=2-5\r\n\r\n"
    );
    stream.write_all(raw_request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).into_owned();
    assert!(
        text.starts_with("HTTP/1.1 206"),
        "expected 206, got: {text}"
    );
    assert!(
        text.to_ascii_lowercase()
            .contains("content-range: bytes 2-5/16")
    );
    assert!(text.ends_with("2345"), "expected ranged bytes, got: {text}");

    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let raw_request = format!(
        "GET /api/clips/0/media?token={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nRange: bytes=99-\r\n\r\n"
    );
    stream.write_all(raw_request.as_bytes()).unwrap();
    let mut raw = Vec::new();
    let _ = stream.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).into_owned();
    assert!(
        text.starts_with("HTTP/1.1 416"),
        "expected 416, got: {text}"
    );
    let lower = text.to_ascii_lowercase();
    assert!(lower.contains("content-range: bytes */16"));
    assert!(lower.contains("content-type: video/mp4"));
    assert!(lower.contains("cache-control: no-store"));

    assert_eq!(
        request(
            port,
            "GET",
            &format!("/api/clips/9/media?token={token}"),
            None
        )
        .status,
        404
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn slow_clip_stream_does_not_block_api_status() {
    let (dir, config) = temp_config("concurrent-media", "");
    let clip = dir.join("large.mp4");
    fs::write(&clip, vec![0u8; 16 * 1024 * 1024]).unwrap();
    let clips = vec![ClipInfo {
        index: 0,
        name: "large.mp4".to_string(),
        path: clip.to_string_lossy().into_owned(),
    }];
    let server = start_server_with_state(
        config,
        EngineStatus {
            playable_clip_count: 1,
            skipped_files: Vec::new(),
            current_clip: Some(clip.to_string_lossy().into_owned()),
        },
        clips,
        None,
    );
    let port = server.port();
    let token = server.token().to_string();

    // Open a byte-range request and leave it unread so the response writer
    // stalls on the full socket buffer.
    let mut stalled = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let raw_request = format!(
        "GET /api/clips/0/media?token={token} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\nRange: bytes=0-\r\n\r\n"
    );
    stalled.write_all(raw_request.as_bytes()).unwrap();
    thread::sleep(Duration::from_millis(200));

    let status = request(port, "GET", &format!("/api/status?token={token}"), None);
    assert_eq!(status.status, 200);
    let body: Value = serde_json::from_str(&status.body).unwrap();
    assert_eq!(body["current_clip"], clip.to_string_lossy().as_ref());

    drop(stalled);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn api_system_returns_host_session_and_performance() {
    let (dir, config) = temp_config("system", "");
    let server = start_server(config, EngineStatus::default());
    let port = server.port();
    let token = server.token().to_string();

    assert_eq!(request(port, "GET", "/api/system", None).status, 401);

    let response = request(port, "GET", &format!("/api/system?token={token}"), None);
    assert_eq!(response.status, 200);
    let body: Value = serde_json::from_str(&response.body).unwrap();
    assert!(body["host"]["distro"].is_string());
    assert!(body["host"]["kernel"].is_string());
    assert!(body["host"]["arch"].is_string());
    assert!(body["session"]["desktop"].is_string());
    assert!(body["session"]["compositor"].is_string());
    assert!(body["session"]["surface_layer"].is_string());
    assert!(body["session"]["note"].is_string());
    assert!(body["session"]["has_drawback"].is_boolean());
    assert_eq!(body["performance"]["fps"], 60.0);
    assert!(body["performance"]["cpu_percent"].is_number());
    assert!(body["performance"]["rss_bytes"].as_u64().unwrap() > 0);
    assert!(body["performance"]["threads"].as_u64().unwrap() > 0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn api_config_defaults_missing_and_invalid_change_frequency_to_one_hour() {
    let (dir, config) = temp_config("frequency-default", "clip_dir=/tmp/clips\nmute=false\n");
    let server = start_server(config, EngineStatus::default());
    let port = server.port();
    let token = server.token().to_string();
    let response = request(port, "GET", &format!("/api/config?token={token}"), None);
    assert_eq!(response.status, 200);
    let body: Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["change_frequency"], 3600);

    let (invalid_dir, invalid_config) = temp_config(
        "frequency-invalid",
        "clip_dir=/tmp/clips\nchange_frequency=0\n",
    );
    let invalid_server = start_server(invalid_config, EngineStatus::default());
    let invalid_port = invalid_server.port();
    let invalid_token = invalid_server.token().to_string();
    let response = request(
        invalid_port,
        "GET",
        &format!("/api/config?token={invalid_token}"),
        None,
    );
    assert_eq!(response.status, 200);
    let body: Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["change_frequency"], 3600);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&invalid_dir);
}

#[test]
fn api_fs_lists_directories_only() {
    let (dir, config) = temp_config("fs", "");
    let root = dir.join("browser root");
    fs::create_dir_all(root.join("alpha")).unwrap();
    fs::create_dir_all(root.join("beta")).unwrap();
    fs::write(root.join("clip.mp4"), b"not really a clip").unwrap();
    fs::write(root.join("notes.txt"), b"notes").unwrap();

    let server = start_server(config, EngineStatus::default());
    let port = server.port();
    let token = server.token().to_string();
    let path = encode_query(root.to_str().unwrap());

    let unauthorized = request(port, "GET", &format!("/api/fs?path={path}"), None);
    assert_eq!(unauthorized.status, 401);

    let response = request(
        port,
        "GET",
        &format!("/api/fs?path={path}&token={token}"),
        None,
    );
    assert_eq!(response.status, 200);
    let body: Value = serde_json::from_str(&response.body).unwrap();
    let names: Vec<&str> = body["directories"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["alpha", "beta"]);
    assert_eq!(body["path"], root.to_string_lossy().as_ref());

    let missing = request(
        port,
        "GET",
        &format!(
            "/api/fs?path={}&token={token}",
            encode_query(dir.join("does-not-exist").to_str().unwrap())
        ),
        None,
    );
    assert_eq!(missing.status, 404);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn api_status_returns_engine_status_json() {
    let (dir, config) = temp_config("status", "");
    let server = start_server(
        config,
        EngineStatus {
            playable_clip_count: 2,
            skipped_files: vec!["corrupt.mp4".to_string(), "notes.txt".to_string()],
            current_clip: Some("/tmp/clips/a.mp4".to_string()),
        },
    );
    let port = server.port();
    let token = server.token().to_string();

    let unauthorized = request(port, "GET", "/api/status", None);
    assert_eq!(unauthorized.status, 401);

    let response = request(port, "GET", &format!("/api/status?token={token}"), None);
    assert_eq!(response.status, 200);
    assert!(
        response
            .headers
            .to_ascii_lowercase()
            .contains("cache-control: no-store")
    );
    let body: Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["playable_clip_count"], 2);
    assert_eq!(body["skipped_files"][0], "corrupt.mp4");
    assert_eq!(body["skipped_files"][1], "notes.txt");
    assert_eq!(body["current_clip"], "/tmp/clips/a.mp4");

    let _ = fs::remove_dir_all(&dir);
}
