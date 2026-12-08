//! Wave 6 (`Frente 2`) & Wave 11 (`Frente 1`) parity & 4-stage benchmark CLI (`tmclient-ui-cli`).
//!
//! Supports both legacy Wave 6 `<client-layer> <--parity|--bench> <seeds>` arguments and
//! self-contained Wave 11 `--mode scalar|soa --seeds 100 --iters <N> [--parity|--bench]` flags.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process;
use std::time::Instant;

use tmclient_ui::workload::{Wave6Assets, Wave6Rig, run_seed};
use tmclient_ui::workload_wave11::{Fnv1a64, Wave11UiArenaSoA, run_wave11_ui_seed};

fn read_peak_rss_mb() -> f64 {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:").or_else(|| line.strip_prefix("VmRSS:"))
            && let Some(kb_tok) = rest.split_whitespace().next()
            && let Ok(kb) = kb_tok.parse::<f64>()
        {
            return kb / 1024.0;
        }
    }
    0.0
}

fn run_wave11_cli(args: &[String]) {
    let mut bench_mode = false;
    let mut scalar_mode = false;
    let mut seeds = 100_u32;
    let mut iters = 0_u32;

    let mut it = args.iter().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--bench" => bench_mode = true,
            "--parity" => bench_mode = false,
            "--scalar" => scalar_mode = true,
            "--soa" => scalar_mode = false,
            "--mode" => {
                if let Some(m) = it.next() {
                    scalar_mode = m == "scalar";
                }
            }
            "--seeds" => {
                if let Some(v) = it.next()
                    && let Ok(n) = v.parse::<u32>()
                {
                    seeds = n;
                }
            }
            "--iters" => {
                if let Some(v) = it.next()
                    && let Ok(n) = v.parse::<u32>()
                {
                    iters = n;
                }
            }
            _ => {}
        }
    }
    if iters > 1 {
        bench_mode = true;
    }
    let effective_iters = iters.max(1);
    let mut arena = Wave11UiArenaSoA::new();

    if !bench_mode {
        let mut master = Fnv1a64::new();
        let mut master_fsum = 0.0_f64;
        for s in 0..seeds {
            let (digest, fsum) = run_wave11_ui_seed(s, &mut arena, scalar_mode);
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master.u32(digest as u32);
            master.u32((digest >> 32) as u32);
            master_fsum += fsum;
        }
        println!("master={:016x} master_fsum={master_fsum:.6}", master.0);
        return;
    }

    let t0 = Instant::now();
    let mut sink = 0_u64;
    let mut fsink = 0.0_f64;
    for _ in 0..effective_iters {
        for s in 0..seeds {
            let (digest, fsum) = run_wave11_ui_seed(s, &mut arena, scalar_mode);
            sink ^= digest;
            fsink += fsum;
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_mb = read_peak_rss_mb();
    println!(
        "mode={} wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} sink={sink:016x} fsink={fsink:.4}",
        if scalar_mode { "scalar" } else { "soa" }
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.get(1).is_some_and(|a| a.starts_with("--")) {
        run_wave11_cli(&args);
        return;
    }
    if args.len() < 4 {
        eprintln!(
            "Usage: {} <client-layer> <--parity|--bench> <seeds> [--scalar] [--legacy-compat] | --mode scalar|soa --seeds 100 --iters <N>",
            args.first().map_or("tmclient-ui-cli", String::as_str)
        );
        process::exit(2);
    }

    let layer_dir = Path::new(&args[1]);
    let mode = args[2].as_str();
    let seeds: u32 = args[3].parse().unwrap_or(0);
    let scalar_mode = args.iter().skip(4).any(|a| a == "--scalar");
    let legacy_compat = args.iter().skip(4).any(|a| a == "--legacy-compat");

    let assets = match Wave6Assets::load(layer_dir) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Failed to load Wave 6 assets: {e}");
            process::exit(1);
        }
    };
    let mut rig = Wave6Rig::new();

    if mode == "--parity" {
        let mut master = 1_469_598_103_934_665_603_u64;
        let mut master_fsum = 0.0_f64;
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &mut rig, &assets, scalar_mode, legacy_compat);
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master ^= digest;
            master = master.wrapping_mul(1_099_511_628_211);
            master_fsum += fsum;
        }
        println!("master={master:016x} master_fsum={master_fsum:.6}");
    } else if mode == "--bench" {
        let mut warm_acc = 0_u64;
        let mut warm_f = 0.0_f64;
        for s in 0..12_u32 {
            let (digest, fsum) = run_seed(s, &mut rig, &assets, scalar_mode, legacy_compat);
            warm_acc ^= digest;
            warm_f += fsum;
        }

        let t0 = Instant::now();
        let mut master = 1_469_598_103_934_665_603_u64;
        let mut master_fsum = 0.0_f64;
        for _rep in 0..8 {
            for s in 0..seeds {
                let (digest, fsum) = run_seed(s, &mut rig, &assets, scalar_mode, legacy_compat);
                master ^= digest;
                master = master.wrapping_mul(1_099_511_628_211);
                master_fsum += fsum;
            }
        }
        let ms = t0.elapsed().as_secs_f64() * 1000.0;
        let rss_mb = read_peak_rss_mb();
        println!(
            "wall_ms={ms:.2} peak_rss_mb={rss_mb:.2} master={master:016x} master_fsum={master_fsum:.6} warmup={warm_acc:016x}/{warm_f:.2}"
        );
    } else {
        eprintln!("Unknown mode: {mode}");
        process::exit(2);
    }
}
