use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use tiny_http::{Request, Response, StatusCode};

use super::http_support::{content_type, header, respond_plain};

enum RangeOutcome {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

/// Streams one playable **Wallpaper Clip** file, honoring a single HTTP byte
/// range so the browser's `<video>` element can buffer and seek.
pub(super) fn respond_clip_stream(request: Request, path: &str) {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(err) => {
            respond_plain(request, 404, format!("cannot open Wallpaper Clip: {err}"));
            return;
        }
    };
    let length = match file.metadata() {
        Ok(metadata) => metadata.len(),
        Err(err) => {
            respond_plain(request, 500, format!("cannot read Wallpaper Clip: {err}"));
            return;
        }
    };
    let range_header = request
        .headers()
        .iter()
        .find(|header| header.field.equiv("Range"))
        .map(|header| header.value.as_str().to_string());
    let outcome = range_header
        .as_deref()
        .map(|header| parse_range(header, length))
        .unwrap_or(RangeOutcome::Full);
    let (status, start, end) = match outcome {
        RangeOutcome::Full => {
            if length == 0 {
                (200, 0, 0)
            } else {
                (200, 0, length - 1)
            }
        }
        RangeOutcome::Partial(start, end) => (206, start, end),
        RangeOutcome::Unsatisfiable => {
            let response = Response::from_data(Vec::new())
                .with_status_code(416)
                .with_header(header("Content-Type", content_type(path)))
                .with_header(header("Cache-Control", "no-store"))
                .with_header(header("Accept-Ranges", "bytes"))
                .with_header(header("Content-Range", &format!("bytes */{length}")));
            let _ = request.respond(response);
            return;
        }
    };
    if start > 0 && file.seek(SeekFrom::Start(start)).is_err() {
        respond_plain(request, 500, "cannot seek Wallpaper Clip".to_string());
        return;
    }
    let count = if end >= start { end - start + 1 } else { 0 };
    let mut headers = vec![
        header("Content-Type", content_type(path)),
        header("Accept-Ranges", "bytes"),
        header("Cache-Control", "no-store"),
    ];
    if status == 206 {
        headers.push(header(
            "Content-Range",
            &format!("bytes {start}-{end}/{length}"),
        ));
    }
    let response = Response::new(
        StatusCode(status),
        headers,
        file.take(count),
        Some(count as usize),
        None,
    );
    let _ = request.respond(response);
}

fn parse_range(header: &str, length: u64) -> RangeOutcome {
    let Some(spec) = header.strip_prefix("bytes=") else {
        return RangeOutcome::Full;
    };
    if spec.contains(',') {
        return RangeOutcome::Full;
    }
    let Some((start_spec, end_spec)) = spec.split_once('-') else {
        return RangeOutcome::Full;
    };
    if length == 0 {
        return RangeOutcome::Unsatisfiable;
    }
    let (start, end) = if start_spec.is_empty() {
        let Ok(suffix) = end_spec.parse::<u64>() else {
            return RangeOutcome::Full;
        };
        if suffix == 0 {
            return RangeOutcome::Unsatisfiable;
        }
        (length.saturating_sub(suffix), length - 1)
    } else {
        let Ok(start) = start_spec.parse::<u64>() else {
            return RangeOutcome::Full;
        };
        if start >= length {
            return RangeOutcome::Unsatisfiable;
        }
        let end = if end_spec.is_empty() {
            length - 1
        } else {
            let Ok(end) = end_spec.parse::<u64>() else {
                return RangeOutcome::Full;
            };
            end.min(length - 1)
        };
        if end < start {
            return RangeOutcome::Unsatisfiable;
        }
        (start, end)
    };
    RangeOutcome::Partial(start, end)
}
