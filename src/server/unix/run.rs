#![cfg(unix)]

use super::helpers::extract_sid;
use super::http::ServerHttpExt;
use super::types::{Conn, Server};
use crate::server::epoll::Epoll;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::io::AsRawFd;
use std::os::unix::io::RawFd;
use std::time::{Duration, Instant};

impl Server {
    pub fn run(&mut self) {
        let ep = Epoll::new().expect("epoll_create1");
        for l in &self.listeners {
            ep.add(l.as_raw_fd(), false).expect("epoll add listener");
        }

        let mut conns: HashMap<RawFd, Conn> = HashMap::new();

        loop {
            self.sweep_sessions();

            // idle timeouts
            let now = Instant::now();
            let idle = self.idle_timeout;
            let mut to_close: Vec<RawFd> = Vec::new();
            for (fd, c) in conns.iter() {
                if now.duration_since(c.last_active) > idle {
                    to_close.push(*fd);
                }
            }
            for fd in to_close {
                if let Some(c) = conns.remove(&fd) {
                    let _ = ep.del(fd);
                    let _ = c.stream.shutdown(Shutdown::Both);
                }
            }

            let events = match ep.wait(1000) {
                Ok(ev) => ev,
                Err(_) => continue,
            };

            for ev in events {
                // Accept on any ready listener
                if self.listeners.iter().any(|l| l.as_raw_fd() == ev.fd) {
                    let listener = self.listeners.iter().find(|l| l.as_raw_fd() == ev.fd).unwrap();
                    loop {
                        match listener.accept() {
                            Ok((stream, _)) => {
                                let _ = stream.set_nonblocking(true);
                                let fd = stream.as_raw_fd();
                                let _ = ep.add(fd, false);
                                conns.insert(fd, Conn {
                                    stream,
                                    read_buf: Vec::with_capacity(8192),
                                    write_buf: Vec::new(),
                                    last_active: Instant::now(),
                                    keep_alive: true,
                                    ready_to_write: false,
                                });
                                continue; // keep accepting until WouldBlock
                            }
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(_) => break,
                        }
                    }
                    continue;
                }

                // Existing client
                if let Some(conn) = conns.get_mut(&ev.fd) {
                    conn.last_active = Instant::now();

                    // READ side
                    if ev.readable {
                        let mut tmp = [0u8; 8192];
                        loop {
                            match conn.stream.read(&mut tmp) {
                                Ok(0) => { conn.keep_alive = false; break; }  // peer closed
                                Ok(n) => {
                                    conn.read_buf.extend_from_slice(&tmp[..n]);
                                    if let Some(resp) = self.try_process(&conn.read_buf) {
                                        let bytes = resp.to_bytes(); // build full response
                                        conn.write_buf.extend_from_slice(&bytes);
                                        conn.ready_to_write = true;

                                        if let Some(conn_hdr) = resp.headers.get("Connection") {
                                            if conn_hdr.eq_ignore_ascii_case("close") {
                                                conn.keep_alive = false;
                                            }
                                        }
                                        break; // one request per wake
                                    } else {
                                        continue; // need more data
                                    }
                                }
                                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                                Err(_) => { conn.keep_alive = false; break; }
                            }
                        }
                        if conn.ready_to_write {
                            let _ = ep.r#mod(ev.fd, true); // watch for EPOLLOUT
                        }
                    }

                    // WRITE side
                    if ev.writable && !conn.write_buf.is_empty() {
                        match conn.stream.write(&conn.write_buf) {
                            Ok(0) => { /* try later */ }
                            Ok(n) => { conn.write_buf.drain(..n); }
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => { /* later */ }
                            Err(_) => { conn.keep_alive = false; conn.write_buf.clear(); }
                        }

                        if conn.write_buf.is_empty() {
                            conn.ready_to_write = false;
                            if conn.keep_alive {
                                conn.read_buf.clear();
                                let _ = ep.r#mod(ev.fd, false); // back to read
                            } else {
                                let c = conns.remove(&ev.fd).unwrap();
                                let _ = ep.del(ev.fd);
                                let _ = c.stream.shutdown(Shutdown::Both);
                                continue;
                            }
                        }
                    }
                } else {
                    let _ = ep.del(ev.fd);
                }
            }
        }
    }

    fn sweep_sessions(&mut self) {
        let cutoff = Instant::now() - Duration::from_secs(1800);
        self.sessions.retain(|_, t| *t >= cutoff);
    }
}
