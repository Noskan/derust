//! CLI driver for `tmclient-world` supporting 100-seed A/B differential parity (`--parity`,
//! `--mode scalar|soa`) and 4-stage wall-clock/VmHWM benchmarking (`--bench`, PGO workloads).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use tmclient_world::workload::{Fnv1a64, WorldWorkloadCorpus, WorldWorkspaceArena, run_seed};

fn read_peak_rss_mb() -> f64 {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:").or_else(|| line.strip_prefix("VmRSS:"))
            && let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<f64>().ok())
        {
            return kb / 1024.0;
        }
    }
    0.0
}

fn resolve_default_data_dir() -> Option<PathBuf> {
    for cand in ["data/global", "../data/global"] {
        let p = PathBuf::from(cand);
        if p.join("cdata.bin").is_file() {
            return Some(p);
        }
    }
    None
}

fn main() {
    let mut data_dir = resolve_default_data_dir();
    let mut bench_mode = false;
    let mut scalar_mode = false;
    let mut synthetic = false;
    let mut seeds = 100_u32;
    let mut iters = 6_u32;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => {
                if let Some(m) = args.next() {
                    scalar_mode = m == "scalar";
                }
            }
            "--scalar" => scalar_mode = true,
            "--soa" => scalar_mode = false,
            "--bench" => bench_mode = true,
            "--parity" => bench_mode = false,
            "--synthetic" => synthetic = true,
            "--data-dir" => {
                data_dir = args.next().map(PathBuf::from);
            }
            "--seeds" => {
                if let Some(n) = args.next().and_then(|s| s.parse::<u32>().ok()) {
                    seeds = n;
                }
            }
            "--iters" => {
                if let Some(n) = args.next().and_then(|s| s.parse::<u32>().ok()) {
                    iters = n;
                }
            }
            _ => {}
        }
    }

    let corpus = if synthetic {
        WorldWorkloadCorpus::build_synthetic()
    } else {
        WorldWorkloadCorpus::load_or_synthetic(data_dir.as_deref())
    };
    let mut arena = WorldWorkspaceArena::default();

    if !bench_mode {
        let mut master = Fnv1a64::default();
        let mut master_fsum = 0.0_f64;
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &corpus, &mut arena, scalar_mode);
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master.u32(digest as u32);
            master.u32((digest >> 32) as u32);
            master_fsum += fsum;
        }
        println!("master={:016x} master_fsum={master_fsum:.6}", master.0);
        return;
    }

    // Warmup pass
    let mut warm = 0_u64;
    for s in 0..8.min(seeds) {
        let (d, _) = run_seed(s, &corpus, &mut arena, scalar_mode);
        warm ^= d;
    }

    let t0 = Instant::now();
    let mut master = Fnv1a64::default();
    let mut master_fsum = 0.0_f64;
    for _ in 0..iters {
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &corpus, &mut arena, scalar_mode);
            master.u32(digest as u32);
            master.u32((digest >> 32) as u32);
            master_fsum += fsum;
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_mb = read_peak_rss_mb();
    println!(
        "wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} master={:016x} master_fsum={master_fsum:.4} warm={warm:016x}",
        master.0
    );
}
