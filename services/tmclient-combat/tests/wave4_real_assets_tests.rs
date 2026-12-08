//! Real WYD Global asset integration & CLI tests for Wave 4 (`tmclient-wave4-cli`).

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tmclient_combat::workload::{FnvHash, MAP_FILES, Wave4Assets, Wave4Rig, run_seed};

fn ensure_wave4_client_layer(repo_root: &Path) -> PathBuf {
    let local_client = repo_root.join("build/derust-cliente/Derust");
    if std::env::var_os("DERUST_FORCE_CI_ASSETS").is_none() && local_client.join("ItemList.bin").exists() {
        return local_client;
    }
    let tmp_layer = std::env::temp_dir().join("derust_wave4_ci_layer");
    if !tmp_layer.join("ItemList.bin").exists() {
        let status = Command::new("python3")
            .current_dir(repo_root)
            .env("PYTHONUTF8", "1")
            .args([
                "tools/global_client_data.py",
                "build",
                "data/global",
                tmp_layer.to_str().expect("utf8 tmp_layer"),
                "--status-url",
                "http://127.0.0.1/serv00.htm",
                "--ip",
                "127.0.0.1",
            ])
            .status()
            .expect("spawn python3 tools/global_client_data.py");
        assert!(status.success(), "global_client_data.py build failed");
    }
    let src_env = repo_root.join("data/global/Env");
    let dst_env = tmp_layer.join("Env");
    fs::create_dir_all(&dst_env).expect("mkdir dst_env");
    for mf in MAP_FILES {
        let dst = dst_env.join(mf);
        if !dst.exists() {
            fs::copy(src_env.join(mf), dst).expect("copy .trn from data/global/Env");
        }
    }
    tmp_layer
}

#[test]
fn real_wyd_assets_wave4_soa_and_scalar_execution() {
    let mut fh = FnvHash::default();
    fh.u8(1);
    fh.i16(-2);
    fh.u16(3);
    fh.i32(-4);
    fh.u32(5);
    fh.cstr(b"abc\0def");
    fh.str_bytes(b"xyz");
    assert_ne!(fh.h, 0);
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root");
    let resolved_buf = ensure_wave4_client_layer(repo_root);
    let resolved = resolved_buf.as_path();

    let trn_tmp_buf = std::env::temp_dir().join("wave4_trn_test");
    let trn_tmp = trn_tmp_buf.as_path();
    let mut assets = Wave4Assets::load(resolved, trn_tmp).expect("load Wave4Assets");
    let mut rig_soa = Wave4Rig::default();
    let mut rig_scl = Wave4Rig::default();

    for seed in 0..24u32 {
        let (d_soa, f_soa) = run_seed(seed, &mut rig_soa, &mut assets, trn_tmp, false, true);
        let (d_scl, f_scl) = run_seed(seed, &mut rig_scl, &mut assets, trn_tmp, true, true);
        assert_eq!(d_soa, d_scl, "seed {seed} integer FNV-1a digest mismatch SoA vs Scalar");
        assert!(
            (f_soa - f_scl).abs() < 5e-3,
            "seed {seed} fsum drift too large: {f_soa} vs {f_scl}"
        );
    }

    // Also run production bug-fix mode (`legacy_compat = false`) across 8 seeds
    for seed in 0..8u32 {
        let _ = run_seed(seed, &mut rig_soa, &mut assets, trn_tmp, false, false);
        let _ = run_seed(seed, &mut rig_scl, &mut assets, trn_tmp, true, false);
    }

    let bin = env!("CARGO_BIN_EXE_tmclient-wave4-cli");
    let bad_args = Command::new(bin).output().expect("spawn cli no-args");
    assert_eq!(bad_args.status.code(), Some(2));

    let bad_mode = Command::new(bin)
        .args([resolved.to_str().unwrap(), "--unknown", "1"])
        .output()
        .expect("spawn cli bad-mode");
    assert_eq!(bad_mode.status.code(), Some(2));

    let parity_out = Command::new(bin)
        .args([resolved.to_str().unwrap(), "--parity", "3", "--legacy-compat"])
        .output()
        .expect("spawn cli parity");
    assert!(parity_out.status.success());
    let stdout = String::from_utf8_lossy(&parity_out.stdout);
    assert!(stdout.contains("master="));

    let bench_out = Command::new(bin)
        .args([resolved.to_str().unwrap(), "--bench", "2", "--scalar"])
        .output()
        .expect("spawn cli bench");
    assert!(bench_out.status.success());
    assert!(String::from_utf8_lossy(&bench_out.stdout).contains("wall_ms="));
}
