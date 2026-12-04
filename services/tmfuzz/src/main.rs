//! CLI entrypoint for `tmfuzz` (Safe Rust replacement for C++ `tests/fuzz/`).
#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use tmfuzz::client_target::write_client_seeds;
use tmfuzz::runner::{RunConfig, TargetKind, run_fuzz, run_regress};
use tmfuzz::sock_target::write_sock_seeds;

fn main() -> ExitCode {
    match run_cli(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("tmfuzz: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run_cli(args: Vec<String>) -> Result<(), String> {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help") {
        print_usage();
        return Ok(());
    }

    let target = match args[0].as_str() {
        "sock" => TargetKind::Sock,
        "client" => TargetKind::Client,
        other => return Err(format!("unknown target '{other}' (expected 'sock' or 'client')")),
    };

    let mut cfg = RunConfig {
        target,
        tree: None,
        time_secs: 60,
        max_runs: None,
        max_len: 9000,
        seed: 0x2026_1204,
        corpus_dir: None,
        seed_dirs: Vec::new(),
        regress_files: Vec::new(),
        artifact_dir: None,
    };
    let mut write_seeds_dir: Option<PathBuf> = None;
    let mut regress_mode = false;

    let mut i = 1usize;
    while i < args.len() {
        let flag = args[i].as_str();
        let next = |idx: &mut usize| -> Result<String, String> {
            *idx += 1;
            args.get(*idx)
                .cloned()
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        match flag {
            "--tree" => cfg.tree = Some(PathBuf::from(next(&mut i)?)),
            "--time" => {
                cfg.time_secs = next(&mut i)?
                    .parse()
                    .map_err(|_| "--time expects non-negative integer seconds".to_owned())?;
            }
            "--runs" => {
                cfg.max_runs = Some(
                    next(&mut i)?
                        .parse()
                        .map_err(|_| "--runs expects positive integer".to_owned())?,
                );
            }
            "--max-len" => {
                cfg.max_len = next(&mut i)?
                    .parse()
                    .map_err(|_| "--max-len expects positive integer".to_owned())?;
            }
            "--seed" => {
                cfg.seed = next(&mut i)?
                    .parse()
                    .map_err(|_| "--seed expects u64 integer".to_owned())?;
            }
            "--corpus" => cfg.corpus_dir = Some(PathBuf::from(next(&mut i)?)),
            "--seeds" => cfg.seed_dirs.push(PathBuf::from(next(&mut i)?)),
            "--artifact-dir" => cfg.artifact_dir = Some(PathBuf::from(next(&mut i)?)),
            "--write-seeds" => write_seeds_dir = Some(PathBuf::from(next(&mut i)?)),
            "--regress" => regress_mode = true,
            other if !other.starts_with('-') => cfg.regress_files.push(PathBuf::from(other)),
            other => return Err(format!("unknown flag '{other}'")),
        }
        i += 1;
    }

    if let Some(dir) = write_seeds_dir {
        let n = match target {
            TargetKind::Sock => write_sock_seeds(&dir)?,
            TargetKind::Client => write_client_seeds(&dir)?,
        };
        println!("tmfuzz: wrote {n} seeds for {} into {}", target.name(), dir.display());
        return Ok(());
    }

    if regress_mode {
        let stats = run_regress(&cfg)?;
        println!(
            "tmfuzz: regress {} ok ({} files, {:.2}s)",
            target.name(),
            stats.execs,
            stats.elapsed_secs
        );
        return Ok(());
    }

    let _ = run_fuzz(&cfg)?;
    Ok(())
}

fn print_usage() {
    println!(
        "Uso: tmfuzz <sock|client> [--tree DIR] [--time S] [--runs N] [--max-len N] [--seed N]\n\
         \x20           [--corpus DIR] [--seeds DIR]... [--artifact-dir DIR] [--write-seeds DIR]\n\
         \x20           [--regress FILE...]"
    );
}
