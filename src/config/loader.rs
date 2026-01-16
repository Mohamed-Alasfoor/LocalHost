use anyhow::{anyhow, Result};
use std::collections::HashMap;
use std::fs;

use super::routes::{Route, RouteAction, RouteConfig};
use crate::handlers::errors::set_error_dir;

#[derive(Clone, Debug, Default)]
pub struct PendingRoute {
    pub path: String,
    pub methods: Vec<String>,
    pub root: Option<String>,
    pub redirect: Option<String>,
    pub cgi_dir: Option<String>,
    pub default_file: Option<String>,
    pub autoindex: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Loaded {
    pub listen_csv: String,
    pub routes: RouteConfig,
    pub max_upload: usize,
    pub cgi_ext: HashMap<String, String>, // ".py" -> "cgi-bin"
    pub vhosts: HashMap<String, RouteConfig>, // "test.com" -> RouteConfig
}

pub fn add_pending(routes: &mut RouteConfig, pr: PendingRoute) {
    let action = if let Some(loc) = pr.redirect {
        RouteAction::Redirect(loc)
    } else if let Some(dir) = pr.cgi_dir {
        RouteAction::Cgi(dir)
    } else if let Some(root) = pr.root {
        RouteAction::ServeDirectory(root)
    } else {
        RouteAction::ServeDirectory("www".to_string())
    };

    let route = Route {
        path: pr.path,
        methods: if pr.methods.is_empty() { vec!["GET".into()] } else { pr.methods },
        action,
        autoindex: pr.autoindex,
        default_file: pr.default_file, // NEW: carry through from config
    };
    routes.add_route(route);
}


/// Read file then parse
pub fn parse_config_file(path: &str) -> Result<Loaded> {
    let txt = fs::read_to_string(path)
        .map_err(|e| anyhow!("failed to read config '{}': {}", path, e))?;
    parse_config_str(&txt)
}

pub fn parse_config_str(s: &str) -> Result<Loaded> {
    let mut listen = String::new();
    let mut routes = RouteConfig::new();
    let mut max_upload: usize = 10 * 1024 * 1024; // default 10 MiB
    let mut cgi_ext: HashMap<String, String> = HashMap::new();
    let mut error_dir: Option<String> = None;
    let mut vhosts: HashMap<String, RouteConfig> = HashMap::new();

    enum State {
        Top,
        InRoute(PendingRoute),
        InVhost { host: String, inner_state: Box<State>, vroutes: RouteConfig },
    }
    let mut state = State::Top;

    for (lineno, raw) in s.lines().enumerate() {
        let mut line = raw.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        if let Some(idx) = line.find('#') { line = &line[..idx].trim(); }
        if line.is_empty() { continue; }

        match &mut state {
            State::Top => {
                // tolerate stray top-level brace
                if line == "}" { continue; }

                if let Some(host) = parse_vhost_open(line) {
                    state = State::InVhost {
                        host: host.to_string(),
                        inner_state: Box::new(State::Top),
                        vroutes: RouteConfig::new(),
                    };
                    continue;
                }

                if let Some((k, v)) = split_kv(line) {
                    match k.to_ascii_lowercase().as_str() {
                        "listen" => listen = v.to_string(),
                        "error_dir" => { error_dir = Some(v.to_string()); }
                        "client_max_body_size" => {
                            max_upload = v.parse::<usize>().map_err(|_| anyhow!("invalid client_max_body_size at line {}", lineno+1))?;
                        }
                        "cgi_ext" => {
                            for pair in v.split(',') {
                                let p = pair.trim();
                                if p.is_empty() { continue; }
                                if let Some((ext, dir)) = p.split_once('=') {
                                    let e = ext.trim().to_string();
                                    let d = dir.trim().to_string();
                                    if !e.starts_with('.') || d.is_empty() {
                                        return Err(anyhow!("bad cgi_ext entry '{}' at line {}", p, lineno+1));
                                    }
                                    cgi_ext.insert(e, d);
                                } else {
                                    return Err(anyhow!("bad cgi_ext pair '{}' at line {}", p, lineno+1));
                                }
                            }
                        }
                        other => return Err(anyhow!("unknown key '{}' at line {}", other, lineno + 1)),
                    }
                } else if let Some(route_path) = parse_route_open(line) {
                    state = State::InRoute(PendingRoute { path: route_path.to_string(), ..Default::default() });
                } else {
                    return Err(anyhow!("syntax error at line {}: '{}'", lineno + 1, line));
                }
            }

            State::InRoute(pr) => {
                if line == "}" {
                    let finished = pr.clone();
                    add_pending(&mut routes, finished);
                    *pr = PendingRoute::default();
                    state = State::Top;
                    continue;
                }
                if let Some((k, v)) = split_kv(line) {
                    match k.to_ascii_lowercase().as_str() {
                        "methods" => pr.methods = csv_vec(v),
                        "root" => pr.root = Some(v.to_string()),
                        "redirect" => pr.redirect = Some(v.to_string()),
                        "cgi" => pr.cgi_dir = Some(v.to_string()),
                        "default_file" | "default" => pr.default_file = Some(v.to_string()),
                        "autoindex" => pr.autoindex = truthy(v),
                        other => return Err(anyhow!("unknown route key '{}' at line {}", other, lineno + 1)),
                    }
                } else {
                    return Err(anyhow!("syntax error in route at line {}", lineno + 1));
                }
            }

            State::InVhost { host, inner_state, vroutes } => {
                // IMPORTANT: handle '}' depending on the *inner* state first
                match &mut **inner_state {
                    // Closing a route *inside* the vhost
                    State::InRoute(pr) if line == "}" => {
                        let finished = pr.clone();
                        add_pending(vroutes, finished);
                        **inner_state = State::Top;
                        continue;
                    }

                    // Closing the vhost itself
                    State::Top if line == "}" => {
                        vhosts.insert(host.clone(), vroutes.clone());
                        state = State::Top;
                        continue;
                    }

                    // Expect starting a route inside vhost
                    State::Top => {
                        if let Some(route_path) = parse_route_open(line) {
                            **inner_state = State::InRoute(PendingRoute { path: route_path.to_string(), ..Default::default() });
                            continue;
                        } else {
                            return Err(anyhow!("syntax error in vhost '{}' at line {}", host, lineno + 1));
                        }
                    }

                    // Route body lines inside vhost
                    State::InRoute(pr) => {
                        if let Some((k, v)) = split_kv(line) {
                            match k.to_ascii_lowercase().as_str() {
                                "methods" => pr.methods = csv_vec(v),
                                "root" => pr.root = Some(v.to_string()),
                                "redirect" => pr.redirect = Some(v.to_string()),
                                "cgi" => pr.cgi_dir = Some(v.to_string()),
                                "default_file" | "default" => pr.default_file = Some(v.to_string()),
                                "autoindex" => pr.autoindex = truthy(v),
                                other => return Err(anyhow!("unknown route key '{}' at line {}", other, lineno + 1)),
                            }
                        } else {
                            return Err(anyhow!("syntax error in vhost route at line {}", lineno + 1));
                        }
                    }

                    _ => unreachable!(),
                }
            }
        }
    }

    if listen.is_empty() {
        listen = "127.0.0.1:8080".into();
    }

    if let Some(dir) = error_dir {
        set_error_dir(&dir);
    }

    Ok(Loaded { listen_csv: listen, routes, max_upload, cgi_ext, vhosts })
}

fn split_kv(line: &str) -> Option<(&str, &str)> {
    let (k, v) = line.split_once('=')?;
    Some((k.trim(), v.trim()))
}

fn parse_route_open(line: &str) -> Option<&str> {
    // Accept: "route /path {" with any whitespace between tokens
    let rest = line.strip_prefix("route")?.trim_start();
    let mut it = rest.split_whitespace();
    let path = it.next()?.trim();
    let next = it.next()?.trim();
    if next == "{" && path.starts_with('/') {
        return Some(path);
    }
    None
}

fn parse_vhost_open(line: &str) -> Option<&str> {
    // Accept: "vhost example.com {" with any whitespace between tokens
    let rest = line.strip_prefix("vhost")?.trim_start();
    let mut it = rest.split_whitespace();
    let host = it.next()?.trim();
    let next = it.next()?.trim();
    if !host.is_empty() && next == "{" {
        return Some(host);
    }
    None
}

fn csv_vec(v: &str) -> Vec<String> {
    v.split(',')
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect()
}

fn truthy(v: &str) -> bool {
    matches!(v.to_ascii_lowercase().as_str(), "on" | "true" | "yes" | "1")
}
