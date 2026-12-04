//! Binary entrypoint for `loadbot` (`selftest`, `plan`, `prepare`, `run`).

#![forbid(unsafe_code)]

use std::process::ExitCode;

#[tokio::main]
async fn main() -> ExitCode {
    loadbot::cli::run_cli().await
}
