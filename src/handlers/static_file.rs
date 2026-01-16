use crate::http::Response;
use crate::handlers::errors::error_page;
use mime_guess::from_path;
use std::fs;
use std::path::{Component, PathBuf};

pub fn serve_file(base_path: &str, uri_path: &str) -> Response {
    serve_file_with_opts(base_path, uri_path, /*autoindex=*/false, /*default_file=*/None)
}

pub fn serve_file_with_autoindex(base_path: &str, uri_path: &str, autoindex: bool) -> Response {
    serve_file_with_opts(base_path, uri_path, autoindex, /*default_file=*/None)
}

pub fn serve_file_with_opts(
    base_path: &str,
    uri_path: &str,
    autoindex: bool,
    default_file: Option<&str>,
) -> Response {
    // Map "/" to default file (or "index.html")
    let mut relative = uri_path.trim_start_matches('/');
    if relative.is_empty() {
        relative = default_file.unwrap_or("index.html");
    }

    // Safe join: block ParentDir / Prefix / RootDir
    let mut path = PathBuf::from(base_path);
    for comp in PathBuf::from(relative).components() {
        match comp {
            Component::Normal(seg) => path.push(seg),
            Component::CurDir => {}
            _ => return forbidden(),
        }
    }

    if path.is_dir() {
        // 1) Normalize directory URLs to have a trailing slash
        if !uri_path.ends_with('/') {
            let mut r = Response::new(301, "Moved Permanently", "");
            let mut loc = uri_path.to_string();
            loc.push('/');
            r.set_header("Location", &loc);
            return r;
        }

        // 2) Try default file in this directory
        let df = default_file.unwrap_or("index.html");
        let here = path.join(df);
        if here.exists() {
            return serve_bytes(&here);
        }

        // 3) Parent fallback: if a per-route default_file is set, walk up to base
        if default_file.is_some() {
            let base = PathBuf::from(base_path);
            let mut probe = path.clone();
            loop {
                let cand = probe.join(df);
                if cand.exists() {
                    return serve_bytes(&cand);
                }
                if !probe.pop() { break; }             // reached FS root
                if !probe.starts_with(&base) { break; } // don't escape route root
            }
        }

        // 4) Otherwise, autoindex or 403
        return if autoindex { list_dir(&path) } else { forbidden() };
    }

    if path.exists() {
        serve_bytes(&path)
    } else {
        not_found()
    }
}


fn serve_bytes(p: &PathBuf) -> Response {
    match fs::read(p) {
        Ok(bytes) => {
            let mime = from_path(p).first_raw().unwrap_or("application/octet-stream");
            let mut r = Response::new(200, "OK", "");
            r.set_header("Content-Type", mime);
            r.set_body_bytes(bytes); // binary-safe
            r
        }
        Err(_) => not_found(),
    }
}

fn list_dir(p: &PathBuf) -> Response {
    match fs::read_dir(p) {
        Ok(rd) => {
            let mut body = String::from("<!doctype html><h1>Index of directory</h1><ul>");
            for entry in rd.flatten() {
                if let Ok(name) = entry.file_name().into_string() {
                    // explicit relative link so it works even if something strips the slash
                    body.push_str(&format!("<li><a href=\"./{name}\">{name}</a></li>"));
                }
            }
            body.push_str("</ul>");
            let mut r = Response::new(200, "OK", &body);
            r.set_header("Content-Type", "text/html; charset=utf-8");
            r
        }
        Err(_) => forbidden(),
    }
}

fn not_found() -> Response { error_page(404) }
fn forbidden() -> Response { error_page(403) }
