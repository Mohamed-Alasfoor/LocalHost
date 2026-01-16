// src/server/mod.rs
// Linux/WSL2 (epoll) implementation only.
#[cfg(unix)]
pub mod epoll;

#[cfg(unix)]
mod unix;

#[cfg(unix)]
pub use unix::Server;

// On non-UNIX, provide a dummy type so rust-analyzer on Windows stops complaining.
// (We never build/run this target.)
#[cfg(not(unix))]
#[allow(dead_code)]
pub struct Server;
