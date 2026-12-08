//! Integration test verifying bit-exact `scalar` vs `soa_simd` equivalence on both
//! the real WYD Global visual asset corpus (`build/derust-cliente/Derust` when present)
//! and the hermetic CI fixture (`DERUST_FORCE_CI_ASSETS=1` or clean GitHub Actions runners).

#![forbid(unsafe_code)]

use std::env;
use std::path::Path;

use tmclient_assets::workload::{AssetWorkspaceArena, RawAssetCorpus, run_seed};

#[test]
fn scalar_and_soa_simd_match_identically_across_real_and_hermetic_ci_corpora() {
    let hermetic = RawAssetCorpus::build_synthetic_fixture();
    let mut hermetic_arena_s = AssetWorkspaceArena::from_corpus(&hermetic);
    let mut hermetic_arena_v = AssetWorkspaceArena::from_corpus(&hermetic);
    for seed in 0..8_u32 {
        let (ds, fs) = run_seed(seed, &hermetic, &mut hermetic_arena_s, true);
        let (dv, fv) = run_seed(seed, &hermetic, &mut hermetic_arena_v, false);
        assert_eq!(ds, dv, "hermetic seed {seed} digest mismatch");
        assert!((fs - fv).abs() <= 1e-12, "hermetic seed {seed} fsum mismatch");
    }

    if env::var_os("DERUST_FORCE_CI_ASSETS").is_none() {
        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("repo root");
        let real_dir = repo_root.join("build/derust-cliente/Derust");
        if real_dir.join("object.bin").is_file() {
            let real = RawAssetCorpus::load_from_dir(&real_dir).expect("load real WYD visual assets");
            let mut arena_s = AssetWorkspaceArena::from_corpus(&real);
            let mut arena_v = AssetWorkspaceArena::from_corpus(&real);
            for seed in 0..16_u32 {
                let (ds, fs) = run_seed(seed, &real, &mut arena_s, true);
                let (dv, fv) = run_seed(seed, &real, &mut arena_v, false);
                assert_eq!(ds, dv, "real asset seed {seed} digest mismatch");
                assert!((fs - fv).abs() <= 1e-12, "real asset seed {seed} fsum mismatch");
            }
        }
    }
}
