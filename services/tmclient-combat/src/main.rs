//! Unified Wave 4 parity & benchmark CLI (`tmclient-wave4-cli`) across all 4 Safe Rust fronts.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process;
use std::time::Instant;

use tmclient_combat::workload::{Wave4Assets, Wave4Rig, run_seed};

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

fn main() {
    let args: Vec<String> = env::args().collect();
    if args.len() < 4 {
        eprintln!(
            "Usage: {} <client-layer> <--parity|--bench> <seeds> [--scalar] [--legacy-compat]",
            args.first().map_or("tmclient-wave4-cli", String::as_str)
        );
        process::exit(2);
    }

    let layer_dir = Path::new(&args[1]);
    let mode = args[2].as_str();
    let seeds: u32 = args[3].parse().unwrap_or(0);
    let scalar_mode = args.iter().skip(4).any(|a| a == "--scalar");
    let legacy_compat = args.iter().skip(4).any(|a| a == "--legacy-compat");

    let trn_tmp_dir = Path::new("/tmp/wave4_trn");
    let mut assets = match Wave4Assets::load(layer_dir, trn_tmp_dir) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("Failed to load Wave 4 assets from {}: {e}", layer_dir.display());
            process::exit(1);
        }
    };
    let mut rig = Wave4Rig::default();

    if mode == "--parity" {
        let mut master = 1_469_598_103_934_665_603u64;
        let mut master_fsum = 0.0f64;
        for s in 0..seeds {
            let (digest, fsum) = run_seed(s, &mut rig, &mut assets, trn_tmp_dir, scalar_mode, legacy_compat);
            println!("seed={s:03} digest={digest:016x} fsum={fsum:.6}");
            master ^= digest;
            master = master.wrapping_mul(1_099_511_628_211);
            master_fsum += fsum;
        }
        println!("master={master:016x} master_fsum={master_fsum:.6}");
    } else if mode == "--bench" {
        let mut warm_acc = 0u64;
        let mut warm_f = 0.0f64;
        for s in 0..9u32 {
            let (digest, fsum) = run_seed(s, &mut rig, &mut assets, trn_tmp_dir, scalar_mode, legacy_compat);
            warm_acc ^= digest;
            warm_f += fsum;
        }

        let t0 = Instant::now();
        let mut master = 1_469_598_103_934_665_603u64;
        let mut master_fsum = 0.0f64;
        for _rep in 0..6 {
            for s in 0..seeds {
                let (digest, fsum) = run_seed(s, &mut rig, &mut assets, trn_tmp_dir, scalar_mode, legacy_compat);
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
