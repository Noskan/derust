//! `tmsrv-core-cli` benchmark and differential parity runner (`--bench`, `--parity`, `--soa`).

#![forbid(unsafe_code)]

use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    let mut parity = false;
    let mut soa = false;
    let mut nums: Vec<usize> = Vec::new();
    for arg in args.iter().skip(1) {
        match arg.as_str() {
            "--parity" => parity = true,
            "--bench" => parity = false,
            "--soa" => soa = true,
            other => {
                if let Ok(n) = other.parse::<usize>() {
                    nums.push(n);
                } else {
                    eprintln!("unknown argument: {other}");
                    return ExitCode::FAILURE;
                }
            }
        }
    }
    let seeds = nums.first().copied().unwrap_or(100) as u32;
    let ops = nums.get(1).copied().unwrap_or(1400);

    let t0 = Instant::now();
    let (digests, combined) = if soa {
        tmsrv_core::workload::run_workload_soa(seeds, ops)
    } else {
        tmsrv_core::workload::run_workload(seeds, ops)
    };
    let ms = t0.elapsed().as_secs_f64() * 1000.0;

    if parity {
        for (seed, d) in digests.iter().enumerate() {
            println!("DIGEST {seed} {d:016x}");
        }
    }
    println!("COMBINED {combined:016x}");
    println!("TIME_MS {ms:.2}");
    ExitCode::SUCCESS
}
