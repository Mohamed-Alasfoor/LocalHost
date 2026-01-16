use std::collections::HashMap;

#[derive(Clone, Debug)]
pub enum RouteAction {
    ServeDirectory(String),     // root dir
    Redirect(String),
    Cgi(String),                // directory that contains the scripts
}

#[derive(Clone, Debug)]
pub struct Route {
    pub path: String,           // URL prefix, e.g. "/py"
    pub methods: Vec<String>,   // accepted methods
    pub action: RouteAction,
    pub autoindex: bool,        // directory listing on/off
    pub default_file: Option<String>, 
}

#[derive(Clone, Debug, Default)]
pub struct RouteConfig {
    pub routes: HashMap<String, Route>, // key: path
}

impl RouteConfig {
    pub fn new() -> Self {
        Self { routes: HashMap::new() }
    }
    pub fn add_route(&mut self, route: Route) {
        self.routes.insert(route.path.clone(), route);
    }
    pub fn find(&self, path: &str) -> Option<&Route> {
        // longest-prefix match
        let mut best: Option<&Route> = None;
        let mut best_len = 0usize;
        for (k, r) in &self.routes {
            if path.starts_with(k) && k.len() >= best_len {
                best = Some(r);
                best_len = k.len();
            }
        }
        best
    }
}
