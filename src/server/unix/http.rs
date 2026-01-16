#![cfg(unix)]

use super::helpers::{chunked_complete, extract_sid, new_sid, parse_content_length, split_first_segment};
use super::types::Server;
use crate::config::routes::{RouteAction, RouteConfig};
use crate::handlers::cgi::execute_cgi_epoll;
use crate::handlers::errors::error_page;
use crate::handlers::static_file::{serve_file, serve_file_with_autoindex};
use crate::handlers::uploads::handle_upload_request;
use crate::http::{Request, Response};
use std::time::Duration;

pub(super) trait ServerHttpExt {
    fn try_process(&mut self, buf: &[u8]) -> Option<Response>;
    fn dispatch(&self, req: &Request) -> Response;
    fn routes_for_host(&self, host_hdr: Option<&str>) -> &RouteConfig;
}

impl ServerHttpExt for Server {
    /// Returns Some(Response) only when a full request is present in `buf`
    fn try_process(&mut self, buf: &[u8]) -> Option<Response> {
    // Find header terminator in BYTES first
    let sep_crlf = b"\r\n\r\n";
    let sep_lf = b"\n\n";
    let (head_end, sep_len) = if let Some(p) = buf.windows(sep_crlf.len()).position(|w| w == sep_crlf) {
        (p, 4)
    } else if let Some(p) = buf.windows(sep_lf.len()).position(|w| w == sep_lf) {
        (p, 2)
    } else {
        return None; // need more data
    };

    let head_bytes = &buf[..head_end];
    let body_bytes = &buf[head_end + sep_len..];

    // Headers are ASCII/UTF-8; parse them as &str
    let head = match std::str::from_utf8(head_bytes) {
        Ok(s) => s,
        Err(_) => return Some(crate::handlers::errors::error_page(400)),
    };

    // Request line
    let mut lines = head
        .split(|c| c == '\n' || c == '\r')
        .filter(|l| !l.is_empty());

    let request_line = match lines.next() {
        Some(l) => l,
        None => return Some(crate::handlers::errors::error_page(400)),
    };
    let mut rl = request_line.split_whitespace();
    let method = rl.next()?.to_string();
    let target = rl.next()?.to_string();
    let version = rl.next()?.to_string();

    // Minimal HTTP/1.1 check
    if version != "HTTP/1.1" {
        return Some(crate::handlers::errors::error_page(400));
    }

    // Headers map (case-insensitive lookup done later)
    let mut headers = std::collections::HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_string(), v.trim().to_string());
        }
    }

    // Split path+query (do NOT percent-decode)
    let (path, query) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q.to_string()),
        None => (target, String::new()),
    };

    // Check completeness: chunked or content-length
    let is_chunked = headers
        .iter()
        .any(|(k, v)| k.eq_ignore_ascii_case("Transfer-Encoding") && v.to_ascii_lowercase().contains("chunked"));

    if is_chunked {
        // We only need to know if it's complete (helpers already have a byte-wise checker)
        if !super::helpers::chunked_complete(body_bytes) {
            return None; // need more data
        }
        // NOTE: if you want to support decoded chunked bodies for uploads,
        // we can add that next; for your audit flows curl sends Content-Length.
    } else if let Some(cl) = super::helpers::parse_content_length(head) {
        if body_bytes.len() < cl {
            return None; // need more data
        }
    }

    // Build Request with RAW body bytes (binary-safe)
    let body_vec = if is_chunked {
        // Pass through as-is for now (see note above)
        body_bytes.to_vec()
    } else {
        let cl = super::helpers::parse_content_length(head).unwrap_or(body_bytes.len());
        body_bytes[..cl].to_vec()
    };

    let req = crate::http::Request {
        method,
        path,
        query,
        version,
        headers,
        body: body_vec,
    };

    // manage keep-alive
    let mut keep_alive = true;
    if let Some(conn) = req.header("Connection") {
        if conn.eq_ignore_ascii_case("close") { keep_alive = false; }
    }

    // sessions + dispatch
    let sid = super::helpers::extract_sid(req.header("Cookie"));
    let mut resp = self.dispatch(&req);
    if sid.is_none() {
        let new_sid = super::helpers::new_sid();
        self.sessions.insert(new_sid.clone(), std::time::Instant::now());
        resp.set_header("Set-Cookie", &format!("SID={}; Path=/; HttpOnly", new_sid));
    }
    if !keep_alive { resp.set_header("Connection", "close"); }
    Some(resp)
}


    fn dispatch(&self, req: &Request) -> Response {
    // ext-based CGI: /something/foo.py[...]
    if let Some((_, ext)) = req.path.rsplit_once('.') {
        let dotext = format!(".{}", ext);
        if let Some(dir) = self.cgi_ext.get(&dotext) {
            // Find script file name (last segment with extension)
            let file = req
                .path
                .trim_start_matches('/')
                .rsplit_once('/')
                .map(|(_, f)| f)
                .unwrap_or_else(|| req.path.trim_start_matches('/'));
            let script_path = format!("{}/{}", dir, file);

            // mount guess (URL up to script file)
            let mount = req.path.trim_end_matches('/').to_string();
            let mount = match mount.rsplit_once('/') {
                Some((prefix, last)) => format!("{}/{}", prefix, last),
                None => format!("/{}", file),
            };

            return execute_cgi_epoll(
                &script_path,
                req,
                &mount,
                &req.path,
                Duration::from_secs(5),
            );
        }
    }

    // pick routes by Host header
    let routes = self.routes_for_host(req.header("Host"));

    if let Some(rt) = routes.find(&req.path) {
        if !rt.methods.iter().any(|m| m.eq_ignore_ascii_case(&req.method)) {
            let mut r = error_page(405);
            r.set_header("Allow", &rt.methods.join(", "));
            return r;
        }
        match &rt.action {
            RouteAction::Redirect(loc) => {
                let mut r = Response::new(302, "Found", "");
                r.set_header("Location", loc);
                return r;
            }
            RouteAction::ServeDirectory(base) => {
                if req.path.starts_with("/upload") {
                    if req.method.eq_ignore_ascii_case("POST") {
                        return handle_upload_request(
                            &req.method,
                            &req.path_with_query(),
                            &req.headers,
                            &req.body,
                            self.max_upload,
                        );
                    } else if req.method.eq_ignore_ascii_case("DELETE") {
                        return super::helpers::delete_under(base, &req.path);
                    }
                }
                // Honor per-route default_file
                return crate::handlers::static_file::serve_file_with_opts(
                    base,
                    &req.path,
                    rt.autoindex,
                    rt.default_file.as_deref(),
                );
            }
            RouteAction::Cgi(dir) => {
                // /py/echo.py/rest -> script=echo.py; PATH_INFO=/rest
                let tail = req.path.trim_start_matches('/').split_once('/').map(|(_, t)| t).unwrap_or("");
                let (script_name, _path_info) = split_first_segment(tail);
                let script_fs = format!("{}/{}", dir, script_name);

                // mount URL = "<route mount>/<script>"
                let script_mount = if rt.path.ends_with('/') {
                    format!("{}{}", rt.path, script_name)
                } else {
                    format!("{}/{}", rt.path, script_name)
                };

                return execute_cgi_epoll(
                    &script_fs,
                    req,
                    &script_mount,
                    &req.path,
                    Duration::from_secs(5),
                );
            }
        }
    }

    // Fallback to default site, no autoindex, default "index.html"
    crate::handlers::static_file::serve_file_with_opts("www", &req.path, false, None)
}


    fn routes_for_host(&self, host_hdr: Option<&str>) -> &RouteConfig {
        if let Some(h) = host_hdr {
            let host = h.split(':').next().unwrap_or("").to_ascii_lowercase();
            if let Some(rc) = self.vhosts.get(&host) {
                return rc;
            }
        }
        &self.routes
    }
}
