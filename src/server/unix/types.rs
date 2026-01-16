#![cfg(unix)]

use crate::config::routes::RouteConfig;
use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::os::unix::io::RawFd;
use std::time::{Duration, Instant};

/// Per-connection state
pub(super) struct Conn {
    pub(super) stream: TcpStream,
    pub(super) read_buf: Vec<u8>,
    pub(super) write_buf: Vec<u8>,
    pub(super) last_active: Instant,
    pub(super) keep_alive: bool,
    pub(super) ready_to_write: bool,
}

pub struct Server {
    pub(crate) listeners: Vec<TcpListener>,
    pub(crate) routes: RouteConfig,
    pub(crate) vhosts: HashMap<String, RouteConfig>, // Host -> RouteConfig
    pub(crate) max_upload: usize,
    pub(crate) idle_timeout: Duration,
    pub(crate) sessions: HashMap<String, Instant>, // SID -> last_seen
    pub(crate) cgi_ext: HashMap<String, String>,   // ".py" -> "cgi-bin"
}

impl Server {
   pub fn new(listen_csv: &str, routes: RouteConfig) -> Self {
    use std::net::TcpListener;
    use std::collections::HashSet;

    let mut listeners = Vec::new();
    let mut seen = HashSet::<String>::new();
    let mut errors: Vec<(String, std::io::Error)> = Vec::new();

    for part in listen_csv.split(',') {
        let addr = part.trim().to_string();
        if addr.is_empty() { continue; }

        // Catch duplicates in config
        if !seen.insert(addr.clone()) {
            eprintln!("[config] duplicate listen address ignored: {}", addr);
            continue;
        }

        match TcpListener::bind(&addr) {
            Ok(listener) => {
                listener.set_nonblocking(true).expect("set nonblocking(true)");
                listeners.push(listener);
                eprintln!("[listen] bound {}", addr);
            }
            Err(e) => {
                // Don’t panic; remember the error and keep going
                eprintln!("[listen] FAILED to bind {}: {}", addr, e);
                errors.push((addr, e));
            }
        }
    }

    if listeners.is_empty() {
        // Nothing usable -> hard fail so it’s obvious
        panic!("no valid listeners after processing listen='{}'", listen_csv);
    }

    if !errors.is_empty() {
        eprintln!("[listen] some addresses failed; server will run on the successful ones only");
    }

    Server {
        listeners,
        routes,
        vhosts: HashMap::new(),
        max_upload: 10 * 1024 * 1024,
        idle_timeout: Duration::from_secs(10),
        sessions: HashMap::new(),
        cgi_ext: HashMap::new(),
    }
}


    pub fn set_max_upload(&mut self, n: usize) { self.max_upload = n; }
    pub fn set_cgi_ext_map(&mut self, m: HashMap<String, String>) { self.cgi_ext = m; }
    pub fn set_vhosts(&mut self, m: HashMap<String, RouteConfig>) { self.vhosts = m; }
}
