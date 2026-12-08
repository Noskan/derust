//! Unit, latent-bug regression, and `proptest` property tests for `tmclient_vfx::sw_swing_soa`.

use core::f32::consts::PI;

use proptest::prelude::*;
use tmclient_vfx::d3d_math::{mat4_from_quat, mat4_identity, quat_from_mat4, quat_slerp};
use tmclient_vfx::sw_swing_soa::{
    FVF_322_RDLVERTEX, Fvf322Vertex, SW_SWING_HISTORY_LEN, SW_SWING_VERTEX_COUNT, SwSwingStepInput, SwSwingStepOutput,
    SwSwingTrailSoA, compute_sforce_fade_term, init_sw_swing_strip_vertices, resolve_sw_mix_color,
    resolve_swing_weapon_scale, step_sw_swing_ribbon,
};

#[test]
fn fvf_322_vertex_and_output_abi_sizes() {
    assert_eq!(FVF_322_RDLVERTEX, 322);
    assert_eq!(core::mem::size_of::<Fvf322Vertex>(), 24);
    assert_eq!(core::mem::size_of::<SwSwingStepOutput>(), 12);
}

#[test]
fn init_strip_vertices_matches_constructor_uv_and_grayscale_ramp() {
    let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
    init_sw_swing_strip_vertices(&mut strip);
    assert!((strip[0].tu - 1.0).abs() < 1e-6);
    assert!((strip[0].tv - 1.0).abs() < 1e-6);
    assert!((strip[1].tv - 0.0).abs() < 1e-6);
    assert_eq!(strip[0].diffuse, 0);
    assert!((strip[30].tu - 0.5).abs() < 1e-6);
    assert_eq!(strip[30].diffuse, 0x007F_7F7F);
}

#[test]
fn swing_weapon_scale_matches_all_22_table_entries() {
    for wt in [
        1, 2, 3, 11, 12, 13, 21, 22, 23, 31, 32, 41, 51, 61, 62, 63, 101, 102, 103, 104, 105,
    ] {
        assert!((resolve_swing_weapon_scale(wt) - 1.0).abs() < 1e-6, "wt={wt}");
    }
    assert!((resolve_swing_weapon_scale(33) - 1.3).abs() < 1e-6);
    assert_eq!(resolve_swing_weapon_scale(0), 0.0);
    assert_eq!(resolve_swing_weapon_scale(-7), 0.0);
    assert_eq!(resolve_swing_weapon_scale(999), 0.0);
}

#[test]
fn regression_mix_effect_144_eliminates_stack_overread() {
    assert_eq!(resolve_sw_mix_color(0), None);
    assert_eq!(resolve_sw_mix_color(79), None);
    assert_eq!(resolve_sw_mix_color(145), None);
    assert_eq!(resolve_sw_mix_color(255), None);
    // Latent bug at TMEffectSWSwing.cpp:762: mix_effect == 144 read dwColMix[4] OOB!
    assert_eq!(resolve_sw_mix_color(144), Some(0));
    // Bucket 0 (80..=95): base 0x003030FF, rate = 15 -> R=42, G=42, B=225
    let c95 = resolve_sw_mix_color(95).unwrap();
    assert_eq!(c95, (42 << 16) | (42 << 8) | 225);
    // Bucket 3 (128..=143): base 0x00FF1010, rate = 15 -> R=225, G=14, B=14
    let c143 = resolve_sw_mix_color(143).unwrap();
    assert_eq!(c143, (225 << 16) | (14 << 8) | 14);
}

#[test]
fn sforce_fade_term_handles_durations_and_clamps_zero() {
    assert!((compute_sforce_fade_term(2, 3500, 1000) - 0.5).abs() < 1e-6);
    assert!((compute_sforce_fade_term(3, 2500, 1000) - 0.5).abs() < 1e-6);
    assert_eq!(compute_sforce_fade_term(2, 9000, 1000), 0.0);
}

#[test]
fn step_sw_swing_ribbon_lifecycle_and_slerp_interpolation() {
    let mut history = [mat4_identity(); SW_SWING_HISTORY_LEN];
    for (idx, slot) in history.iter_mut().enumerate() {
        let half = (idx as f32) * 0.05;
        *slot = mat4_from_quat([0.0, half.sin(), 0.0, half.cos()]);
    }
    let mut mat_effect = mat4_identity();
    mat_effect[12] = 10.0;
    mat_effect[13] = 3.0;
    mat_effect[14] = 20.0;

    let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];

    // Active window: elapsed = 650 ms -> nIndex = 6 (in 5..=14)
    let active_in = SwSwingStepInput {
        server_time: 1650,
        start_time: 1000,
        parent_fps: 0, // defaults to 30
        num_ticks: 20,
        weapon_type: 33,
        effect_length: 2.0,
        tint_r: 255,
        tint_g: 255,
        tint_b: 255,
        mat_effect,
        mat_effect_mat: mat4_identity(),
        mat_effect_combine: mat4_identity(),
    };
    let out = step_sw_swing_ribbon(&active_in, &history, &mut strip);
    assert_eq!(out.expired, 0);
    assert_eq!(out.draw, 1);
    assert_eq!(out.write_combine, 1);
    assert_eq!(out.combine_index, 6);
    assert_eq!(out.vertices_updated, 1);
    assert!((strip[0].x - 10.0).abs() < 1e-5);
    assert!((strip[1].tv - 0.20).abs() < 1e-6);
    assert_eq!(strip[30].diffuse, 180 | (180 << 8) | (180 << 16));

    // Post-max-frame reset: nMaxFrame = 20 - 6 = 14 -> nIndex = 16 > 15 triggers reset_history
    let mut post_in = active_in;
    post_in.server_time = 2400; // raw_term = 1400, with fps=26 -> scaled_term = 1615 -> nIndex = 16
    post_in.parent_fps = 26;
    let out_post = step_sw_swing_ribbon(&post_in, &history, &mut strip);
    assert_eq!(out_post.draw, 0);
    assert_eq!(out_post.reset_history, 1);

    // Expired (> 1500 ms)
    let mut exp_in = active_in;
    exp_in.server_time = 2501;
    let out_exp = step_sw_swing_ribbon(&exp_in, &history, &mut strip);
    assert_eq!(out_exp.expired, 1);
}

#[test]
fn d3d_math_shepperd_branches_and_antipodal_slerp() {
    // Exercise all 4 Shepperd branches (trace > -1, X-major, Y-major, Z-major 180-deg rotations)
    for q_in in [
        [0.0_f32, 0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ] {
        let m = mat4_from_quat(q_in);
        let q_out = quat_from_mat4(&m);
        let m2 = mat4_from_quat(q_out);
        for (a, b) in m.iter().zip(&m2) {
            assert!((a - b).abs() < 1e-5);
        }
    }
    // Shortest-arc flip when dot < 0
    let s = quat_slerp([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, -1.0], 0.5);
    assert!((s[3] - 1.0).abs() < 1e-5);
}

#[test]
fn sw_swing_trail_soa_ring_wraparound_and_catmull_rom() {
    let mut ring = SwSwingTrailSoA::new();
    let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
    assert!(!ring.build_catmull_rom_strip([255, 255, 255], &mut strip));
    assert_eq!(ring.sample_clamped(10), ([0.0; 3], [0.0; 3]));

    for step in 0..64_usize {
        let x = step as f32;
        ring.push_sample([x, 0.0, 0.0], [x, 2.0, 0.0]);
    }
    assert_eq!(ring.len, SW_SWING_HISTORY_LEN);
    assert_eq!(ring.sample_clamped(0).0[0], 63.0);
    assert_eq!(ring.sample_clamped(9999).0[0], 16.0);
    assert!(ring.build_catmull_rom_strip([255, 128, 64], &mut strip));
    assert!(strip.iter().all(|v| v.x.is_finite() && (0.0..=1.0).contains(&v.tu)));
}

proptest! {
    #[test]
    fn prop_sw_swing_never_panics_or_oob(
        server_time in any::<u32>(),
        start_time in any::<u32>(),
        parent_fps in 0_u32..240,
        num_ticks in -10_i32..80,
        weapon_type in -20_i32..150,
        effect_length in -5.0_f32..25.0,
        mix in any::<u8>(),
        yaw in -PI..PI,
    ) {
        let _ = resolve_sw_mix_color(mix);
        let m = mat4_from_quat([0.0, (0.5 * yaw).sin(), 0.0, (0.5 * yaw).cos()]);
        let history = [m; SW_SWING_HISTORY_LEN];
        let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
        let inp = SwSwingStepInput {
            server_time,
            start_time,
            parent_fps,
            num_ticks,
            weapon_type,
            effect_length,
            tint_r: 300,
            tint_g: 128,
            tint_b: 64,
            mat_effect: mat4_identity(),
            mat_effect_mat: mat4_identity(),
            mat_effect_combine: mat4_identity(),
        };
        let out = step_sw_swing_ribbon(&inp, &history, &mut strip);
        if out.write_combine != 0 {
            prop_assert!((out.combine_index as usize) < SW_SWING_HISTORY_LEN);
        }
        if out.vertices_updated != 0 {
            for v in &strip {
                prop_assert!(v.x.is_finite() && v.y.is_finite() && v.z.is_finite());
                prop_assert!((0.0..=1.0).contains(&v.tu));
            }
        }
    }
}
