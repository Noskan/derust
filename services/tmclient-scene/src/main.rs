//! Wave 5 (`Frente 1`) & Wave 11 (`Frente 1`) parity & 4-stage benchmark CLI (`tmclient-scene-cli`).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process;
use std::time::Instant;

use tmclient_scene::workload::{Wave5Assets, Wave5Rig, run_seed};
use tmclient_scene::workload_wave11::{Wave11SceneArena, run_wave11_scene_seed};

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
    let mut arena = Wave11SceneArena::new();

    if !bench_mode {
        let mut master = 0xCBF2_9CE4_8422_2325_u64;
        for s in 0..seeds {
            let digest = run_wave11_scene_seed(s, &mut arena, scalar_mode);
            println!("seed={s:03} digest={digest:016x}");
            master ^= digest;
            master = master.wrapping_mul(0x0100_0000_01B3);
        }
        println!("master={master:016x}");
        return;
    }

    let t0 = Instant::now();
    let mut sink = 0_u64;
    for _ in 0..effective_iters {
        for s in 0..seeds {
            sink ^= run_wave11_scene_seed(s, &mut arena, scalar_mode);
        }
    }
    let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rss_mb = read_peak_rss_mb();
    println!(
        "mode={} wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} sink={sink:016x}",
        if scalar_mode { "scalar" } else { "soa" }
    );
}

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.get(1).is_some_and(|a| a.starts_with("--")) {
        run_wave11_cli(&args);
        return;
    }
    if args.len() < 5 {
        eprintln!(
            "Usage: {} <client-layer> <heightmap-path> <--parity|--bench> <seeds> [--scalar] [--legacy-compat] | --mode scalar|soa --seeds 100 --iters <N>",
            args.first().map_or("tmclient-scene-cli", String::as_str)
        );
        process::exit(2);
    }

    let layer_dir = Path::new(&args[1]);
    let hm_path = Path::new(&args[2]);
    let mode = args[3].as_str();
    let seeds: u32 = args[4].parse().unwrap_or(0);
    let scalar_mode = args.iter().skip(5).any(|a| a == "--scalar");
    let legacy_compat = args.iter().skip(5).any(|a| a == "--legacy-compat");

    let mut assets = match Wave5Assets::load(layer_dir, hm_path) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Failed to load Wave 5 assets: {e}");
            process::exit(1);
        }
    };
    let mut rig = Wave5Rig::default();

    if mode == "--parity" {
        let mut master = 1_469_598_103_934_665_603u64;
        let mut master_fsum = 0.0f64;
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &mut rig, &mut assets, scalar_mode, legacy_compat);
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master ^= digest;
            master = master.wrapping_mul(1_099_511_628_211);
            master_fsum += fsum;
        }
        println!("master={master:016x} master_fsum={master_fsum:.6}");
    } else if mode == "--bench" {
        let mut warm_acc = 0u64;
        let mut warm_f = 0.0f64;
        for s in 0..12u32 {
            let (digest, fsum) = run_seed(s, &mut rig, &mut assets, scalar_mode, legacy_compat);
            warm_acc ^= digest;
            warm_f += fsum;
        }

        let t0 = Instant::now();
        let mut master = 1_469_598_103_934_665_603u64;
        let mut master_fsum = 0.0f64;
        for _rep in 0..8 {
            for s in 0..seeds {
                let (digest, fsum) = run_seed(s, &mut rig, &mut assets, scalar_mode, legacy_compat);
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
