//! CLI driver for `tmclient-vfx` supporting 100-seed A/B differential parity
//! (`--mode scalar|soa`, `--wave13`, `--parity`), 4-stage wall-clock/VmHWM benchmarking
//! (`--bench`), and LLVM Profile-Guided Optimization (`-Cprofile-generate` / `-Cprofile-use`).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::time::Instant;

use tmclient_vfx::workload::{Fnv1a64, VfxWorkspaceArena, run_seed, run_wave13_seed};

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
    let mut bench_mode = false;
    let mut scalar_mode = false;
    let mut wave13_only = false;
    let mut seeds = 100_u32;
    let mut iters = 0_u32;

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--bench" => bench_mode = true,
            "--parity" => bench_mode = false,
            "--scalar" => scalar_mode = true,
            "--soa" => scalar_mode = false,
            "--wave13" => wave13_only = true,
            "--mode" => {
                if let Some(m) = args.next() {
                    scalar_mode = m == "scalar";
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
                    iters = n;
                }
            }
            _ => {}
        }
    }
    if iters > 0 && !bench_mode {
        bench_mode = iters > 1;
    }
    let effective_iters = iters.max(1);
    let mut arena = VfxWorkspaceArena::new();

    if !bench_mode {
        let mut master = Fnv1a64::new();
        let mut master_fsum = 0.0_f64;
        for s in 0..seeds {
            let (digest, fsum) = if wave13_only {
                run_wave13_seed(s, &mut arena, scalar_mode)
            } else {
                run_seed(s, &mut arena, scalar_mode)
            };
            if wave13_only {
                println!("seed={s:03} w13_digest={digest:016x} w13_fsum={fsum:.6}");
            } else {
                println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            }
            master.u32(digest as u32);
            master.u32((digest >> 32) as u32);
            master_fsum += fsum;
        }
        if wave13_only {
            println!("w13_master={:016x} w13_master_fsum={master_fsum:.6}", master.h);
        } else {
            println!("master={:016x} master_fsum={master_fsum:.6}", master.h);
        }
        return;
    }

    let t0 = Instant::now();
    let mut sink = 0_u64;
    let mut fsink = 0.0_f64;
    for _ in 0..effective_iters {
        for s in 0..seeds {
            let (digest, fsum) = if wave13_only {
                run_wave13_seed(s, &mut arena, scalar_mode)
            } else {
                run_seed(s, &mut arena, scalar_mode)
            };
            sink ^= digest;
            fsink += fsum;
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_mb = read_vmhwm_mb();
    println!(
        "mode={} wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} sink={sink:016x} fsink={fsink:.4}",
        if scalar_mode { "scalar" } else { "soa" }
    );
}
