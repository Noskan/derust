//! Entrypoint for the drop-in `TMSrv` daemon binary.
#![forbid(unsafe_code)]

use std::process::ExitCode;

use tmsrv::runtime::config::DaemonConfig;
use tmsrv::runtime::server::run_daemon;

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let cfg = DaemonConfig::from_env_and_args(&args);
    match run_daemon(cfg).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("TMSrv fatal error: {err}");
            ExitCode::from(1)
        }
    }
}
