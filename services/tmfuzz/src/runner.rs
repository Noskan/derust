//! Fuzzing engine: regression replay, corpus management, panic capture, and timed mutation runs.

use std::collections::HashSet;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::client_target::{ClientFuzzer, default_client_seeds};
use crate::mutator::mutate_bytes;
use crate::rng::{FuzzRng, fnv1a_64};
use crate::sock_target::{default_sock_seeds, run_sock_input};

/// Target selected for fuzzing or regression replay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetKind {
    Sock,
    Client,
}

impl TargetKind {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sock => "sock",
            Self::Client => "client",
        }
    }
}

/// Runtime parameters for a `tmfuzz` invocation.
#[derive(Debug, Clone)]
pub struct RunConfig {
    pub target: TargetKind,
    pub tree: Option<PathBuf>,
    pub time_secs: u64,
    pub max_runs: Option<u64>,
    pub max_len: usize,
    pub seed: u64,
    pub corpus_dir: Option<PathBuf>,
    pub seed_dirs: Vec<PathBuf>,
    pub regress_files: Vec<PathBuf>,
    pub artifact_dir: Option<PathBuf>,
}

/// Summary metrics from a fuzzing or regression execution.
#[derive(Debug, Clone, Copy)]
pub struct RunStats {
    pub execs: u64,
    pub corpus_size: usize,
    pub unique_sigs: usize,
    pub elapsed_secs: f64,
}

enum Harness {
    Sock,
    Client(Box<ClientFuzzer>),
}

impl Harness {
    fn init(target: TargetKind, tree: Option<&Path>) -> Result<Self, String> {
        match target {
            TargetKind::Sock => Ok(Self::Sock),
            TargetKind::Client => {
                let tree_dir = tree.ok_or_else(|| "client target requires --tree <game-tree>".to_owned())?;
                Ok(Self::Client(Box::new(ClientFuzzer::boot(tree_dir)?)))
            }
        }
    }

    fn execute_one(&mut self, input: &[u8]) -> Result<u64, String> {
        let res = catch_unwind(AssertUnwindSafe(|| match self {
            Self::Sock => Ok(run_sock_input(input)),
            Self::Client(f) => f.run_one(input),
        }));
        match res {
            Ok(inner) => inner,
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| (*s).to_owned())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "non-string panic payload".to_owned());
                Err(format!("panic: {msg}"))
            }
        }
    }
}

/// Replays an explicit list of regression inputs against `target`, failing on the first crash/error.
pub fn run_regress(cfg: &RunConfig) -> Result<RunStats, String> {
    let started = Instant::now();
    let mut harness = Harness::init(cfg.target, cfg.tree.as_deref())?;
    let mut sigs = HashSet::new();
    let mut execs = 0u64;

    for path in &cfg.regress_files {
        let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        match harness.execute_one(&bytes) {
            Ok(sig) => {
                sigs.insert(sig);
                execs += 1;
            }
            Err(err) => {
                return Err(format!("regression {} failed: {err}", path.display()));
            }
        }
    }

    Ok(RunStats {
        execs,
        corpus_size: cfg.regress_files.len(),
        unique_sigs: sigs.len(),
        elapsed_secs: started.elapsed().as_secs_f64(),
    })
}

/// Runs the timed / bounded mutation fuzzing loop with corpus feedback and crash artifact dumping.
pub fn run_fuzz(cfg: &RunConfig) -> Result<RunStats, String> {
    let started = Instant::now();
    let mut harness = Harness::init(cfg.target, cfg.tree.as_deref())?;
    let mut corpus = load_initial_corpus(cfg)?;
    let mut seen_sigs = HashSet::with_capacity(4096);
    let mut rng = FuzzRng::new(cfg.seed);
    let mut execs = 0u64;

    // Evaluate all initial seeds first so baseline signatures are registered.
    let initial_len = corpus.len();
    for (i, input) in corpus.iter().enumerate().take(initial_len) {
        match harness.execute_one(input) {
            Ok(sig) => {
                seen_sigs.insert(sig);
                execs += 1;
            }
            Err(err) => {
                let saved = save_crash(cfg.artifact_dir.as_deref(), input);
                return Err(format!("seed #{i} crashed ({err}); artifact: {}", saved.display()));
            }
        }
    }

    let deadline = if cfg.time_secs > 0 {
        Some(Instant::now() + Duration::from_secs(cfg.time_secs))
    } else {
        None
    };
    let max_corpus = 4096usize;
    let client_aware = cfg.target == TargetKind::Client;
    let mut candidate = Vec::with_capacity(cfg.max_len.min(1024));

    loop {
        if let Some(limit) = cfg.max_runs
            && execs >= limit
        {
            break;
        }
        if let Some(end) = deadline
            && Instant::now() >= end
        {
            break;
        }

        candidate.clear();
        let pick = &corpus[rng.gen_range(corpus.len())];
        candidate.extend_from_slice(pick);
        mutate_bytes(&mut candidate, &corpus, &mut rng, cfg.max_len, client_aware);

        match harness.execute_one(&candidate) {
            Ok(sig) => {
                execs += 1;
                if seen_sigs.insert(sig) && corpus.len() < max_corpus {
                    let stored = candidate.clone();
                    persist_corpus_entry(cfg.corpus_dir.as_deref(), &stored);
                    corpus.push(stored);
                }
            }
            Err(err) => {
                let saved = save_crash(cfg.artifact_dir.as_deref(), &candidate);
                return Err(format!(
                    "crash after {execs} execs ({err}); artifact: {}",
                    saved.display()
                ));
            }
        }
    }

    let elapsed_secs = started.elapsed().as_secs_f64();
    let rate = if elapsed_secs > 0.0 {
        (execs as f64) / elapsed_secs
    } else {
        execs as f64
    };
    println!(
        "stat::number_of_executed_units: {execs}\nstat::average_exec_per_sec: {:.0}\nstat::corpus_entries: {}\nstat::unique_signatures: {}",
        rate,
        corpus.len(),
        seen_sigs.len()
    );

    Ok(RunStats {
        execs,
        corpus_size: corpus.len(),
        unique_sigs: seen_sigs.len(),
        elapsed_secs,
    })
}

fn load_initial_corpus(cfg: &RunConfig) -> Result<Vec<Vec<u8>>, String> {
    let mut corpus = Vec::new();
    let mut dirs = Vec::new();
    if let Some(c) = &cfg.corpus_dir {
        dirs.push(c.clone());
    }
    dirs.extend(cfg.seed_dirs.iter().cloned());

    for dir in dirs {
        if !dir.is_dir() {
            continue;
        }
        let mut entries: Vec<PathBuf> = fs::read_dir(&dir)
            .map_err(|e| format!("read_dir {}: {e}", dir.display()))?
            .filter_map(|e| e.ok().map(|d| d.path()))
            .filter(|p| p.is_file())
            .collect();
        entries.sort();
        for p in entries {
            if let Ok(mut bytes) = fs::read(&p) {
                bytes.truncate(cfg.max_len);
                corpus.push(bytes);
            }
        }
    }

    if corpus.is_empty() {
        let built = match cfg.target {
            TargetKind::Sock => default_sock_seeds(),
            TargetKind::Client => default_client_seeds(),
        };
        for (_, mut bytes) in built {
            bytes.truncate(cfg.max_len);
            corpus.push(bytes);
        }
    }

    Ok(corpus)
}

fn persist_corpus_entry(corpus_dir: Option<&Path>, data: &[u8]) {
    let Some(dir) = corpus_dir else {
        return;
    };
    if fs::create_dir_all(dir).is_ok() {
        let name = format!("sig-{:016x}", fnv1a_64(data));
        let _ = fs::write(dir.join(name), data);
    }
}

fn save_crash(artifact_dir: Option<&Path>, data: &[u8]) -> PathBuf {
    let hash = fnv1a_64(data);
    let path = match artifact_dir {
        Some(dir) => {
            let _ = fs::create_dir_all(dir);
            dir.join(format!("crash-{hash:016x}"))
        }
        None => PathBuf::from(format!("crash-{hash:016x}")),
    };
    let _ = fs::write(&path, data);
    path
}
