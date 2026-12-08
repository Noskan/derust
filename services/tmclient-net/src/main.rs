//! CLI entrypoint for `tmclient-net` deterministic parity (`--parity`) and PGO benchmarks (`--bench`).

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::time::Instant;

use tmclient_net::workload::run_workload;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mode = args.get(1).map_or("--bench", String::as_str);
    if mode != "--bench" && mode != "--parity" {
        eprintln!("usage: tmclient-net-cli [--bench|--parity] [seeds] [ops] [--scalar]");
        return ExitCode::from(2);
    }

    let seeds: u32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(100);
    let ops: usize = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(4000);
    let use_simd = !args.iter().any(|a| a == "--scalar");

    let t0 = Instant::now();
    let (digests, combined) = run_workload(seeds, ops, use_simd);
    let ms = t0.elapsed().as_secs_f64() * 1000.0;

    if mode == "--parity" {
        for (seed, d) in digests.iter().enumerate() {
            println!("DIGEST {seed} {d:016x}");
        }
    }
    println!("COMBINED {combined:016x}");
    println!("TIME_MS {ms:.2}");
    ExitCode::SUCCESS
}
