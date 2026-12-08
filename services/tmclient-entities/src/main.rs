//! CLI driver for `tmclient-entities` supporting 100-seed A/B differential parity
//! (`--mode scalar|soa --seeds 100`), 4-stage wall-clock/VmHWM benchmarking
//! (`--iters <N>`, `--bench`), and LLVM Profile-Guided Optimization workloads.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use tmclient_entities::workload::{
    EntityWorkspaceArena, Fnv1a64, load_or_build_anisound_corpus, run_seed, run_wave12_seed,
};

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
    let mut anisound_path: Option<PathBuf> = None;
    let mut scalar_mode = false;
    let mut bench_mode = false;
    let mut wave12_only = false;
    let mut seeds = 100_u32;
    let mut iters = 1_u32;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--mode" => {
                if let Some(m) = args.next() {
                    scalar_mode = m.eq_ignore_ascii_case("scalar");
                }
            }
            "--scalar" => scalar_mode = true,
            "--soa" => scalar_mode = false,
            "--bench" => bench_mode = true,
            "--parity" => bench_mode = false,
            "--wave12" => wave12_only = true,
            "--anisound" => {
                if let Some(p) = args.next() {
                    anisound_path = Some(PathBuf::from(p));
                }
            }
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
                    iters = n.max(1);
                }
            }
            _ => {}
        }
    }

    let raw_anisound = load_or_build_anisound_corpus(anisound_path.as_deref());
    let mut arena = EntityWorkspaceArena::from_anisound_bytes(&raw_anisound);
    let mode_label = if scalar_mode { "scalar" } else { "soa" };

    if !bench_mode && iters == 1 {
        let t0 = Instant::now();
        let mut master = Fnv1a64::new();
        let mut master_fsum = 0.0_f64;
        for s in 0..seeds {
            let (digest, fsum) = if wave12_only {
                run_wave12_seed(s, &mut arena.fauna_soa, scalar_mode)
            } else {
                run_seed(s, &raw_anisound, &mut arena, scalar_mode)
            };
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master.u32(digest as u32);
            master.u32((digest >> 32) as u32);
            master_fsum += fsum;
        }
        let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let rss_mb = read_vmhwm_mb();
        println!(
            "mode={mode_label} master={:016x} master_fsum={master_fsum:.6} wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2}",
            master.h
        );
        return;
    }

    let t0 = Instant::now();
    let mut sink = 0_u64;
    let mut fsink = 0.0_f64;
    for _ in 0..iters {
        for s in 0..seeds {
            let (digest, fsum) = if wave12_only {
                run_wave12_seed(s, &mut arena.fauna_soa, scalar_mode)
            } else {
                run_seed(s, &raw_anisound, &mut arena, scalar_mode)
            };
            sink ^= digest;
            fsink += fsum;
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_mb = read_vmhwm_mb();
    println!(
        "mode={mode_label} seeds={seeds} iters={iters} wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} sink={sink:016x} fsink={fsink:.4}"
    );
}
