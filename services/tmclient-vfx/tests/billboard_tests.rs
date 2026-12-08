//! Unit, saturating-ARGB regression, and `proptest` property tests for `tmclient_vfx::billboard_soa`.

use proptest::prelude::*;
use tmclient_vfx::billboard_soa::{
    BillboardBatchSoA, BillboardStepInput, LEGACY_PI, clamp_u8_from_f32, eval_billboard_fade_diffuse, pack_argb,
    pack_argb_f32, step_billboard_single,
};

#[test]
fn regression_sin_legacy_pi_negative_tail_does_not_wrap_to_255() {
    // 3.1415927_f32 > PI, so sin(1.0 * LEGACY_PI) is -8.742278e-8 (< 0)!
    assert!((1.0_f32 * LEGACY_PI).sin() < 0.0);
    let c1 = eval_billboard_fade_diffuse(1, 1.0, 0.7, 2000, 0, [255, 255, 255, 255], 0xFFFF_FFFF);
    assert_eq!(c1, 0x0000_0000);
    let c3 = eval_billboard_fade_diffuse(3, 1.0, 0.7, 2000, 0, [255, 200, 100, 50], 0xFFFF_FFFF);
    assert_eq!(c3, pack_argb(0, 200, 100, 50));
}

#[test]
fn saturating_channel_clamp_handles_nan_inf_and_overflow() {
    assert_eq!(clamp_u8_from_f32(f32::NAN), 0);
    assert_eq!(clamp_u8_from_f32(f32::NEG_INFINITY), 0);
    assert_eq!(clamp_u8_from_f32(f32::INFINITY), 255);
    assert_eq!(pack_argb_f32(512.0, -40.0, 128.6, 255.9), 0xFF00_80FF);
}

#[test]
fn all_fade_modes_and_animation_overrides_behave_deterministically() {
    // Fade mode 2 (pulse) with extreme base_alpha > 1.0 still saturates cleanly to <= 255
    let c2 = eval_billboard_fade_diffuse(2, 0.5, 1.5, 1750, 37, [255, 255, 255, 255], 0);
    assert_eq!(c2, 0xFFFF_FFFF);

    // Fade mode 4 ramp-in (< 0.30) and ramp-out (>= 0.30000001)
    let c4_peak = eval_billboard_fade_diffuse(4, 0.30, 0.7, 1000, 0, [255, 10, 20, 30], 0);
    assert!((c4_peak >> 24) >= 250);
    let c4_end = eval_billboard_fade_diffuse(4, 1.0, 0.7, 1000, 0, [255, 10, 20, 30], 0);
    assert!((c4_end >> 24) <= 1);

    // AnimationType 2 -> 1 transition when (server_time % 4000) / 4000 >= 0.99
    let inp_anim2 = BillboardStepInput {
        server_time: 3980,
        create_time: 1000,
        life_time: 5000,
        look_cam: 1,
        animation_type: 2,
        scale: [1.0, 1.0, 1.0],
        ..BillboardStepInput::default()
    };
    let out_anim2 = step_billboard_single(&inp_anim2);
    assert_eq!(out_anim2.animation_type, 1);

    let inp_anim1 = BillboardStepInput {
        animation_type: 1,
        server_time: 1500,
        ..inp_anim2
    };
    let out_anim1 = step_billboard_single(&inp_anim1);
    assert!(out_anim1.effective_scale[0] > 1.0);
}

#[test]
fn all_17_particle_trajectories_and_expiry_guards() {
    // create_time == 0 initializes to server_time
    let base = BillboardStepInput {
        server_time: 2000,
        create_time: 0,
        life_time: 1000,
        cycle_count: 8,
        cycle_time: 80,
        stick_ground: 1,
        has_owner: 1,
        rgba: [255, 200, 150, 100],
        pos: [1.0, 2.0, 3.0],
        start_pos: [1.0, 2.0, 3.0],
        dir: [0.0, 1.0, 0.0],
        owner_target_pos: [11.0, 12.0, 13.0],
        scale: [2.0, 4.0, 2.0],
        scale_vel: [0.001, 0.001, 0.001],
        particle_h: 1.5,
        particle_v: 2.5,
        circle_speed: 6.0,
        ..BillboardStepInput::default()
    };
    let out0 = step_billboard_single(&base);
    assert_eq!(out0.create_time, 2000);
    assert_eq!(out0.expired, 0);

    for ptype in 0..=17 {
        for server_time in [2100_u32, 2500_u32] {
            let inp = BillboardStepInput {
                create_time: 2000,
                server_time,
                particle_type: ptype,
                ..base
            };
            let out = step_billboard_single(&inp);
            assert_eq!(out.expired, 0);
            assert!(out.pos.iter().all(|c| c.is_finite()), "ptype={ptype}");
            assert!((out.translated_y - (out.pos[1] + out.effective_scale[1] * 0.5)).abs() < 1e-5);
        }
    }

    // server_time < create_time forces immediate expiry
    let wrapped = BillboardStepInput {
        create_time: 3000,
        server_time: 2500,
        ..base
    };
    assert_eq!(step_billboard_single(&wrapped).expired, 1);
}

#[test]
fn billboard_batch_soa_integrates_gravity_and_expires_cleanly() {
    let mut batch = BillboardBatchSoA::with_capacity(4);
    batch.push(
        [0.0, 10.0, 0.0],
        [1.0, 0.0, -1.0],
        -10.0,
        1000,
        500,
        1,
        0.7,
        0xFFFF_8040,
    );
    batch.push([0.0, 5.0, 0.0], [0.0, 2.0, 0.0], 0.0, 1000, 200, 3, 0.7, 0xFF10_2030);

    batch.step_batch(1250, 0.1);
    assert_eq!(batch.alive_out[0], 1);
    assert_eq!(batch.alive_out[1], 0);
    assert_eq!(batch.diffuse_out[1], 0);
    assert!((batch.pos_y[0] - 9.9).abs() < 1e-5);

    batch.clear();
    assert!(batch.pos_x.is_empty());
}

proptest! {
    #[test]
    fn prop_billboard_single_never_overflows_or_produces_nan_color(
        server_time in any::<u32>(),
        create_time in any::<u32>(),
        life_time in 0_u32..20_000,
        fade_mode in -2_i32..7,
        particle_type in -1_i32..20,
        animation_type in 0_i32..5,
        look_cam in 0_i32..2,
        cycle_time in -10_i32..200,
        cycle_count in -5_i32..16,
        base_alpha in -2.0_f32..3.0,
        a in 0_u32..500,
        r in 0_u32..500,
        g in 0_u32..500,
        b in 0_u32..500,
    ) {
        let inp = BillboardStepInput {
            server_time,
            create_time,
            life_time,
            phase_mod_100: server_time % 100,
            prev_progress: 0.25,
            base_alpha,
            cycle_count,
            cycle_time,
            fade_mode,
            particle_type,
            animation_type,
            look_cam,
            stick_ground: 1,
            has_owner: 1,
            rgba: [a, r, g, b],
            current_diffuse: 0xFFFF_FFFF,
            pos: [10.0, 5.0, 10.0],
            start_pos: [10.0, 5.0, 10.0],
            dir: [1.0, 0.0, 0.0],
            owner_target_pos: [20.0, 8.0, 20.0],
            scale: [1.0, 1.0, 1.0],
            scale_vel: [0.001, 0.001, 0.001],
            particle_h: 1.0,
            particle_v: 2.0,
            circle_speed: 6.0,
            rot_axis_angle: 0.0,
        };
        let out = step_billboard_single(&inp);
        if out.expired == 0 {
            prop_assert!(out.rgba.iter().all(|&c| c <= 255));
            prop_assert!(out.pos.iter().all(|c| c.is_finite()));
            prop_assert!(out.cycle_index >= 0);
        }
    }
}
