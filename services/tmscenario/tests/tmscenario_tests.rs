#![forbid(unsafe_code)]
//! Fast integration tests for `tmscenario` (known_failures parser, scenario smoke suite, and shops/quests sweeps).

use std::path::PathBuf;

use tmscenario::runner::{RunnerConfig, read_known_failures, run_scenarios, run_sweeps};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn known_failures_file_parses_cleanly() {
    let known = read_known_failures(&repo_root().join("services/tmscenario/known_failures.txt"))
        .expect("parse services/tmscenario/known_failures.txt");
    assert!(known.len() >= 20, "expected known failures entries");
}

#[test]
fn scenario_smoke_and_sweeps_pass_against_rust_tmworld() {
    let root = repo_root();
    let tree = root.join("build/linux/game-tree");
    if !tree.join("TMSRV/Run/heightmap.dat").is_file() {
        return;
    }

    let sc_cfg = RunnerConfig {
        tree: tree.clone(),
        mixlist: None,
        filters: vec![
            "account_relogin_keeps_state".to_owned(),
            "combine_odin_seven_413".to_owned(),
            "combine_ehre_soul".to_owned(),
            "items_update_item_gates".to_owned(),
            "rejects_counting_rules".to_owned(),
        ],
        jobs: 2,
        verbose: false,
        list_only: false,
        sweep: false,
        known_path: None,
        failures_path: None,
    };
    let sc_ok = run_scenarios(&sc_cfg).expect("run_scenarios");
    assert!(sc_ok, "core functional scenarios should pass against Rust TmWorld");

    let sw_cfg = RunnerConfig {
        tree,
        mixlist: None,
        filters: vec!["shops".to_owned(), "quests".to_owned()],
        jobs: 2,
        verbose: false,
        list_only: false,
        sweep: true,
        known_path: Some(root.join("services/tmscenario/known_failures.txt")),
        failures_path: None,
    };
    let sw_ok = run_sweeps(&sw_cfg).expect("run_sweeps");
    assert!(sw_ok, "shops/quests sweeps should pass with zero unexpected failures");
}
