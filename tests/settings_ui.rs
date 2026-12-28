use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;
use wallpaper_engine_ai::ui::{EngineStatus, SettingsServer};

struct HttpResponse {
    status: u16,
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
    let server = SettingsServer::bind(config, Arc::new(Mutex::new(status)), 0)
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
fn root_serves_the_embedded_engine_settings_ui() {
    let (dir, config) = temp_config("root", "");
    let server = start_server(config, EngineStatus::default());
    let port = server.port();

    let response = request(port, "GET", "/", None);
    assert_eq!(response.status, 200);
    for marker in [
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
            "embedded UI should mention {marker:?}"
        );
    }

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
        "mute": false,
        "fit_mode": "cover"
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
    assert_eq!(body["mute"], false);
    assert_eq!(body["fit_mode"], "cover");

    let saved = fs::read_to_string(&config).unwrap();
    assert!(saved.contains("clip_dir=/tmp/new clips\n"));
    assert!(saved.contains("mute=false\n"));
    assert!(saved.contains("fit_mode=cover\n"));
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
        Some("{\"clip_dir\":\"/tmp/x\",\"mute\":true,\"fit_mode\":\"stretch\"}"),
    );
    assert_eq!(invalid.status, 400);
    assert!(
        fs::read_to_string(&config)
            .unwrap()
            .contains("/tmp/new clips"),
        "an invalid update must leave the Engine Configuration unchanged"
    );

    let _ = fs::remove_dir_all(&dir);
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
    let body: Value = serde_json::from_str(&response.body).unwrap();
    assert_eq!(body["playable_clip_count"], 2);
    assert_eq!(body["skipped_files"][0], "corrupt.mp4");
    assert_eq!(body["skipped_files"][1], "notes.txt");
    assert_eq!(body["current_clip"], "/tmp/clips/a.mp4");

    let _ = fs::remove_dir_all(&dir);
}
