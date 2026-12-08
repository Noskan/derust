//! CLI runner for `tmclient-gameplay` differential parity (`--parity`) and
//! 4-stage PGO benchmarking (`--bench`, optional `--scalar`).

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use tmclient_gameplay::mix_inventory::InventoryGrid;
use tmclient_gameplay::mix_recipe::MixSession;
use tmclient_gameplay::workload::{GameplayAssets, run_seed};

fn read_peak_rss_mb() -> f64 {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return 0.0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            let kb_str = rest.trim().trim_end_matches("kB").trim();
            if let Ok(kb) = kb_str.parse::<f64>() {
                return kb / 1024.0;
            }
        }
    }
    0.0
}

fn execute_cli(args: &[String]) -> Result<(), String> {
    if args.len() < 4 {
        return Err(format!(
            "Usage: {} <client-layer> <--parity|--bench> <seeds> [--scalar]",
            args.first().map(String::as_str).unwrap_or("tmclient-gameplay-cli")
        ));
    }

    let layer_dir = Path::new(&args[1]);
    let mode = args[2].as_str();
    let seeds: u32 = args[3]
        .parse()
        .map_err(|_| format!("invalid seed count: {}", args[3]))?;
    let use_soa = !args.iter().any(|a| a == "--scalar");
    let legacy_compat = args.iter().any(|a| a == "--legacy-compat");

    let assets = GameplayAssets::load(layer_dir)?;
    let mut mix = MixSession::new(1001);
    mix.legacy_npc55_coord_bug = legacy_compat;
    let mut inv = InventoryGrid::new();
    let mut sent_packets = Vec::with_capacity(4);

    const FNV_INIT: u64 = 1_469_598_103_934_665_603;
    const FNV_PRIME: u64 = 1_099_511_628_211;

    match mode {
        "--parity" => {
            let mut master = FNV_INIT;
            for s in 0..seeds {
                let d = run_seed(s, &assets, &mut mix, &mut inv, &mut sent_packets, use_soa, true);
                println!("seed={s:03} digest={d:016x}");
                master ^= d;
                master = master.wrapping_mul(FNV_PRIME);
            }
            println!("master={master:016x}");
            Ok(())
        }
        "--bench" => {
            let mut warmup = 0u64;
            for s in 0..8 {
                warmup ^= run_seed(s, &assets, &mut mix, &mut inv, &mut sent_packets, use_soa, false);
            }
            let t0 = Instant::now();
            let mut master = FNV_INIT;
            for _ in 0..8 {
                for s in 0..seeds {
                    let d = run_seed(s, &assets, &mut mix, &mut inv, &mut sent_packets, use_soa, false);
                    master ^= d;
                    master = master.wrapping_mul(FNV_PRIME);
                }
            }
            let wall_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let rss_mb = read_peak_rss_mb();
            println!("wall_ms={wall_ms:.2} peak_rss_mb={rss_mb:.2} master={master:016x} warmup={warmup:016x}");
            Ok(())
        }
        other => Err(format!("unknown mode: {other}")),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match execute_cli(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_handles_valid_and_invalid_invocations() {
        assert!(read_peak_rss_mb() >= 0.0);
        assert!(execute_cli(&["cli".into()]).is_err());
        assert!(execute_cli(&["cli".into(), "/bad".into(), "--parity".into(), "abc".into()]).is_err());

        let layer = Path::new("../..").join("build/migration-tmclient-common/client-layer");
        if layer.exists() {
            let l = layer.to_string_lossy().into_owned();
            assert!(execute_cli(&["cli".into(), l.clone(), "--parity".into(), "2".into()]).is_ok());
            assert!(execute_cli(&["cli".into(), l.clone(), "--bench".into(), "2".into(), "--scalar".into()]).is_ok());
            assert!(execute_cli(&["cli".into(), l, "--unknown".into(), "2".into()]).is_err());
        }
    }
}
