//! Unit, regression, 100-seed AoS/SoA parity, and `proptest` tests for `tmclient_vfx::skill_kinematics`.

use core::f32::consts::PI;

use std::process::Command;

use proptest::prelude::*;
use tmclient_vfx::skill_kinematics::{
    MagicArrowStepInput, MeteorStormStepInput, SkillProjectileBatchSoA, compute_meteor_volley_schedule,
    eval_magic_arrow_texture, resolve_magic_arrow_config, resolve_meteor_storm_config, step_magic_arrow,
    step_meteor_storm,
};
use tmclient_vfx::sw_swing_soa::SwSwingTrailSoA;
use tmclient_vfx::workload::{Fnv1a64, VfxWorkspaceArena, run_seed};

#[test]
fn magic_arrow_config_initializes_yaw_and_clamps_lifetime() {
    // Zero-distance start == target clamps lifetime to 1 ms (never 0) and produces finite yaw
    let zero_cfg = resolve_magic_arrow_config([5.0, 1.0, 5.0], [5.0, 1.0, 5.0], 0);
    assert_eq!(zero_cfg.life_time, 1);
    assert!(zero_cfg.initial_angle.is_finite());
    assert_eq!(zero_cfg.spawn_lightmap_and_sound, 1);

    // Extreme distance clamps lifetime to 5000 ms
    let far_cfg = resolve_magic_arrow_config([0.0, 0.0, 0.0], [500.0, 0.0, 0.0], 2);
    assert_eq!(far_cfg.life_time, 5000);
    assert_eq!(far_cfg.mesh_index, 8);

    // Types 3, 4, 5 disable ground TMShade & launch sound
    for st in 3..=5 {
        let cfg = resolve_magic_arrow_config([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], st);
        assert_eq!(cfg.spawn_lightmap_and_sound, 0);
    }
    assert_eq!(resolve_magic_arrow_config([0.0; 3], [4.0, 0.0, 0.0], 1).mesh_index, 8);
    assert_eq!(resolve_magic_arrow_config([0.0; 3], [4.0, 0.0, 0.0], 4).mesh_index, 504);
}

#[test]
fn step_magic_arrow_homing_cutoff_and_dandelion_sine_wave() {
    let base = MagicArrowStepInput {
        server_time: 1200,
        start_time: 1000,
        life_time: 1000,
        skill_type: 0,
        has_owner: 1,
        start_pos: [0.0, 1.0, 0.0],
        target_pos: [10.0, 1.0, 0.0],
        owner_xy: [20.0, 4.0],
        owner_height: 2.0,
    };
    // At progress = 0.20 (<= 0.30), arrow tracks owner ([20.0, 3.0, 4.0])
    let out_homing = step_magic_arrow(&base);
    assert_eq!(out_homing.detach_owner, 0);
    assert_eq!(out_homing.target_pos, [20.0, 3.0, 4.0]);

    // At progress = 0.50 (> 0.30), owner detaches and target freezes
    let out_detached = step_magic_arrow(&MagicArrowStepInput {
        server_time: 1500,
        skill_type: 3,
        ..base
    });
    assert_eq!(out_detached.detach_owner, 1);
    assert_eq!(out_detached.continuous_mesh_sync, 1);
    assert!((out_detached.mesh_angle - (out_detached.angle + PI)).abs() < 1e-5);
    assert_eq!(eval_magic_arrow_texture(3, 1500), 97);
    assert_eq!(eval_magic_arrow_texture(4, 1500), 200);

    // At progress >= 1.0, arrow expires; life_time == 0 safely clamps to 1
    let out_exp = step_magic_arrow(&MagicArrowStepInput {
        server_time: 2000,
        life_time: 0,
        ..base
    });
    assert_eq!(out_exp.expired, 1);
}

#[test]
fn meteor_storm_staggered_delay_cannon_fastforward_and_spiral() {
    let cfg0 = resolve_meteor_storm_config([0.0, 0.0, 0.0], [10.0, 2.0, 20.0], 0);
    assert_eq!(cfg0.start_pos, [13.0, 7.0, 17.0]);
    assert_eq!(cfg0.play_spawn_sound_160, 1);

    let cfg9 = resolve_meteor_storm_config([0.0, 0.0, 0.0], [10.0, 2.0, 20.0], 9);
    assert_eq!(cfg9.start_pos, [10.0, 2.0, 20.0]);
    assert_eq!(cfg9.life_time, 1);

    // Staggered volley schedule (normal vs bomb)
    let volley = compute_meteor_volley_schedule([50.0, 1.0, 60.0], 5000, false);
    assert_eq!(volley[0].spawn_time, 5000);
    assert_eq!(volley[3].spawn_time, 5600);
    assert_eq!(volley[4].spawn_time, 5270);
    let bomb_volley = compute_meteor_volley_schedule([50.0, 1.0, 60.0], 5000, true);
    assert_eq!(bomb_volley[4].level, 10);

    // Staggered delay: server_time < start_time waits cleanly without moving or expiring
    let wait_out = step_meteor_storm(&MeteorStormStepInput {
        server_time: 5100,
        start_time: 5400,
        life_time: 600,
        level: 4,
        ..MeteorStormStepInput::default()
    });
    assert_eq!(wait_out.waiting_delay, 1);
    assert_eq!(wait_out.expired, 0);

    // Level 2 cannon fast-forward (+0.80 when length > 33 && dest_length < 33) + parabolic arc
    let cannon_out = step_meteor_storm(&MeteorStormStepInput {
        server_time: 1050,
        start_time: 1000,
        life_time: 1000,
        prev_trail_time: 1000,
        level: 2,
        length: 40.0,
        dest_length: 10.0, // initialized to 0.0 by ctor fix!
        start_pos: [0.0, 10.0, 0.0],
        target_pos: [40.0, 10.0, 0.0],
        ..MeteorStormStepInput::default()
    });
    assert!((cannon_out.progress - 0.85).abs() < 1e-5);
    assert!(cannon_out.pos[1] > 10.0);
    assert_eq!(cannon_out.trail_billboard_count, 4);
    assert_eq!(cannon_out.trail_color, 0xFFFF_EE55);

    // Level 6 separates linear_pos (for center flares) from spiral wobble pos
    let lvl6_out = step_meteor_storm(&MeteorStormStepInput {
        server_time: 1120,
        start_time: 1000,
        life_time: 1000,
        prev_trail_time: 1110,
        level: 6,
        length: 10.0,
        start_pos: [0.0, 10.0, 0.0],
        target_pos: [10.0, 0.0, 10.0],
        ..MeteorStormStepInput::default()
    });
    assert_eq!(lvl6_out.sync_center_lights, 1);
    assert_eq!(lvl6_out.trail_billboard_count, 1);
    assert!((lvl6_out.pos[0] - lvl6_out.linear_pos[0]).abs() > 1e-4);
}

#[test]
fn hundred_seed_scalar_vs_soa_parity_is_bit_exact() {
    let mut arena_scalar = VfxWorkspaceArena::new();
    let mut arena_soa = VfxWorkspaceArena::new();
    for seed in 0..100_u32 {
        let (d_scalar, f_scalar) = run_seed(seed, &mut arena_scalar, true);
        let (d_soa, f_soa) = run_seed(seed, &mut arena_soa, false);
        assert_eq!(d_scalar, d_soa, "digest mismatch on seed {seed}");
        assert!((f_scalar - f_soa).abs() < 1e-9, "fsum mismatch on seed {seed}");
    }
}

#[test]
fn skill_projectile_batch_soa_handles_delay_active_and_impact() {
    let mut batch = SkillProjectileBatchSoA::with_capacity(3);
    batch.push([0.0, 5.0, 0.0], [10.0, 0.0, 0.0], 1500, 1000, 11.0, 104); // delayed meteor
    batch.push([0.0, 2.0, 0.0], [10.0, 2.0, 0.0], 1000, 1000, 10.0, 3); // dandelion arrow
    batch.push([0.0, 2.0, 0.0], [10.0, 2.0, 0.0], 500, 400, 10.0, 0); // already impacted
    batch.step_batch(1250);
    assert_eq!(batch.out_state, vec![0, 1, 2]);
}

#[test]
fn cli_parity_and_bench_modes_match_and_defaults_init() {
    let _ = (Fnv1a64::default(), SwSwingTrailSoA::default());
    let mut arena = VfxWorkspaceArena::default();
    assert_eq!(run_seed(0, &mut arena, true).0, run_seed(0, &mut arena, false).0);

    let bin = env!("CARGO_BIN_EXE_tmclient-vfx-cli");
    let p_scalar = Command::new(bin)
        .args(["--parity", "--mode", "scalar", "--seeds", "2", "--iters", "1", "--noop"])
        .output()
        .expect("run scalar cli");
    assert!(p_scalar.status.success());
    let p_soa = Command::new(bin)
        .args(["--mode", "soa", "--seeds", "2"])
        .output()
        .expect("run soa cli");
    assert_eq!(p_scalar.stdout, p_soa.stdout);

    let bench = Command::new(bin)
        .args(["--bench", "--scalar", "--soa", "--seeds", "2", "--iters", "2"])
        .output()
        .expect("run bench cli");
    assert!(bench.status.success());
    assert!(String::from_utf8_lossy(&bench.stdout).contains("mode=soa wall_ms="));
}

proptest! {
    #[test]
    fn prop_skill_kinematics_never_divides_by_zero_or_nans(
        server_time in any::<u32>(),
        start_time in any::<u32>(),
        life_time in 0_u32..10_000,
        level in -2_i32..12,
        sx in -500.0_f32..500.0,
        sz in -500.0_f32..500.0,
        tx in -500.0_f32..500.0,
        tz in -500.0_f32..500.0,
    ) {
        let arrow = step_magic_arrow(&MagicArrowStepInput {
            server_time,
            start_time,
            life_time,
            skill_type: level,
            has_owner: 0,
            start_pos: [sx, 2.0, sz],
            target_pos: [tx, 2.0, tz],
            owner_xy: [0.0, 0.0],
            owner_height: 0.0,
        });
        prop_assert!(arrow.angle.is_finite() && arrow.progress.is_finite());

        let meteor = step_meteor_storm(&MeteorStormStepInput {
            server_time,
            start_time,
            life_time,
            prev_trail_time: start_time,
            level,
            has_owner: 0,
            played_sound_161: 0,
            length: 25.0,
            dest_length: 0.0,
            start_pos: [sx, 12.0, sz],
            target_pos: [tx, 2.0, tz],
            owner_xy: [0.0, 0.0],
            owner_height: 0.0,
        });
        if meteor.waiting_delay == 0 && meteor.expired == 0 {
            prop_assert!(meteor.pos.iter().all(|c| c.is_finite()));
            prop_assert!(meteor.angle.is_finite());
        }
    }
}
