//! Integration tests verifying C ABI struct layouts, null/capacity guards, and roundtrip
//! execution of `tmclient_ffi::vfx_ffi` (**Wave 10 / Frente C**).

use core::mem::size_of;
use core::ptr::{null, null_mut};

use tmclient_ffi::vfx_ffi::{
    tmclient_vfx_compute_sforce_term, tmclient_vfx_init_magic_arrow, tmclient_vfx_init_meteor_storm,
    tmclient_vfx_init_sw_swing_vertices, tmclient_vfx_pack_argb_f32, tmclient_vfx_resolve_sw_mix_color,
    tmclient_vfx_step_billboard, tmclient_vfx_step_magic_arrow, tmclient_vfx_step_meteor_storm,
    tmclient_vfx_step_sw_swing,
};
use tmclient_vfx::billboard_soa::{BillboardStepInput, BillboardStepOutput};
use tmclient_vfx::d3d_math::mat4_identity;
use tmclient_vfx::skill_kinematics::{
    MagicArrowConfig, MagicArrowStepInput, MagicArrowStepOutput, MeteorStormConfig, MeteorStormStepInput,
    MeteorStormStepOutput,
};
use tmclient_vfx::sw_swing_soa::{
    Fvf322Vertex, SW_SWING_HISTORY_LEN, SW_SWING_VERTEX_COUNT, SwSwingStepInput, SwSwingStepOutput,
};

#[test]
fn c_abi_struct_sizes_match_tmclient_vfx_ffi_header() {
    assert_eq!(size_of::<Fvf322Vertex>(), 24);
    assert_eq!(size_of::<SwSwingStepInput>(), 228);
    assert_eq!(size_of::<SwSwingStepOutput>(), 12);
    assert_eq!(size_of::<BillboardStepInput>(), 164);
    assert_eq!(size_of::<BillboardStepOutput>(), 72);
    assert_eq!(size_of::<MagicArrowConfig>(), 32);
    assert_eq!(size_of::<MagicArrowStepInput>(), 56);
    assert_eq!(size_of::<MagicArrowStepOutput>(), 44);
    assert_eq!(size_of::<MeteorStormConfig>(), 24);
    assert_eq!(size_of::<MeteorStormStepInput>(), 72);
    assert_eq!(size_of::<MeteorStormStepOutput>(), 56);
}

#[test]
fn sw_swing_ffi_null_capacity_guards_and_roundtrip() {
    let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
    assert_eq!(unsafe { tmclient_vfx_init_sw_swing_vertices(null_mut(), 32) }, 0);
    assert_eq!(
        unsafe { tmclient_vfx_init_sw_swing_vertices(strip.as_mut_ptr(), 31) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx_init_sw_swing_vertices(strip.as_mut_ptr(), 32) },
        1
    );
    assert!((strip[0].tu - 1.0).abs() < 1e-6);

    let id = mat4_identity();
    let mut rot_flat = [0.0_f32; SW_SWING_HISTORY_LEN * 16];
    for chunk in rot_flat.as_chunks_mut::<16>().0 {
        *chunk = id;
    }
    let inp = SwSwingStepInput {
        server_time: 1650,
        start_time: 1000,
        parent_fps: 30,
        num_ticks: 22,
        weapon_type: 33,
        effect_length: 2.5,
        tint_r: 255,
        tint_g: 200,
        tint_b: 100,
        mat_effect: id,
        mat_effect_mat: id,
        mat_effect_combine: id,
    };
    let mut out = SwSwingStepOutput::default();
    assert_eq!(
        unsafe { tmclient_vfx_step_sw_swing(null(), rot_flat.as_ptr(), 768, strip.as_mut_ptr(), 32, &mut out) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx_step_sw_swing(&inp, rot_flat.as_ptr(), 767, strip.as_mut_ptr(), 32, &mut out) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx_step_sw_swing(&inp, rot_flat.as_ptr(), 768, strip.as_mut_ptr(), 32, &mut out) },
        1
    );
    assert_eq!(out.draw, 1);
    assert_eq!(out.vertices_updated, 1);

    let mut mix_col = 999_u32;
    assert_eq!(unsafe { tmclient_vfx_resolve_sw_mix_color(144, null_mut()) }, 0);
    assert_eq!(unsafe { tmclient_vfx_resolve_sw_mix_color(79, &mut mix_col) }, 0);
    assert_eq!(unsafe { tmclient_vfx_resolve_sw_mix_color(144, &mut mix_col) }, 1);
    assert_eq!(mix_col, 0);
    assert!((tmclient_vfx_compute_sforce_term(2, 3500, 1000) - 0.5).abs() < 1e-6);
}

#[test]
fn billboard_and_skill_ffi_null_guards_and_roundtrip() {
    assert_eq!(tmclient_vfx_pack_argb_f32(300.0, -5.0, 128.0, 64.0), 0xFF00_8040);

    let bill_in = BillboardStepInput {
        server_time: 1500,
        create_time: 1000,
        life_time: 1000,
        fade_mode: 1,
        particle_type: 1,
        particle_v: 4.0,
        rgba: [255, 255, 255, 255],
        ..BillboardStepInput::default()
    };
    let mut bill_out = BillboardStepOutput::default();
    assert_eq!(unsafe { tmclient_vfx_step_billboard(null(), &mut bill_out) }, 0);
    assert_eq!(unsafe { tmclient_vfx_step_billboard(&bill_in, null_mut()) }, 0);
    assert_eq!(unsafe { tmclient_vfx_step_billboard(&bill_in, &mut bill_out) }, 1);
    assert!((bill_out.pos[1] - 2.0).abs() < 1e-5);

    let start = [0.0_f32, 1.0, 0.0];
    let target = [10.0_f32, 1.0, 0.0];
    let mut arrow_cfg = MagicArrowConfig::default();
    assert_eq!(
        unsafe { tmclient_vfx_init_magic_arrow(null(), target.as_ptr(), 0, &mut arrow_cfg) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx_init_magic_arrow(start.as_ptr(), target.as_ptr(), 0, &mut arrow_cfg) },
        1
    );
    assert_eq!(arrow_cfg.life_time, 500);

    let arrow_in = MagicArrowStepInput {
        server_time: 1250,
        start_time: 1000,
        life_time: arrow_cfg.life_time,
        skill_type: 0,
        has_owner: 0,
        start_pos: start,
        target_pos: target,
        owner_xy: [0.0, 0.0],
        owner_height: 0.0,
    };
    let mut arrow_out = MagicArrowStepOutput::default();
    assert_eq!(unsafe { tmclient_vfx_step_magic_arrow(null(), &mut arrow_out) }, 0);
    assert_eq!(unsafe { tmclient_vfx_step_magic_arrow(&arrow_in, &mut arrow_out) }, 1);
    assert!((arrow_out.pos[0] - 5.0).abs() < 1e-5);

    let zero_start = [0.0_f32; 3];
    let mut meteor_cfg = MeteorStormConfig::default();
    assert_eq!(
        unsafe { tmclient_vfx_init_meteor_storm(null(), target.as_ptr(), 0, &mut meteor_cfg) },
        0
    );
    assert_eq!(
        unsafe { tmclient_vfx_init_meteor_storm(zero_start.as_ptr(), target.as_ptr(), 0, &mut meteor_cfg) },
        1
    );
    assert_eq!(meteor_cfg.start_pos, [13.0, 6.0, -3.0]);

    let meteor_in = MeteorStormStepInput {
        server_time: 1200,
        start_time: 1000,
        life_time: meteor_cfg.life_time,
        prev_trail_time: 1000,
        level: 0,
        has_owner: 0,
        played_sound_161: 0,
        length: meteor_cfg.length,
        dest_length: 0.0,
        start_pos: meteor_cfg.start_pos,
        target_pos: target,
        owner_xy: [0.0, 0.0],
        owner_height: 0.0,
    };
    let mut meteor_out = MeteorStormStepOutput::default();
    assert_eq!(unsafe { tmclient_vfx_step_meteor_storm(null(), &mut meteor_out) }, 0);
    assert_eq!(
        unsafe { tmclient_vfx_step_meteor_storm(&meteor_in, &mut meteor_out) },
        1
    );
    assert_eq!(meteor_out.expired, 0);
    assert_eq!(meteor_out.trail_billboard_count, 4);
}
