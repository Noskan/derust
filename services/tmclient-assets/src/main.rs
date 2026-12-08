//! CLI driver for `tmclient-assets` supporting 100-seed A/B differential parity
//! (`--parity`), 4-stage wall-clock/VmHWM benchmarking (`--bench`, `--scalar`), and
//! LLVM Profile-Guided Optimization (`-Cprofile-generate` / `-Cprofile-use`) workloads.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use tmclient_assets::workload::{AssetWorkspaceArena, Fnv1a64, RawAssetCorpus, run_seed};

fn read_vmhwm_mb() -> f64 {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb_str = rest.split_whitespace().next().unwrap_or("0");
            if let Ok(kb) = kb_str.parse::<u64>() {
                return (kb as f64) / 1024.0;
            }
        }
    }
    0.0
}

fn main() {
    let mut asset_dir: Option<PathBuf> = None;
    let mut bench_mode = false;
    let mut scalar_mode = false;
    let mut synthetic_mode = false;
    let mut seeds = 100_u32;
    let mut iters = 4_u32;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--assets" => {
                if let Some(p) = args.next() {
                    asset_dir = Some(PathBuf::from(p));
                }
            }
            "--bench" => bench_mode = true,
            "--parity" => bench_mode = false,
            "--mode" => {
                if let Some(m) = args.next() {
                    scalar_mode = m == "scalar";
                }
            }
            "--scalar" => scalar_mode = true,
            "--soa" => scalar_mode = false,
            "--synthetic" => synthetic_mode = true,
            "--seeds" => {
                if let Some(v) = args.next()
                    && let Ok(n) = v.parse::<u32>()
                {
                    seeds = n;
                }
            }
            "--iters" => {
                if let Some(v) = args.next()
                    && let Ok(n) = v.parse::<u32>()
                {
                    iters = n;
                }
            }
            _ => {}
        }
    }

    let corpus = if synthetic_mode {
        RawAssetCorpus::build_synthetic_fixture()
    } else {
        let dir = asset_dir.unwrap_or_else(|| PathBuf::from("build/derust-cliente/Derust"));
        if dir.join("object.bin").is_file() {
            RawAssetCorpus::load_from_dir(&dir).expect("failed to load WYD visual asset corpus")
        } else {
            RawAssetCorpus::build_synthetic_fixture()
        }
    };

    let mut arena = AssetWorkspaceArena::from_corpus(&corpus);

    if !bench_mode {
        let mut master = Fnv1a64::new();
        let mut master_fsum = 0.0_f64;
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &corpus, &mut arena, scalar_mode);
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master.u32(digest as u32);
            master.u32((digest >> 32) as u32);
            master_fsum += fsum;
        }
        println!("master={:016x} master_fsum={master_fsum:.6}", master.h);
        return;
    }

    let t0 = Instant::now();
    let mut sink = 0_u64;
    let mut fsink = 0.0_f64;
    for _ in 0..iters {
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &corpus, &mut arena, scalar_mode);
            sink ^= digest;
            fsink += fsum;
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_mb = read_vmhwm_mb();
    println!("wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} sink={sink:016x} fsink={fsink:.4}");
}
