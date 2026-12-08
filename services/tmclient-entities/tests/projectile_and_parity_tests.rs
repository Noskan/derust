//! Unit, latent-bug regression, `proptest`, and 100-seed A/B parity tests for
//! `projectile_soa` and `workload`.

use core::f32::consts::{FRAC_PI_2, PI};

use proptest::prelude::*;
use tmclient_entities::projectile_soa::{
    ArrowStepInput, ProjectileBatchSoA, arrow_type151_effect_color, compute_arrow_lifetime_ms, parabolic_arc_offset,
    steer_homing_target, step_arrow,
};
use tmclient_entities::workload::{
    EntityWorkspaceArena, Fnv1a64, build_synthetic_anisound_bytes, load_or_build_anisound_corpus, run_seed,
};

#[test]
fn cli_binary_parity_and_bench_modes_execute_cleanly() {
    let bin = env!("CARGO_BIN_EXE_tmclient-entities-cli");
    let tmp = std::env::temp_dir().join("tmclient_entities_test_anisound.txt");
    let raw = build_synthetic_anisound_bytes();
    std::fs::write(&tmp, &raw).unwrap();
    let loaded = load_or_build_anisound_corpus(Some(&tmp));
    assert_eq!(loaded.len(), raw.len());
    assert_eq!(Fnv1a64::default().h, Fnv1a64::new().h);

    let out_scalar = std::process::Command::new(bin)
        .args(["--mode", "scalar", "--seeds", "4", "--anisound"])
        .arg(&tmp)
        .output()
        .unwrap();
    assert!(out_scalar.status.success());
    let s_txt = String::from_utf8_lossy(&out_scalar.stdout);
    assert!(s_txt.contains("mode=scalar master="));

    let out_bench = std::process::Command::new(bin)
        .args(["--mode", "soa", "--seeds", "4", "--iters", "2", "--bench"])
        .output()
        .unwrap();
    assert!(out_bench.status.success());
    let b_txt = String::from_utf8_lossy(&out_bench.stdout);
    assert!(b_txt.contains("mode=soa seeds=4 iters=2"));
    let _ = std::fs::remove_file(&tmp);
}

#[test]
fn latent_bug_type151_level_multiple_of_three_does_not_underflow_index() {
    // Regression for TMArrow.cpp:53: `dwColor[(nLevel % 3) - 1]` -> -1 when nLevel == 3!
    assert_eq!(arrow_type151_effect_color(0), None);
    assert_eq!(arrow_type151_effect_color(-2), None);
    assert_eq!(arrow_type151_effect_color(1), Some(0x0088_5522));
    assert_eq!(arrow_type151_effect_color(2), Some(0x0000_AA00));
    assert_eq!(arrow_type151_effect_color(3), Some(0x00AA_00FF));
    assert_eq!(arrow_type151_effect_color(6), Some(0x00AA_00FF));
}

#[test]
fn ballistic_parabolic_wave_spiral_and_homing_kinematics() {
    // Parabolic arc peaks at arc_height when t = 0.5 and lands cleanly at t = 1.0
    assert_eq!(parabolic_arc_offset(0.0, 4.0), 0.0);
    assert!((parabolic_arc_offset(0.5, 4.0) - 4.0).abs() < 1e-6);
    assert_eq!(parabolic_arc_offset(1.0, 4.0), 0.0);

    // Homing steering clamps step distance and snaps on arrival
    let steered = steer_homing_target([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 2.5);
    assert!((steered[0] - 1.5).abs() < 1e-5 && (steered[1] - 2.0).abs() < 1e-5);
    assert_eq!(
        steer_homing_target([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], 2.5),
        [1.0, 0.0, 0.0]
    );

    // Standard arrow midpoint + beam tail + yaw/pitch
    let mid = step_arrow(&ArrowStepInput {
        start_pos: [0.0, 2.0, 0.0],
        target_pos: [0.0, 2.0, 10.0],
        arc_height: 1.5,
        start_time_ms: 1000,
        server_time_ms: 1250,
        lifetime_ms: 500,
        proj_type: 151,
        level: 2,
    });
    assert_eq!((mid.arrived, mid.beam_active, mid.is_spiral_mode), (0, 1, 0));
    assert!((mid.yaw_angle - FRAC_PI_2).abs() < 1e-5);
    assert!((mid.current_pos[2] - 5.0).abs() < 1e-5);
    assert!((mid.current_pos[1] - 3.5).abs() < 1e-5);
    assert_eq!(mid.trail_color_argb, 0xFF00_AA00);

    // Type 152 level 2 vertical sine wave + Type 153 spinning yaw
    let wave = step_arrow(&ArrowStepInput {
        start_pos: [0.0, 1.0, 0.0],
        target_pos: [10.0, 1.0, 0.0],
        arc_height: 0.0,
        start_time_ms: 0,
        server_time_ms: 125,
        lifetime_ms: 1000,
        proj_type: 152,
        level: 2,
    });
    assert!((wave.current_pos[1] - 1.1).abs() < 1e-5);
    assert_eq!(wave.effect_tex_index, 102);

    let spin = step_arrow(&ArrowStepInput {
        start_time_ms: 0,
        server_time_ms: 150,
        lifetime_ms: 1000,
        proj_type: 153,
        ..ArrowStepInput::default()
    });
    assert!((spin.yaw_angle - PI).abs() < 1e-5);

    // Triple-spiral orbital types 10002 & 10003 (arrive strictly when progress > 1.0)
    let sp_at_one = step_arrow(&ArrowStepInput {
        start_time_ms: 0,
        server_time_ms: 1000,
        lifetime_ms: 1000,
        proj_type: 10002,
        ..ArrowStepInput::default()
    });
    assert_eq!((sp_at_one.is_spiral_mode, sp_at_one.arrived), (1, 0));
    let sp_after = step_arrow(&ArrowStepInput {
        start_time_ms: 0,
        server_time_ms: 1001,
        lifetime_ms: 1000,
        proj_type: 10003,
        ..ArrowStepInput::default()
    });
    assert_eq!((sp_after.is_spiral_mode, sp_after.arrived), (1, 1));
}

#[test]
fn soa_batch_matches_scalar_and_passes_100_seed_ab_parity() {
    let inputs = [
        ArrowStepInput {
            start_pos: [1.0, 2.0, 3.0],
            target_pos: [9.0, 4.0, 7.0],
            arc_height: 0.5,
            start_time_ms: 100,
            server_time_ms: 250,
            lifetime_ms: 400,
            proj_type: 151,
            level: 1,
        },
        ArrowStepInput {
            start_pos: [5.0, 1.0, 5.0],
            target_pos: [5.0, 1.0, 5.0],
            arc_height: 0.0,
            start_time_ms: 100,
            server_time_ms: 250,
            lifetime_ms: 800,
            proj_type: 10003,
            level: 0,
        },
    ];
    let mut batch = ProjectileBatchSoA::with_capacity(2);
    for inp in &inputs {
        batch.push(inp);
    }
    assert_eq!(batch.len(), 2);
    assert!(!batch.is_empty());
    assert_eq!(batch.step_all(250), 2);
    for (inp, soa_out) in inputs.iter().zip(batch.outputs.iter()) {
        assert_eq!(*soa_out, step_arrow(inp));
    }

    let raw = build_synthetic_anisound_bytes();
    let mut arena = EntityWorkspaceArena::from_anisound_bytes(&raw);
    for seed in 0..100_u32 {
        let (d_scalar, f_scalar) = run_seed(seed, &raw, &mut arena, true);
        let (d_soa, f_soa) = run_seed(seed, &raw, &mut arena, false);
        assert_eq!(d_scalar, d_soa, "digest mismatch at seed {seed}");
        assert!((f_scalar - f_soa).abs() <= 1e-9, "fsum mismatch at seed {seed}");
    }
}

proptest! {
    #[test]
    fn prop_arrow_stepper_and_lifetime_stay_bounded_and_finite(
        sx in -5000.0_f32..5000.0,
        sy in -500.0_f32..500.0,
        sz in -5000.0_f32..5000.0,
        dx in -200.0_f32..200.0,
        dy in -50.0_f32..50.0,
        dz in -200.0_f32..200.0,
        arc in -10.0_f32..25.0,
        start_ms in 0_u32..1_000_000,
        now_ms in 0_u32..1_005_000,
        life_ms in 0_u32..10_000,
        proj_type in prop::sample::select(vec![104, 105, 151, 152, 153, 10000, 10001, 10002, 10003]),
        level in -2_i32..12,
    ) {
        let lt = compute_arrow_lifetime_ms(dx, dy, dz, proj_type, level);
        prop_assert!((1..=5000).contains(&lt));

        let out = step_arrow(&ArrowStepInput {
            start_pos: [sx, sy, sz],
            target_pos: [sx + dx, sy + dy, sz + dz],
            arc_height: arc,
            start_time_ms: start_ms,
            server_time_ms: now_ms,
            lifetime_ms: life_ms,
            proj_type,
            level,
        });
        prop_assert!((0.0..=1.0).contains(&out.progress));
        prop_assert!(out.current_pos.iter().all(|v| v.is_finite()));
        prop_assert!(out.yaw_angle.is_finite() && out.pitch_angle.is_finite());
    }
}
