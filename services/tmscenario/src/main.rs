//! CLI entrypoint for `tmscenario` (`scenario_tests` drop-in replacement in Safe Rust).
#![forbid(unsafe_code)]

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;

use tmscenario::runner::{RunnerConfig, run_scenarios, run_sweeps};

fn main() -> ExitCode {
    match parse_args(env::args().skip(1).collect()) {
        Ok(Some(cfg)) => {
            let res = if cfg.sweep {
                run_sweeps(&cfg)
            } else {
                run_scenarios(&cfg)
            };
            match res {
                Ok(true) => ExitCode::SUCCESS,
                Ok(false) => ExitCode::FAILURE,
                Err(msg) => {
                    eprintln!("tmscenario: {msg}");
                    ExitCode::from(2)
                }
            }
        }
        Ok(None) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("tmscenario: {msg}");
            ExitCode::from(2)
        }
    }
}

fn parse_args(args: Vec<String>) -> Result<Option<RunnerConfig>, String> {
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_usage();
        return Ok(None);
    }

    let default_jobs = thread::available_parallelism().map_or(1, usize::from);
    let mut tree: Option<PathBuf> = None;
    let mut mixlist: Option<PathBuf> = None;
    let mut filters = Vec::new();
    let mut jobs = default_jobs;
    let mut verbose = false;
    let mut list_only = false;
    let mut sweep = false;
    let mut known_path: Option<PathBuf> = None;
    let mut failures_path: Option<PathBuf> = None;

    let mut i = 0usize;
    while i < args.len() {
        let a = args[i].as_str();
        let next = |idx: &mut usize| -> Result<String, String> {
            *idx += 1;
            args.get(*idx).cloned().ok_or_else(|| format!("falta valor para {a}"))
        };
        match a {
            "-j" => {
                jobs = next(&mut i)?
                    .parse::<usize>()
                    .map_err(|_| "-j espera inteiro positivo".to_owned())?
                    .max(1);
            }
            "-v" => verbose = true,
            "--list" => list_only = true,
            "--keep" => {}
            "--sweep" => sweep = true,
            "--known" => known_path = Some(PathBuf::from(next(&mut i)?)),
            "--failures" => failures_path = Some(PathBuf::from(next(&mut i)?)),
            "--mixlist" => mixlist = Some(PathBuf::from(next(&mut i)?)),
            other if other.starts_with('-') => return Err(format!("opção desconhecida: {other}")),
            other => {
                if tree.is_none() {
                    tree = Some(PathBuf::from(other));
                } else {
                    filters.push(other.to_owned());
                }
            }
        }
        i += 1;
    }

    if list_only {
        return Ok(Some(RunnerConfig {
            tree: tree.unwrap_or_default(),
            mixlist,
            filters,
            jobs,
            verbose,
            list_only: true,
            sweep,
            known_path,
            failures_path,
        }));
    }

    let Some(tree) = tree else {
        print_usage();
        return Err("falta <árvore>".to_owned());
    };

    Ok(Some(RunnerConfig {
        tree,
        mixlist,
        filters,
        jobs,
        verbose,
        list_only: false,
        sweep,
        known_path,
        failures_path,
    }))
}

fn print_usage() {
    println!(
        "uso: tmscenario <árvore> [filtro...] [-j N] [-v] [--list] [--sweep]\n\
         \x20              [--known ARQ] [--failures ARQ] [--mixlist ARQ]"
    );
}
