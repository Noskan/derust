//! `DBSrv` binary entrypoint: runs `--bench`, `--parity`, or the production TCP/FIFO daemon.

#![forbid(unsafe_code)]

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if let Some(mode) = args.get(1).map(String::as_str)
        && (mode == "--bench" || mode == "--parity")
    {
        let seeds: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
        let ops: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(200);
        let t0 = Instant::now();
        let (digests, combined) = dbsrv::workload::run_workload(seeds, ops);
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

    if let Ok(cwd) = std::env::current_dir() {
        let exe = std::env::current_exe().ok();
        let target = dbsrv::runtime::config::resolve_daemon_run_dir(&cwd, exe.as_deref());
        if target != cwd {
            let _ = std::env::set_current_dir(&target);
        }
    }

    let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("dbsrv: tokio runtime failed: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = rt.block_on(dbsrv::runtime::server::run_daemon(Path::new("."))) {
        eprintln!("dbsrv: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
