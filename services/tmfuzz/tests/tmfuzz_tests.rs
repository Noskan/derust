//! Integration tests for Safe Rust `tmfuzz` (replaying regression corpus + short mutation smoke).

use std::fs;
use std::path::PathBuf;

use tmfuzz::runner::{RunConfig, TargetKind, run_fuzz, run_regress};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn sock_fuzzer_handles_seeds_and_mutations_without_panic() {
    let cfg = RunConfig {
        target: TargetKind::Sock,
        tree: None,
        time_secs: 0,
        max_runs: Some(2_000),
        max_len: 4096,
        seed: 42,
        corpus_dir: None,
        seed_dirs: Vec::new(),
        regress_files: Vec::new(),
        artifact_dir: None,
    };
    let stats = run_fuzz(&cfg).expect("sock fuzz smoke should not crash");
    assert_eq!(stats.execs, 2_000);
    assert!(stats.unique_sigs >= 5);
}

#[test]
fn client_fuzzer_replays_regression_corpus_and_short_mutations() {
    let root = repo_root();
    let tree = root.join("build/linux/game-tree");
    let regress_dir = root.join("tests/fuzz/regress/client");
    let mut regress_files: Vec<PathBuf> = fs::read_dir(&regress_dir)
        .expect("read regress/client")
        .filter_map(|e| e.ok().map(|d| d.path()))
        .filter(|p| p.is_file())
        .collect();
    regress_files.sort();
    assert!(
        regress_files.len() >= 2,
        "expected versioned client regression corpus files"
    );

    let reg_cfg = RunConfig {
        target: TargetKind::Client,
        tree: Some(tree.clone()),
        time_secs: 0,
        max_runs: None,
        max_len: 9000,
        seed: 1,
        corpus_dir: None,
        seed_dirs: Vec::new(),
        regress_files,
        artifact_dir: None,
    };
    let reg_stats = run_regress(&reg_cfg).expect("client regression replay failed");
    assert!(reg_stats.execs >= 2);

    let fuzz_cfg = RunConfig {
        target: TargetKind::Client,
        tree: Some(tree),
        time_secs: 0,
        max_runs: Some(320),
        max_len: 9000,
        seed: 7,
        corpus_dir: None,
        seed_dirs: vec![regress_dir],
        regress_files: Vec::new(),
        artifact_dir: None,
    };
    let fuzz_stats = run_fuzz(&fuzz_cfg).expect("client mutation smoke should not crash");
    assert_eq!(fuzz_stats.execs, 320);
    assert!(fuzz_stats.unique_sigs >= 10);
}
