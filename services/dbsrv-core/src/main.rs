//! CLI benchmark and A/B differential golden-output generator for `dbsrv-core`.
//!
//! Usage:
//! `dbsrv-core-cli [--seed-start N] [--seeds N] [--ops N] [--dump-golden PATH]`

#![forbid(unsafe_code)]

use std::env;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::process;

use dbsrv_core::prng::Fnv1a64;
use dbsrv_core::sessions::SessionRegistry;
use dbsrv_core::workload::run_seed;

fn main() {
    let args: Vec<String> = env::args().collect();
    let mut seed_start: u32 = 1;
    let mut seeds: u32 = 100;
    let mut ops: u32 = 400;
    let mut dump_golden: Option<String> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--seed-start" if i + 1 < args.len() => {
                seed_start = args[i + 1].parse().unwrap_or(1);
                i += 2;
            }
            "--seeds" if i + 1 < args.len() => {
                seeds = args[i + 1].parse().unwrap_or(100);
                i += 2;
            }
            "--ops" if i + 1 < args.len() => {
                ops = args[i + 1].parse().unwrap_or(400);
                i += 2;
            }
            "--dump-golden" if i + 1 < args.len() => {
                dump_golden = Some(args[i + 1].clone());
                i += 2;
            }
            _ => i += 1,
        }
    }

    let mut golden_writer = dump_golden.map(|path| {
        let f = File::create(&path).unwrap_or_else(|e| {
            eprintln!("Failed to open golden file {path}: {e}");
            process::exit(2);
        });
        BufWriter::new(f)
    });

    let mut reg = SessionRegistry::new();
    let mut combined = Fnv1a64::OFFSET;
    for s in seed_start..seed_start + seeds {
        let d = run_seed(s, ops, &mut reg);
        combined ^= d.combined_xor();
        if let Some(w) = golden_writer.as_mut() {
            let _ = writeln!(
                w,
                "seed={s} cipher={:016x} session={:016x} serial={:016x} rank={:016x} guild={:016x}",
                d.cipher, d.session, d.serial, d.rank, d.guild
            );
        }
    }
    if let Some(mut w) = golden_writer {
        let _ = w.flush();
    }

    println!("seeds={seeds} ops={ops} digest={combined:016x}");
}
