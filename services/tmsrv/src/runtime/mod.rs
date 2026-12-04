//! Asynchronous runtime hosting `TMSrv` networking, `control.fifo`, logs, and Prometheus metrics.

pub mod config;
pub mod control;
pub mod logging;
pub mod net_io;
pub mod server;

/// Prints a C++-compatible modal/stderr alert (`[{title}] {text}`) for `server_boot_smoke.py`.
pub fn server_alert(text: &str, title: &str) {
    if title.is_empty() {
        eprintln!("[TMSrv] {text}");
    } else {
        eprintln!("[{title}] {text}");
    }
}
