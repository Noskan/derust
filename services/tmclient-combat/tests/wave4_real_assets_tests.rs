//! Real WYD Global asset integration & CLI tests for Wave 4 (`tmclient-wave4-cli`).

#![forbid(unsafe_code)]

use std::path::Path;
use std::process::Command;

use tmclient_combat::workload::{FnvHash, Wave4Assets, Wave4Rig, run_seed};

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
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let candidate = manifest.join("../../build/derust-cliente/Derust");
    let resolved = candidate.as_path();
    assert!(resolved.exists(), "client layer missing at {}", resolved.display());

    let trn_tmp = Path::new("/tmp/wave4_trn_test");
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
