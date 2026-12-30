use std::fs;
use std::path::PathBuf;

use serde::Serialize;
use tiny_http::Request;

use super::http::respond_json;
use crate::{expand_home, home_dir};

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

pub(super) fn respond_fs(request: Request, params: &[(String, String)]) {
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
    match requested {
        Some("") | None | Some("~") => home_dir().unwrap_or_else(|| PathBuf::from("/")),
        Some(value) => expand_home(value),
    }
}
