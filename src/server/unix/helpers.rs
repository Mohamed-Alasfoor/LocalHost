#![cfg(unix)]

use crate::handlers::errors::error_page;
use crate::http::Response;
use memchr;
use std::fs;
use std::path::{Component, PathBuf};

pub(super) fn parse_content_length(head: &str) -> Option<usize> {
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("Content-Length") {
                return v.trim().parse::<usize>().ok();
            }
        }
    }
    None
}

pub(super) fn chunked_complete(body: &[u8]) -> bool {
    fn try_parse(mut input: &[u8]) -> Option<()> {
        loop {
            let nl = memchr::memchr(b'\n', input)?;
            let mut line = &input[..nl];
            if line.ends_with(b"\r") { line = &line[..line.len()-1]; }
            let size = usize::from_str_radix(std::str::from_utf8(line).ok()?.trim(), 16).ok()?;
            input = &input[nl+1..];
            if size == 0 {
                if input.starts_with(b"\r\n") || input.starts_with(b"\n") { return Some(()); }
                if let Some(end) = input.windows(4).position(|w| w == b"\r\n\r\n") { let _ = &input[..end+4]; return Some(()); }
                return None;
            }
            if input.len() < size + 2 { return None; }
            input = &input[size + 2..];
        }
    }
    try_parse(body).is_some()
}

pub(super) fn extract_sid(cookie: Option<&str>) -> Option<String> {
    let c = cookie?;
    for part in c.split(';') {
        let kv = part.trim();
        if let Some((k, v)) = kv.split_once('=') {
            if k == "SID" { return Some(v.to_string()); }
        }
    }
    None
}

pub(super) fn new_sid() -> String {
    use rand::{distributions::Alphanumeric, Rng};
    rand::thread_rng().sample_iter(&Alphanumeric).take(24).map(char::from).collect()
}

pub(super) fn split_first_segment(s: &str) -> (String, String) {
    let mut it = s.splitn(2, '/');
    let first = it.next().unwrap_or("").to_string();
    let rest = it.next().unwrap_or("").to_string();
    (first, rest)
}

pub(super) fn delete_under(base: &str, uri: &str) -> Response {
    let mut rel = uri.trim_start_matches('/');
    if rel.starts_with("upload") {
        rel = &rel["upload".len()..];
        rel = rel.trim_start_matches('/');
    }
    let mut p = PathBuf::from(base);
    for c in PathBuf::from(rel).components() {
        match c {
            Component::Normal(seg) => p.push(seg),
            Component::CurDir => {}
            _ => {
                let mut r = error_page(403);
                r.set_header("Content-Type", "text/plain; charset=utf-8");
                return r;
            }
        }
    }
    match fs::remove_file(&p) {
        Ok(_) => Response::new(200, "OK", "Deleted"),
        Err(_) => error_page(404),
    }
}
