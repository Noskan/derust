//! Fast integration tests for `tmscenario` (runs shops + quests sweeps against `build/linux/game-tree`).

use std::path::PathBuf;

use tmscenario::runner::{RunnerConfig, read_known_failures, run_sweeps};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn known_failures_file_parses_cleanly() {
    let known = read_known_failures(&repo_root().join("tests/scenario/known_failures.txt"))
        .expect("parse tests/scenario/known_failures.txt");
    assert!(known.len() >= 20, "expected known failures entries");
}

#[test]
fn shops_and_quests_sweeps_pass_against_rust_tmworld() {
    let root = repo_root();
    let cfg = RunnerConfig {
        tree: root.join("build/linux/game-tree"),
        mixlist: None,
        filters: vec!["shops".to_owned(), "quests".to_owned()],
        jobs: 2,
        verbose: false,
        list_only: false,
        known_path: Some(root.join("tests/scenario/known_failures.txt")),
        failures_path: None,
    };
    let ok = run_sweeps(&cfg).expect("run_sweeps");
    assert!(ok, "shops/quests sweeps should pass with zero unexpected failures");
}
