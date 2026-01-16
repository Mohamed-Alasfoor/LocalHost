#![cfg(unix)]
use crate::http::{Request, Response};
use crate::server::epoll::Epoll;

use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use memchr;

/// Execute a CGI script non-blockingly, integrated with epoll.
/// Sets key CGI env: REQUEST_METHOD, QUERY_STRING, CONTENT_TYPE, CONTENT_LENGTH,
/// SERVER_PROTOCOL, HTTP_HOST, HTTP_USER_AGENT, HTTP_COOKIE, SCRIPT_NAME,
/// SCRIPT_FILENAME, PATH_INFO, REQUEST_URI, GATEWAY_INTERFACE.
pub fn execute_cgi_epoll(
    script_fs_path: &str,
    req: &Request,
    script_url_mount: &str,
    script_url_path: &str,
    timeout: Duration,
) -> Response {
    let script_rel = Path::new(script_fs_path);
    if !script_rel.exists() {
        return Response::new(404, "Not Found", "CGI script not found");
    }
    let script_abs: PathBuf = match fs::canonicalize(script_rel) {
        Ok(p) => p,
        Err(_) => script_rel.to_path_buf(),
    };

    // Derive SCRIPT_NAME, PATH_INFO from URL
    let (script_name, path_info) = split_script_and_pathinfo(script_url_mount, script_url_path);

    // Build command + args
    let mut cmd = match build_command(&script_abs) {
        Some(c) => c,
        None => return Response::new(500, "Internal Server Error", "Failed to execute CGI"),
    };

    // CGI env (minimal but solid)
    cmd.env("REQUEST_METHOD", &req.method);
    cmd.env("QUERY_STRING", &req.query);
    if let Some(ct) = req.header("Content-Type") {
        cmd.env("CONTENT_TYPE", ct);
    }
    cmd.env("CONTENT_LENGTH", req.body.len().to_string());
    cmd.env("SERVER_PROTOCOL", &req.version);
    if let Some(host) = req.header("Host") { cmd.env("HTTP_HOST", host); }
    if let Some(ua) = req.header("User-Agent") { cmd.env("HTTP_USER_AGENT", ua); }
    if let Some(c) = req.header("Cookie") { cmd.env("HTTP_COOKIE", c); }
    cmd.env("SCRIPT_NAME", &script_name);
    cmd.env("SCRIPT_FILENAME", script_abs.to_string_lossy().as_ref());
    cmd.env("PATH_INFO", &path_info);
    cmd.env("REQUEST_URI", &req.path_with_query());
    cmd.env("GATEWAY_INTERFACE", "CGI/1.1");

    // SERVER_NAME / SERVER_PORT (best-effort from Host:)
    if let Some(host) = req.header("Host") {
        let (name, port) = if let Some((h, p)) = host.split_once(':') { (h, p) } else { (host, "80") };
        cmd.env("SERVER_NAME", name);
        cmd.env("SERVER_PORT", port);
    }

    // Ensure cwd is script directory (common expectation)
    if let Some(dir) = script_abs.parent() { cmd.current_dir(dir); }

    // Non-blocking pipes
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return Response::new(500, "Internal Server Error", "Failed to spawn CGI"),
    };

    let mut stdin_opt = child.stdin.take();   // Option<ChildStdin>
    // If there is no request body, close child's stdin immediately so Python doesn't block on read()
      if req.body.is_empty() {
      stdin_opt = None;
    }
    let mut stdout = child.stdout.take().unwrap();
    let mut stderr = child.stderr.take().unwrap();

    // Set non-blocking
    set_nonblocking(stdout.as_raw_fd(), true);
    set_nonblocking(stderr.as_raw_fd(), true);
    if let Some(ref s) = stdin_opt { set_nonblocking(s.as_raw_fd(), true); }

    let ep = Epoll::new().expect("epoll");
    let out_fd = stdout.as_raw_fd();
    let err_fd = stderr.as_raw_fd();

    ep.add(out_fd, false).ok();
    ep.add(err_fd, false).ok();

    let start = Instant::now();
    let mut body_written = 0usize;
    let mut out_buf: Vec<u8> = Vec::with_capacity(8192);
    let mut err_buf: Vec<u8> = Vec::new();
    let mut out_eof = false;
    let mut err_eof = false;

    loop {
        if start.elapsed() > timeout {
            let _ = child.kill();
            return Response::new(504, "Gateway Timeout", "CGI timed out");
        }

        // Try to advance stdin write (if still open)
        if let Some(ref mut s) = stdin_opt {
            if body_written < req.body.len() {
                match s.write(&req.body[body_written..]) {
                    Ok(0) => { /* pipe full; wait */ }
                    Ok(n) => body_written += n,
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => { /* wait */ }
                    Err(_) => { stdin_opt = None; }
                }
            } else {
                // finished writing input; close child's stdin to signal EOF
                stdin_opt = None;
            }
        }

        // Read events
        let events = match ep.wait(50) {
            Ok(ev) => ev,
            Err(_) => vec![],
        };

        for ev in events {
            if ev.fd == out_fd && ev.readable && !out_eof {
                let mut tmp = [0u8; 8192];
                match stdout.read(&mut tmp) {
                    Ok(0) => out_eof = true,
                    Ok(n) => out_buf.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => out_eof = true,
                }
            }
            if ev.fd == err_fd && ev.readable && !err_eof {
                let mut tmp = [0u8; 4096];
                match stderr.read(&mut tmp) {
                    Ok(0) => err_eof = true,
                    Ok(n) => err_buf.extend_from_slice(&tmp[..n]),
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => err_eof = true,
                }
            }
        }

        if out_eof && err_eof && stdin_opt.is_none() {
            break;
        }
    }

    // Ensure child reaped
    let _ = child.wait();

    if out_buf.is_empty() {
        let err_txt = String::from_utf8_lossy(&err_buf).to_string();
        let msg = if err_txt.trim().is_empty() { "Empty CGI output".to_string() } else { format!("CGI error:\n{}", err_txt) };
        return Response::new(500, "Internal Server Error", &msg);
    }

    // Parse CGI headers if present
    let (headers_part, body_part) = split_headers(&out_buf);

    if headers_part.is_empty() {
        let mut r = Response::new(200, "OK", "");
        r.set_header("Content-Type", "text/plain; charset=utf-8");
        r.set_body_bytes(body_part.to_vec());
        return r;
    }

    // With headers
    let mut status_code: u16 = 200;
    let mut status_text: String = "OK".into();
    let mut resp = Response::new(200, "OK", "");

    for line in headers_part.lines() {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.is_empty() { continue; }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("Status") {
                if let Some((code_s, text)) = val.split_once(' ') {
                    if let Ok(code) = code_s.parse::<u16>() {
                        status_code = code;
                        status_text = text.trim().to_string();
                    }
                } else if let Ok(code) = val.parse::<u16>() {
                    status_code = code;
                    status_text.clear();
                }
            } else {
                resp.set_header(key, val);
            }
        }
    }

    resp.status_code = status_code;
    if !status_text.is_empty() {
        resp.status_text = status_text;
    }
    if !resp.headers.contains_key("Content-Type") {
        resp.set_header("Content-Type", "text/plain; charset=utf-8");
    }
    resp.set_body_bytes(body_part.to_vec());
    resp
}

/* ==== helpers ==== */

fn split_script_and_pathinfo(mount: &str, url_path: &str) -> (String, String) {
    // e.g. mount=/py, url=/py/echo.py/a/b -> ("/py/echo.py", "/a/b")
    let tail = url_path.trim_start_matches(mount).trim_start_matches('/');
    if tail.is_empty() {
        return (mount.to_string(), "".to_string());
    }
    let mut iter = tail.splitn(2, '/');
    let script_seg = iter.next().unwrap();
    let rest = iter.next().unwrap_or("");
    let script_name = if mount.ends_with('/') {
        format!("{}{}", mount, script_seg)
    } else {
        format!("{}/{}", mount, script_seg)
    };
    let path_info = if rest.is_empty() { "".to_string() } else { format!("/{}", rest) };
    (script_name, path_info)
}

fn build_command(script_abs: &Path) -> Option<Command> {
    // Prefer interpreter for .py scripts so it works on /mnt/c even if not executable.
    let ext = script_abs
        .extension()
        .and_then(OsStr::to_str)
        .unwrap_or("")
        .to_ascii_lowercase();

    if ext.as_str() == "py" {
        return build_python_command(script_abs);
    }

    // Fallbacks: if it has a shebang and is executable, run directly; else run as a program.
    #[cfg(unix)]
    {
        if has_shebang(script_abs) {
            return Some(Command::new(script_abs));
        }
    }
    Some(Command::new(script_abs))
}

#[cfg(unix)]
fn has_shebang(path: &Path) -> bool {
    use std::io::Read;
    if let Ok(mut f) = fs::File::open(path) {
        let mut first2 = [0u8; 2];
        if f.read_exact(&mut first2).is_ok() {
            return &first2 == b"#!";
        }
    }
    false
}

fn build_python_command(script_abs: &Path) -> Option<Command> {
    #[cfg(unix)]
    {
        let try_prog = |prog: &str| -> Option<Command> {
            if std::process::Command::new(prog)
                .arg("--version")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok()
            {
                let mut c = Command::new(prog);
                c.arg(script_abs);
                return Some(c);
            }
            None
        };
        if let Some(c) = try_prog("python3") { return Some(c); }
        if let Some(c) = try_prog("python") { return Some(c); }
        None
    }
    #[cfg(not(unix))]
    { None }
}

/// Split raw CGI stdout into (headers_utf8, body_bytes), using CRLFCRLF or LFLF.
fn split_headers(raw: &[u8]) -> (String, &[u8]) {
    if let Some(pos) = find_seq(raw, b"\r\n\r\n") {
        let head = String::from_utf8_lossy(&raw[..pos]).to_string();
        let body = &raw[pos + 4..];
        return (head, body);
    }
    if let Some(pos) = find_seq(raw, b"\n\n") {
        let head = String::from_utf8_lossy(&raw[..pos]).to_string();
        let body = &raw[pos + 2..];
        return (head, body);
    }
    (String::new(), raw)
}

fn find_seq(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() { return Some(0); }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn set_nonblocking(fd: RawFd, non: bool) {
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        if flags >= 0 {
            let new_flags = if non { flags | libc::O_NONBLOCK } else { flags & !libc::O_NONBLOCK };
            let _ = libc::fcntl(fd, libc::F_SETFL, new_flags);
        }
    }
}
