//! Async daemon runtime: startup configuration, periodic file imports, control FIFO, and TCP server.

pub mod async_ops;
pub mod config;
pub mod control;
pub mod imports;
pub mod market_ops;
pub mod net_io;
pub mod server;

/// Prints a legacy `ServerAlert`-compatible diagnostic to `stderr`.
pub fn server_alert(text: &str, caption: &str) {
    eprintln!("[{caption}] {text}");
}
