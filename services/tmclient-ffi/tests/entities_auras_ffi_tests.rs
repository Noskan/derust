//! Integration tests verifying `entities_auras_ffi` and `entities_fauna_ffi` C ABI
//! struct sizes (`size_of`), null-pointer guards, latent bug fixes, and roundtrips.

use core::mem::size_of;
use core::ptr::{null as n, null_mut as nm};

use tmclient_ffi::entities_auras_ffi::*;
use tmclient_ffi::entities_fauna_ffi::*;

#[test]
fn wave12_c_abi_struct_sizes_match_cpp_header() {
    assert_eq!(size_of::<TmRefineAuraInput>(), 8);
    assert_eq!(size_of::<TmRefineAuraOutput>(), 12);
    assert_eq!(size_of::<TmEyeFireSetupInput>(), 24);
    assert_eq!(size_of::<TmEyeFireSetupOutput>(), 92);
    assert_eq!(size_of::<TmMonsterBreathInput>(), 28);
    assert_eq!(size_of::<TmMonsterBreathOutput>(), 36);
    assert_eq!(size_of::<TmChaosNameStyle>(), 8);
    assert_eq!(size_of::<TmHumanFrameStepInput>(), 128);
    assert_eq!(size_of::<TmHumanFrameStepOutput>(), 44);
    assert_eq!(size_of::<TmGroundItemClassifyInput>(), 24);
    assert_eq!(size_of::<TmGroundItemClassifyOutput>(), 32);
    assert_eq!(size_of::<TmGroundItemRenderInput>(), 36);
    assert_eq!(size_of::<TmGroundItemRenderOutput>(), 44);
    assert_eq!(size_of::<TmButterflyStepInput>(), 40);
    assert_eq!(size_of::<TmButterflyStepOutput>(), 16);
    assert_eq!(size_of::<TmFishStepInput>(), 44);
    assert_eq!(size_of::<TmFishStepOutput>(), 16);
    assert_eq!(size_of::<TmCannonStepInput>(), 40);
    assert_eq!(size_of::<TmCannonStepOutput>(), 32);
}

#[test]
fn wave12_ffi_null_pointer_and_bounds_guards() {
    let mut aura_out = TmRefineAuraOutput::default();
    unsafe {
        assert_eq!(tmclient_entities_resolve_refine_aura(n(), &mut aura_out), 0);
        assert_eq!(tmclient_entities_resolve_eye_fire_setup(n(), nm()), 0);
        assert_eq!(tmclient_entities_resolve_monster_breath(n(), nm()), 0);
        assert_eq!(tmclient_entities_human_pick_size(0, 0, nm()), 0);
        assert_eq!(tmclient_entities_clamp_route_pair(0, 5, nm(), nm()), 0);
        assert_eq!(tmclient_entities_resolve_chaos_name_color(80, 1, nm()), 0);
        assert_eq!(tmclient_entities_resolve_human_shade_spec(0, 0, 0, nm(), nm()), 0);
        assert_eq!(tmclient_entities_compute_minimap_pos(0.0, 0.0, 0.0, 0.0, 1.0, nm()), 0);
        assert_eq!(tmclient_entities_step_human_frame_move(n(), nm()), 0);
        assert_eq!(tmclient_entities_classify_ground_item(n(), nm()), 0);
        assert_eq!(tmclient_entities_resolve_ground_item_render(n(), nm()), 0);
        assert_eq!(tmclient_entities_format_ground_coin_label(10, n(), nm(), 0), 0);
        assert_eq!(tmclient_entities_compute_shade_counts(2, nm(), nm(), nm()), 0);
        assert_eq!(tmclient_entities_build_shade_indices(2, nm(), 24), 0);
        assert_eq!(tmclient_entities_compute_shade_grid_origin(0.0, 0.0, 2, nm(), nm()), 0);
        assert_eq!(
            tmclient_entities_project_shade_uv(0.0, 0.0, 0.0, 0.0, 2, 0.0, nm(), nm()),
            0
        );
        assert_eq!(tmclient_entities_resolve_shade_mask_height(n(), 0, 0, 0, nm()), 0);
        assert_eq!(
            tmclient_entities_compute_shade_fade_color(0, 0, 0xFFFF_FFFF, 5, 0, nm()),
            0
        );
        assert_eq!(tmclient_entities_init_butterfly_amplitudes(0, nm(), nm(), nm()), 0);
        assert_eq!(tmclient_entities_step_butterfly(n(), nm()), 0);
        assert_eq!(tmclient_entities_step_butterflies_batch(n(), nm(), 0, 0), 0);
        assert_eq!(tmclient_entities_step_fish(n(), nm()), 0);
        assert_eq!(tmclient_entities_step_fishes_batch(n(), nm(), 0, 0), 0);
        assert_eq!(tmclient_entities_compute_leaf_alpha(100.0, nm()), 0);
        assert_eq!(tmclient_entities_step_float_buoyancy(3, 1.0, 1.0, nm(), nm()), 0);
        assert_eq!(tmclient_entities_step_drop_heights(nm(), n(), 10), 0);
        assert_eq!(tmclient_entities_step_cannon_recoil(n(), nm()), 0);
        assert_eq!(tmclient_entities_step_bike_rail(0, 0.0, 0.0, 0.0, 0.0, 0.0, nm()), 0);
    }
}

#[test]
fn wave12_auras_lifecycle_ground_item_and_fauna_ffi_roundtrips() {
    let mut aura_out = TmRefineAuraOutput::default();
    let aura_in = TmRefineAuraInput {
        sanc_level: 15,
        god_cos: 1,
        ..Default::default()
    };
    assert_eq!(
        unsafe { tmclient_entities_resolve_refine_aura(&aura_in, &mut aura_out) },
        1
    );
    assert_eq!((aura_out.effect_tex_index, aura_out.glow_argb), (456, 0xFFFF_D700));
    assert_eq!(
        (
            tmclient_entities_clamp_bone_slot(99),
            tmclient_entities_guard_skill_effect_index(-5)
        ),
        (10, -1)
    );
    assert_eq!(
        (
            tmclient_entities_guard_skill_effect_index(40),
            tmclient_entities_guard_mount_rider_motion(45)
        ),
        (40, 55)
    );

    let mut ef_out = TmEyeFireSetupOutput::default();
    let ef_in = TmEyeFireSetupInput {
        class_id: 39,
        scale: 1.0,
        ..Default::default()
    };
    assert_eq!(
        unsafe { tmclient_entities_resolve_eye_fire_setup(&ef_in, &mut ef_out) },
        1
    );
    assert_eq!(ef_out.active_mask, 0x0F);

    let mut br_out = TmMonsterBreathOutput::default();
    let br_in = TmMonsterBreathInput {
        class_id: 32,
        face_mesh: 1,
        face_skin: 2,
        scale: 1.0,
        ..Default::default()
    };
    assert_eq!(
        unsafe { tmclient_entities_resolve_monster_breath(&br_in, &mut br_out) },
        1
    );
    assert_eq!((br_out.tex_index, br_out.particle_count), (152, 6));

    let mut pick = [0.0_f32; 2];
    assert_eq!(
        unsafe { tmclient_entities_human_pick_size(55, 1, pick.as_mut_ptr()) },
        1
    );
    assert!((pick[0] - 0.449).abs() < 1e-6);
    let (mut r0, mut r1) = (0_i32, 0_i32);
    assert_eq!(
        unsafe { tmclient_entities_clamp_route_pair(47, 47, &mut r0, &mut r1) },
        0
    );
    assert_eq!((r0, r1), (47, 47));

    let mut style = TmChaosNameStyle::default();
    assert_eq!(
        unsafe { tmclient_entities_resolve_chaos_name_color(5, 10, &mut style) },
        1
    );
    assert_eq!(style.color_argb, 0xFF00_0000);
    assert_eq!(
        (
            tmclient_entities_should_enable_mantua(0, 1),
            tmclient_entities_should_enable_mantua(1, 1)
        ),
        (0, 1)
    );

    let (mut sg, mut st) = (0_i32, 0_i32);
    assert_eq!(
        unsafe { tmclient_entities_resolve_human_shade_spec(37, 0, 0, &mut sg, &mut st) },
        1
    );
    assert_eq!((sg, st, tmclient_entities_is_merchant(2, 0)), (2, 203, 1));
    assert!(tmclient_entities_compute_char_height_scale(1, 0, 300.0, 100) > 0.9);
    let mut mm = [0.0_f32; 2];
    assert_eq!(
        unsafe { tmclient_entities_compute_minimap_pos(10.0, 10.0, 12.0, 8.0, 1.0, mm.as_mut_ptr()) },
        1
    );

    let mut hs_out = TmHumanFrameStepOutput::default();
    let hs_in = TmHumanFrameStepInput {
        server_time_ms: 1500,
        start_move_time_ms: 1000,
        max_route_index: 4,
        max_speed: 2.0,
        ..Default::default()
    };
    assert_eq!(
        unsafe { tmclient_entities_step_human_frame_move(&hs_in, &mut hs_out) },
        1
    );
    assert_eq!((hs_out.route_index, hs_out.next_route_index), (1, 2));

    assert_eq!(
        (
            tmclient_entities_is_valid_item_index(6500),
            tmclient_entities_is_valid_item_index(6499)
        ),
        (0, 1)
    );
    let mut gi_out = TmGroundItemClassifyOutput::default();
    let gi_in = TmGroundItemClassifyInput {
        item_index: 412,
        item_type: 2,
        ab_coin_hi: 1,
        ab_coin_lo: 44,
        ..Default::default()
    };
    assert_eq!(
        unsafe { tmclient_entities_classify_ground_item(&gi_in, &mut gi_out) },
        1
    );
    assert_eq!(gi_out.coin_amount, 300);

    let mut gr_out = TmGroundItemRenderOutput::default();
    let gr_in = TmGroundItemRenderInput {
        mesh_index: 737,
        ..Default::default()
    };
    assert_eq!(
        unsafe { tmclient_entities_resolve_ground_item_render(&gr_in, &mut gr_out) },
        1
    );
    assert_eq!(gr_out.special_mesh_color, 0xFFFF_4400);

    let mut coin_buf = [0_u8; 32];
    let tmpl = c"%d Gold".as_ptr().cast::<u8>();
    let n = unsafe { tmclient_entities_format_ground_coin_label(300, tmpl, coin_buf.as_mut_ptr(), coin_buf.len()) };
    assert_eq!(&coin_buf[..(n as usize)], b"300 Gold");

    let (mut cg, mut cv, mut ci) = (0, 0, 0);
    assert_eq!(
        unsafe { tmclient_entities_compute_shade_counts(3, &mut cg, &mut cv, &mut ci) },
        1
    );
    assert_eq!((cg, cv, ci), (3, 16, 54));
    let mut idx_buf = vec![0_u16; ci as usize];
    assert_eq!(
        unsafe { tmclient_entities_build_shade_indices(cg, idx_buf.as_mut_ptr(), idx_buf.len()) },
        54
    );

    let (mut nx, mut ny) = (0, 0);
    assert_eq!(
        unsafe { tmclient_entities_compute_shade_grid_origin(20.0, 40.0, 3, &mut nx, &mut ny) },
        1
    );
    let (mut tu, mut tv) = (0.0_f32, 0.0_f32);
    assert_eq!(
        unsafe { tmclient_entities_project_shade_uv(20.0, 40.0, 18.0, 38.0, 3, 0.0, &mut tu, &mut tv) },
        1
    );

    let mask = vec![7_u8; 128 * 128];
    let mut mh = 0_i32;
    assert_eq!(
        unsafe { tmclient_entities_resolve_shade_mask_height(mask.as_ptr(), mask.len(), 0, 0, &mut mh) },
        1
    );
    assert_eq!(mh, 7);
    let mut diff = 0_u32;
    assert_eq!(
        unsafe { tmclient_entities_compute_shade_fade_color(500, 1000, 0xFFFF_FFFF, 5, 0, &mut diff) },
        0
    );
    assert_ne!(diff, 0);

    let (mut b_spd, mut b_ph, mut b_pv) = (0.0, 0.0, 0.0);
    assert_eq!(
        unsafe { tmclient_entities_init_butterfly_amplitudes(10, &mut b_spd, &mut b_ph, &mut b_pv) },
        1
    );
    let bf_in = TmButterflyStepInput {
        server_time_ms: 1500,
        start_time_ms: 1000,
        circle_speed: b_spd,
        particle_h: b_ph,
        particle_v: b_pv,
        ..Default::default()
    };
    let (mut bf_out, mut bf_batch) = (TmButterflyStepOutput::default(), [TmButterflyStepOutput::default(); 1]);
    assert_eq!(unsafe { tmclient_entities_step_butterfly(&bf_in, &mut bf_out) }, 1);
    assert_eq!(
        unsafe { tmclient_entities_step_butterflies_batch(&bf_in, bf_batch.as_mut_ptr(), 1, 1500) },
        1
    );
    assert_eq!(bf_out, bf_batch[0]);

    let fi_in = TmFishStepInput {
        server_time_ms: 2000,
        start_time_ms: 1000,
        scale: 1.0,
        circle_speed: 1.0,
        particle_h: 3.0,
        ..Default::default()
    };
    let (mut fi_out, mut fi_batch) = (TmFishStepOutput::default(), [TmFishStepOutput::default(); 1]);
    assert_eq!(unsafe { tmclient_entities_step_fish(&fi_in, &mut fi_out) }, 1);
    assert_eq!(
        unsafe { tmclient_entities_step_fishes_batch(&fi_in, fi_batch.as_mut_ptr(), 1, 2000) },
        1
    );
    assert_eq!(fi_out, fi_batch[0]);

    let (mut leaf_a, mut fh, mut fry, mut ddx, mut ddy) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
    assert_eq!(unsafe { tmclient_entities_compute_leaf_alpha(200.0, &mut leaf_a) }, 1);
    assert_eq!(
        unsafe { tmclient_entities_step_float_buoyancy(3, 4.0, 0.0, &mut fh, &mut fry) },
        1
    );
    let (mut drops, speeds) = ([1.0_f32; 10], [0.24_f32; 10]);
    assert_eq!(
        unsafe { tmclient_entities_step_drop_heights(drops.as_mut_ptr(), speeds.as_ptr(), 50) },
        0
    );
    assert_eq!(
        unsafe { tmclient_entities_compute_dust_burst_offset(2, 0, 3, &mut ddx, &mut ddy) },
        2500
    );
    let cn_in = TmCannonStepInput {
        server_time_ms: 200,
        last_fire_time_ms: 100,
        obj_type: 405,
        cos_f: 1.0,
        ..Default::default()
    };
    let mut cn_out = TmCannonStepOutput::default();
    assert_eq!(unsafe { tmclient_entities_step_cannon_recoil(&cn_in, &mut cn_out) }, 1);
    let mut bk = [0.0_f32; 2];
    let _ = unsafe { tmclient_entities_step_bike_rail(1000, 0.0, 5.0, 6.0, 5.0, 6.0, bk.as_mut_ptr()) };
    assert_eq!(tmclient_entities_step_flail_noop(100), 1);
}
