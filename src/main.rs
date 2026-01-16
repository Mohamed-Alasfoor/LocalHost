mod handlers;
mod http;
mod server;
mod config;

#[cfg(unix)]
use server::Server;

use config::routes::{Route, RouteAction, RouteConfig};
use config::loader::{parse_config_file, Loaded};

fn default_loaded() -> Loaded {
    let mut routes = RouteConfig::new();
    routes.add_route(Route {
        path: "/".into(),
        methods: vec!["GET".into()],
        action: RouteAction::ServeDirectory("www".into()),
        autoindex: false,
        default_file: None,
    });
    routes.add_route(Route {
        path: "/public".into(),
        methods: vec!["GET".into()],
        action: RouteAction::ServeDirectory("www".into()),
        autoindex: true,
        default_file: None,
    });
    routes.add_route(Route {
        path: "/upload".into(),
        methods: vec!["POST".into(), "DELETE".into()],
        action: RouteAction::ServeDirectory("uploads".into()),
        autoindex: false,
        default_file: None,
    });
    routes.add_route(Route {
        path: "/py".into(),
        methods: vec!["GET".into(), "POST".into()],
        action: RouteAction::Cgi("cgi-bin".into()),
        autoindex: false,
        default_file: None,
    });
    routes.add_route(Route {
        path: "/docs".into(),
        methods: vec!["GET".into()],
        action: RouteAction::Redirect("/".into()),
        autoindex: false,
        default_file: None,
    });

    config::loader::Loaded {
        listen_csv: "127.0.0.1:8080".into(),
        routes,
        max_upload: 10 * 1024 * 1024,
        cgi_ext: std::collections::HashMap::new(),
        vhosts: std::collections::HashMap::new(),
    }
}

#[cfg(unix)]
fn main() {
    let loaded = match parse_config_file("localhost.conf") {
    Ok(v) => v,
    Err(e) => {
        eprintln!("Config error: {e}");
        std::process::exit(1);
    }
};

    let mut server = Server::new(&loaded.listen_csv, loaded.routes);
    server.set_max_upload(loaded.max_upload);
    server.set_cgi_ext_map(loaded.cgi_ext);
    server.set_vhosts(loaded.vhosts);


    println!("Server running on http://{}", loaded.listen_csv);
    server.run();
}
#[cfg(not(unix))] fn main() { compile_error!("This project targets Linux/WSL2 with epoll. Build/run on a UNIX target like WSL2/Ubuntu"); }

// not build on Windows.
