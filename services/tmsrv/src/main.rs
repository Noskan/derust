//! Entrypoint for the drop-in `TMSrv` daemon binary (`--bench`, `--parity`, or live daemon).
#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::time::Instant;

use tmsrv::runtime::config::DaemonConfig;
use tmsrv::runtime::server::run_daemon;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(mode) = args.get(1).map(String::as_str)
        && (mode == "--bench" || mode == "--parity")
    {
        let seeds: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
        let ops: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(1400);
        let t0 = Instant::now();
        let (digests, combined) = tmsrv_core::workload::run_workload(seeds, ops);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        if mode == "--parity" {
            for (seed, d) in digests.iter().enumerate() {
                println!("DIGEST {seed} {d:016x}");
            }
        }
        println!("COMBINED {combined:016x}");
        println!("TIME_MS {ms:.2}");
        return ExitCode::SUCCESS;
    }

    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("TMSrv runtime error: {err}");
            return ExitCode::from(1);
        }
    };
    let cfg = DaemonConfig::from_env_and_args(&args);
    match rt.block_on(run_daemon(cfg)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("TMSrv fatal error: {err}");
            ExitCode::from(1)
        }
    }
}
