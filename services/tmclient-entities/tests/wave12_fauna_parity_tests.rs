//! Unit, latent-bug regression, `proptest`, and 100-seed Wave 12 `scalar` vs `soa`
//! parity tests for `fauna_soa`, `fauna_batch`, and `workload_wave12`.

use proptest::prelude::*;
use tmclient_entities::fauna_soa::{
    ButterflyStepInput, CannonStepInput, FaunaBatchSoA, FishStepInput, build_shade_indices, compute_dust_burst_offset,
    compute_leaf_alpha, compute_shade_counts, compute_shade_fade_color, compute_shade_grid_origin,
    init_butterfly_amplitudes, project_shade_vertex_uv, resolve_shade_mask_height, step_bike_rail, step_butterfly,
    step_cannon_recoil, step_drop_heights, step_fish, step_flail_noop, step_float_buoyancy,
};
use tmclient_entities::workload::run_wave12_seed;

#[test]
fn latent_bug_tmshade_exact_counts_indices_fade_and_128x128_mask_bounds() {
    // Regression for TMShade.cpp:19-21 24x RDLVERTEX / 2x u16 heap over-allocation
    assert_eq!(compute_shade_counts(-4), (2, 9, 24));
    assert_eq!(compute_shade_counts(4), (4, 25, 96));
    assert_eq!(compute_shade_counts(999), (64, 4225, 24_576));

    let mut short_buf = [0_u16; 10];
    assert_eq!(build_shade_indices(2, &mut short_buf), 0);
    let mut idx_buf = [0_u16; 24];
    assert_eq!(build_shade_indices(2, &mut idx_buf), 24);
    assert_eq!(&idx_buf[..6], &[0, 3, 1, 3, 4, 1]);

    // Grid origin negative/positive snapping and UV projection
    let (nx_neg, ny_pos) = compute_shade_grid_origin(-3.9, 7.9, 2);
    assert!(nx_neg <= -2 && ny_pos >= 2);
    let (tu, tv) = project_shade_vertex_uv(10.0, 20.0, 10.0, 20.0, 4, 0.0);
    assert!((tu + 0.5).abs() < 1e-6 && (tv + 0.5).abs() < 1e-6);

    // Regression for TMShade.cpp:127-142 2D mask OOB at edges 0 and 127
    let mut mask = vec![15_u8; 128 * 128];
    mask[1] = 4; // (x=1, y=0) neighbor < 10
    assert_eq!(resolve_shade_mask_height(&mask, -1, 0), None);
    assert_eq!(resolve_shade_mask_height(&mask, 0, 128), None);
    assert_eq!(resolve_shade_mask_height(&mask, 0, 0), Some(4));
    assert_eq!(resolve_shade_mask_height(&mask, 127, 127), Some(15));

    // Lifetime 0 dungeon vs field & active sin/cos fade
    assert_eq!(
        compute_shade_fade_color(0, 0, [255; 4], true, false, 3, true),
        (false, 0xA0A0_A0A0)
    );
    assert_eq!(
        compute_shade_fade_color(0, 0, [255; 4], true, false, 0, true),
        (false, 0xFFFF_FFFF)
    );
    let (exp, col) = compute_shade_fade_color(2500, 2000, [200, 100, 50, 25], false, true, 0, false);
    assert!(exp);
    assert_eq!(col & 0x00FF_FFFF, (100 << 16) | (50 << 8) | 25);
}

#[test]
fn ambient_fauna_butterfly_fish_leaf_float_drop_dust_cannon_bike_and_flail() {
    // Regression for TMButterFly.cpp:51-52 overwritten m_fParticleH / uninitialized m_fParticleV
    let (spd, ph, pv) = init_butterfly_amplitudes(50);
    assert!((spd - 6.0).abs() < 1e-5 && (ph - 28.0).abs() < 1e-5 && (pv - 2.7).abs() < 1e-5);

    for motion in 0..=3 {
        for owner in [0_u8, 1_u8] {
            let out = step_butterfly(&ButterflyStepInput {
                server_time_ms: 21_400,
                start_time_ms: 20_000,
                motion_type: motion,
                circle_speed: 2.0,
                particle_h: 8.0,
                particle_v: 0.6,
                anchor_xyz: [100.0, 3.0, 200.0],
                has_owner: owner,
                flip_dir_type3: 1,
                reserved: [0; 2],
            });
            assert!(out.pos_x.is_finite() && out.height.is_finite() && out.pos_y.is_finite());
        }
    }

    for motion in 0..=2 {
        let f = step_fish(&FishStepInput {
            server_time_ms: 15_000,
            start_time_ms: 10_000,
            phase_seed: 37,
            motion_type: motion,
            scale: 1.2,
            circle_speed: 1.1,
            particle_h: 4.5,
            start_xyz: [500.0, 0.5, 600.0],
            mesh0: 1,
            reserved: 0,
        });
        assert!(f.pos_x.is_finite() && f.pos_y.is_finite() && f.angle_rad.is_finite());
    }

    // TMLeaf alpha fade, TMFloat buoyancy, TMDrop splash mask, TMDust burst, TMCannon, TMBike, TMFlail
    assert_eq!(compute_leaf_alpha(950.0), None);
    assert_eq!(compute_leaf_alpha(300.0), Some(1.0));
    assert!((compute_leaf_alpha(592.0).unwrap() - 0.5).abs() < 1e-5);

    assert_eq!(step_float_buoyancy(3, 2.0, 0.0), (2.3, 2.2));
    let (b0, b1) = step_float_buoyancy(5, 2.0, 0.0);
    assert!((b0 - 2.36).abs() < 1e-5 && (b1 - 2.26).abs() < 1e-5);
    assert_eq!(step_float_buoyancy(3, -150.0, 1.5), (1.5, 1.4));

    let mut drops = [0.0_f32, 5.0, -0.1, 2.0, 1.0, 0.0, 4.0, 3.0, 2.0, 1.0];
    let speeds = [0.24_f32; 10];
    let mask = step_drop_heights(&mut drops, &speeds, 100);
    assert_eq!(mask, (1 << 0) | (1 << 2) | (1 << 5));
    assert!(drops[1] < 5.0);

    assert_eq!(compute_dust_burst_offset(2, 1, 3), (2500, [0.7, 0.5]));
    assert_eq!(compute_dust_burst_offset(0, 0, 3), (10000, [0.0, 0.0]));

    let cannon = step_cannon_recoil(&CannonStepInput {
        server_time_ms: 6_250,
        last_fire_time_ms: 200,
        obj_type: 1607,
        base_pos_xy: [100.0, 200.0],
        cur_pos_xy: [100.0, 200.0],
        sin_f: 0.0,
        cos_f: 1.0,
        fire_flag: 1,
        auto_fire: 1,
        castle_war2: 1,
        reserved: 0,
    });
    assert_eq!((cannon.should_fire, cannon.clear_fire_flag), (1, 1));
    assert!((cannon.cannon_len - 1.2).abs() < 1e-6);

    let (bike_y, snd) = step_bike_rail(15_000, 0.0, [10.0, 20.0], [10.0, 20.0]);
    assert!((bike_y[1] - 17.0).abs() < 1e-4 && snd);
    let (bike_x, _) = step_bike_rail(5_000, 1.57, [10.0, 20.0], [10.0, 20.0]);
    assert!((bike_x[0] - 13.0).abs() < 1e-4);
    assert_eq!(step_flail_noop(12_345), 1);
}

#[test]
fn wave12_100_seed_scalar_vs_soa_and_cli_parity() {
    let mut soa = FaunaBatchSoA::with_capacity(96);
    for seed in 0..100_u32 {
        let (d_scalar, f_scalar) = run_wave12_seed(seed, &mut soa, true);
        let (d_soa, f_soa) = run_wave12_seed(seed, &mut soa, false);
        assert_eq!(d_scalar, d_soa, "Wave 12 digest mismatch at seed {seed}");
        assert!((f_scalar - f_soa).abs() <= 1e-6, "Wave 12 fsum mismatch at seed {seed}");
    }

    let bin = env!("CARGO_BIN_EXE_tmclient-entities-cli");
    let out = std::process::Command::new(bin)
        .args(["--wave12", "--mode", "soa", "--seeds", "4"])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("mode=soa master="));
}

proptest! {
    #[test]
    fn prop_shade_butterfly_and_fish_stay_finite_and_bounded(
        grid in -20_i32..120,
        now_ms in 0_u32..5_000_000,
        start_ms in 0_u32..5_000_000,
        rand_val in -500_i32..500,
        motion in 0_i32..4,
    ) {
        let (g, v_cnt, i_cnt) = compute_shade_counts(grid);
        prop_assert!((2..=64).contains(&g));
        prop_assert_eq!(v_cnt, (g + 1) * (g + 1));
        prop_assert_eq!(i_cnt, 6 * g * g);

        let (spd, ph, pv) = init_butterfly_amplitudes(rand_val);
        let b_out = step_butterfly(&ButterflyStepInput {
            server_time_ms: now_ms,
            start_time_ms: start_ms,
            motion_type: motion,
            circle_speed: spd,
            particle_h: ph,
            particle_v: pv,
            anchor_xyz: [1000.0, 5.0, 1000.0],
            has_owner: 1,
            flip_dir_type3: 0,
            reserved: [0; 2],
        });
        prop_assert!(b_out.pos_x.is_finite() && b_out.height.is_finite() && b_out.pos_y.is_finite());

        let f_out = step_fish(&FishStepInput {
            server_time_ms: now_ms,
            start_time_ms: start_ms,
            phase_seed: rand_val.rem_euclid(100) as u32,
            motion_type: motion % 3,
            scale: 1.0,
            circle_speed: 1.0,
            particle_h: 4.0,
            start_xyz: [500.0, 1.0, 500.0],
            mesh0: 0,
            reserved: 0,
        });
        prop_assert!(f_out.pos_x.is_finite() && f_out.pos_y.is_finite() && f_out.angle_rad.is_finite());
    }
}
