//! CLI entry point (`tmclient-common-cli`) for A/B differential parity and 4-stage PGO benchmarks.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process;
use std::time::Instant;

use tmclient_common::assets::{ARMIA_HEIGHT_SIZE, WorkloadAssets};
use tmclient_common::workload::{Fnv1a64, run_seed};

fn peak_rss_mb() -> f64 {
    if let Ok(status) = fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmHWM:")
                && let Some(kb_str) = rest.split_whitespace().next()
                && let Ok(kb) = kb_str.parse::<f64>()
            {
                return kb / 1024.0;
            }
        }
    }
    0.0
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 6 {
        eprintln!(
            "Usage: {} <layer> <global> <tree> <--parity|--bench> <seeds> [--scalar]",
            args.first().map(String::as_str).unwrap_or("tmclient-common-cli")
        );
        process::exit(2);
    }

    let layer = Path::new(&args[1]);
    let global = Path::new(&args[2]);
    let tree = Path::new(&args[3]);
    let parity_mode = args[4] == "--parity";
    let seeds: u32 = args[5].parse().unwrap_or(100);
    let scalar = args.iter().any(|a| a == "--scalar");

    let assets = match WorkloadAssets::load(layer, global, tree) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Failed to load assets: {e}");
            process::exit(1);
        }
    };

    let mut work_height = vec![0i8; ARMIA_HEIGHT_SIZE * ARMIA_HEIGHT_SIZE];
    let mut combined = Fnv1a64::new();

    let t0 = Instant::now();
    for s in 0..seeds {
        let digest = run_seed(&assets, s, scalar, &mut work_height);
        combined.u64_val(digest);
        if parity_mode {
            println!("SEED {s:03} = {digest:016x}");
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if parity_mode {
        println!("COMBINED = {:016x}", combined.h);
    } else {
        println!(
            "BENCH seeds={seeds} mode={} wall_ms={wall_ms:.2} rss_mb={:.2} combined={:016x}",
            if scalar { "scalar" } else { "soa_simd" },
            peak_rss_mb(),
            combined.h
        );
    }
}
