use crate::http::Response;
use memchr::memmem;


pub fn handle_upload_request(
    method: &str,
    url_path_with_query: &str,
    headers: &std::collections::HashMap<String, String>,
    body: &[u8],
    max_size: usize,
) -> Response {
    if !method.eq_ignore_ascii_case("POST") {
        return Response::new(405, "Method Not Allowed", "Use POST to upload");
    }
    if body.len() > max_size {
        return Response::new(413, "Payload Too Large", "Uploaded file exceeds size limit");
    }

    let ct = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("Content-Type"))
        .map(|(_, v)| v.as_str())
        .unwrap_or("");

    // multipart/form-data (browser forms)
    if ct.to_ascii_lowercase().starts_with("multipart/form-data") {
        return save_from_multipart(ct, url_path_with_query, body, max_size);
    }

    // RAW bytes upload; get filename from header or ?filename=, else fallback
    let filename = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("X-Filename"))
        .map(|(_, v)| v.as_str().to_string())
        .or_else(|| parse_query_filename(url_path_with_query))
        .unwrap_or_else(|| format!("upload-{}.bin", epoch_ms()));

    let dir = target_dir_from_url(url_path_with_query);
    save_bytes(&dir, &filename, body)
}

/* =================== helpers =================== */

/// Decide which subdirectory under `uploads/` to write to based on URL:
/// - /upload                    -> uploads/
/// - /upload/files              -> uploads/files/
/// - /upload/files/images      -> uploads/files/images/
fn target_dir_from_url(url_path_with_query: &str) -> String {
    let path = url_path_with_query.split('?').next().unwrap_or("");
    // strip leading '/', strip the 'upload' mount, then any extra '/'
    let mut rest = path.trim_start_matches('/');
    if rest.starts_with("upload") {
        rest = &rest["upload".len()..];
    }
    rest = rest.trim_start_matches('/');

    // sanitize each segment to prevent traversal or weird chars
    let subpath = rest
        .split('/')
        .filter(|seg| !seg.is_empty())
        .map(|seg| sanitize(seg))
        .collect::<Vec<_>>()
        .join("/");

    if subpath.is_empty() {
        "uploads".to_string()
    } else {
        format!("uploads/{}", subpath)
    }
}

/// Save bytes to `<dir>/<sanitized filename>` (creates dirs if needed).
fn save_bytes(dir: &str, filename: &str, body: &[u8]) -> Response {
    use std::fs::{self, File};
    use std::io::Write;

    if let Err(_) = fs::create_dir_all(dir) {
        return Response::new(500, "Internal Server Error", "Failed to create upload directory");
    }

    let safe_name = sanitize(filename);
    let path = format!("{}/{}", dir, safe_name);
    match File::create(&path) {
        Ok(mut file) => {
            if let Err(_) = file.write_all(body) {
                return Response::new(500, "Internal Server Error", "Failed to save file");
            }
        }
        Err(_) => return Response::new(500, "Internal Server Error", "Failed to create file"),
    }

    Response::new(200, "OK", &format!("File '{}' uploaded successfully", safe_name))
}

/// Binary-safe, minimal multipart parser (first file part wins).
fn save_from_multipart(ct: &str, url_path_with_query: &str, body: &[u8], max_size: usize) -> Response {
    // Extract boundary
    let boundary = match ct.split(';').find_map(|p| {
        let p = p.trim();
        if p.to_ascii_lowercase().starts_with("boundary=") {
            Some(p.trim_start_matches("boundary=").trim_matches('"').to_string())
        } else {
            None
        }
    }) {
        Some(b) => b,
        None => return Response::new(400, "Bad Request", "multipart boundary missing"),
    };

    let dash = b"--";
    let crlf = b"\r\n";
    let delim = [dash, boundary.as_bytes()].concat();           // --BOUNDARY
    let end_delim = [dash, boundary.as_bytes(), dash].concat(); // --BOUNDARY--

    // Expect a delimiter line
    let mut pos = match memmem::find(body, &delim) {
        Some(i) => i,
        None => return Response::new(400, "Bad Request", "invalid multipart framing"),
    };

    // Move to after first line end
    let mut cursor = match find_line_end(body, pos + delim.len()) {
        Some(eol) => eol,
        None => return Response::new(400, "Bad Request", "invalid multipart framing"),
    };

    while cursor < body.len() {
        // End delimiter?
        if memmem::find(&body[cursor..], &end_delim).map(|i| i == 0).unwrap_or(false) {
            // reached end: `--BOUNDARY--`
            break;
        }

        // Normal delimiter should be at start of a part:
        if memmem::find(&body[cursor..], &delim).map(|i| i == 0).unwrap_or(false) {
            // Skip the line with delimiter
            cursor = match find_line_end(body, cursor + delim.len()) {
                Some(eol) => eol,
                None => break,
            };
        }

        // Parse headers until blank line
        let (mut hdr_start, mut scan) = (cursor, cursor);
        let mut filename: Option<String> = None;
        loop {
            // blank line = end of headers
            if starts_with_at(body, scan, crlf) && starts_with_at(body, scan + 2, crlf) {
                scan += 4; // skip \r\n\r\n
                break;
            }
            if starts_with_at(body, scan, crlf) {
                // header line is [hdr_start..scan)
                if let Some(line) = std::str::from_utf8(&body[hdr_start..scan]).ok() {
                    if let Some((k, _v)) = line.split_once(':') {
                        if k.trim().eq_ignore_ascii_case("Content-Disposition") {
                            // e.g., form-data; name="file"; filename="a.png"
                            if let Some((_, params)) = line.split_once(':') {
                                for p in params.split(';') {
                                    let p = p.trim();
                                    if let Some(val) = p.strip_prefix("filename=") {
                                        filename = Some(val.trim_matches('"').to_string());
                                    }
                                }
                            }
                        }
                    }
                }
                // advance to next header
                scan += 2; // skip CRLF
                hdr_start = scan;
                cursor = scan;
                continue;
            }
            // find next CRLF
            match memmem::find(&body[scan..], crlf) {
                Some(off) => scan += off,
                None => return Response::new(400, "Bad Request", "malformed headers"),
            }
        }
        // `scan` now at start of body chunk for this part
        let data_start = scan;

        // Find next delimiter (either --BOUNDARY or --BOUNDARY--)
        let next_delim = memmem::find(&body[data_start..], &delim)
            .or_else(|| memmem::find(&body[data_start..], &end_delim));
        let data_end = match next_delim {
            Some(off) => data_start + off - 2, // trim trailing \r\n before the delimiter
            None => body.len(),
        };

        if let Some(name) = filename {
            let file_bytes = if data_end >= data_start && data_end <= body.len() {
                &body[data_start..data_end]
            } else {
                return Response::new(400, "Bad Request", "malformed part body");
            };

            if file_bytes.len() > max_size {
                return Response::new(413, "Payload Too Large", "Uploaded file exceeds size limit");
            }

            let dir = target_dir_from_url(url_path_with_query);
            return save_bytes(&dir, &name, file_bytes);
        }

        // Move cursor to after the delimiter line we found
        cursor = match next_delim {
            Some(off) => {
                let abs = data_start + off;
                match find_line_end(body, abs + delim.len()) {
                    Some(eol) => eol,
                    None => body.len(),
                }
            }
            None => body.len(),
        };
    }

    Response::new(400, "Bad Request", "no file part found")
}

fn starts_with_at(h: &[u8], idx: usize, needle: &[u8]) -> bool {
    h.len() >= idx + needle.len() && &h[idx..idx + needle.len()] == needle
}

fn find_line_end(h: &[u8], start: usize) -> Option<usize> {
    let crlf = b"\r\n";
    memmem::find(&h[start..], crlf).map(|off| start + off + crlf.len())
}

fn sanitize(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect()
}

fn parse_query_filename(path: &str) -> Option<String> {
    let (_p, q) = path.split_once('?')?;
    for kv in q.split('&') {
        if let Some((k, v)) = kv.split_once('=') {
            if k == "filename" { return Some(url_decode(v)); }
        }
    }
    None
}

fn url_decode(s: &str) -> String {
    let mut out = String::new();
    let mut i = 0;
    let b = s.as_bytes();
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                if let Ok(val) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(val as char); i += 3; continue; }
                out.push('%'); i += 1;
            }
            b'+' => { out.push(' '); i += 1; }
            c => { out.push(c as char); i += 1; }
        }
    }
    out
}

fn epoch_ms() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}
