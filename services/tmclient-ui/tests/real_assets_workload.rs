//! Real WYD Global client asset integration test for `tmclient-ui` with automatic
//! `data/global` `tools/global_client_data.py` fallback for clean GitHub Actions CI runners.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use tmclient_ui::workload::{Wave6Assets, Wave6Rig, run_seed};

fn ensure_client_layer() -> PathBuf {
    static LAYER: OnceLock<PathBuf> = OnceLock::new();
    LAYER
        .get_or_init(|| {
            let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .parent()
                .and_then(Path::parent)
                .expect("repo root");

            if env::var_os("DERUST_FORCE_CI_ASSETS").is_none() {
                for candidate in [
                    repo_root.join("build/migration-wave6/client-layer"),
                    repo_root.join("build/migration-wave5/client-layer"),
                    repo_root.join("build/local-test/client"),
                ] {
                    if candidate.join("ItemList.bin").is_file()
                        && candidate.join("SkillData.bin").is_file()
                        && candidate.join("UI/strdef.bin").is_file()
                        && candidate.join("Env/AttributeMap.dat").is_file()
                    {
                        return candidate;
                    }
                }
            }

            let out_dir = env::temp_dir().join("derust-tmclient-ui-ci-layer");
            if !out_dir.join("ItemList.bin").is_file() {
                let _ = fs::create_dir_all(&out_dir);
                let script = repo_root.join("tools/global_client_data.py");
                let global_dir = repo_root.join("data/global");
                let status = Command::new("python3")
                    .current_dir(repo_root)
                    .env("PYTHONUTF8", "1")
                    .arg(&script)
                    .arg("build")
                    .arg(&global_dir)
                    .arg(&out_dir)
                    .arg("--status-url")
                    .arg("http://127.0.0.1/serv00.htm")
                    .arg("--ip")
                    .arg("127.0.0.1")
                    .status()
                    .expect("failed to invoke tools/global_client_data.py");
                assert!(status.success(), "global_client_data.py failed");
            }
            out_dir
        })
        .clone()
}

#[test]
fn real_wyd_assets_scalar_and_soa_match_identically_in_both_modes() {
    let layer = ensure_client_layer();
    let assets = Wave6Assets::load(&layer).expect("load real WYD Global client assets");
    assert!(!assets.valid_weapons.is_empty());

    let mut rig_scalar = Wave6Rig::new();
    let mut rig_soa = Wave6Rig::new();

    for compat in [true, false] {
        for seed in 0..16_u32 {
            let (d_scalar, f_scalar) = run_seed(seed, &mut rig_scalar, &assets, true, compat);
            let (d_soa, f_soa) = run_seed(seed, &mut rig_soa, &assets, false, compat);
            assert_eq!(
                d_scalar, d_soa,
                "seed {seed} compat={compat} scalar vs SoA digest mismatch"
            );
            assert!(
                (f_scalar - f_soa).abs() <= 1e-12,
                "seed {seed} compat={compat} scalar vs SoA fsum mismatch"
            );
        }
    }
}
