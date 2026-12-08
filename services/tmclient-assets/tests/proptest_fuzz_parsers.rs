//! Property-based (`proptest`) fuzzing suite verifying zero panics, zero arithmetic
//! overflows, and strict structural invariants across arbitrary untrusted byte streams.

#![forbid(unsafe_code)]

use proptest::prelude::*;

use tmclient_assets::bone_ani::{
    parse_ani_quaternions_into, parse_bon_skeleton, parse_valid_index_bin, quat_from_d3d_matrix,
};
use tmclient_assets::dyn_blitter::{DynamicBlitParams, blit_dynamic_subrect_32};
use tmclient_assets::msa_parser::parse_msa;
use tmclient_assets::msg_text_loader::{
    find_msg_text_for_level, parse_msg_level_flags, parse_msg_text, parse_msg_text_level_gated, parse_msg_text_range,
};
use tmclient_assets::msh_parser::parse_msh;
use tmclient_assets::object_mask::ObjectMaskBank;
use tmclient_assets::rc_bin_parser::parse_rc_bin;
use tmclient_assets::skin_resolver::{SkinFrameParams, compute_skin_frame_tick};
use tmclient_assets::tex_container::{transcode_wys_to_dds, transcode_wyt_to_tga};
use tmclient_assets::tex_list_soa::TextureTableSoA;
use tmclient_assets::tex_set_atlas::{UiTextureAtlas, compute_item_icon_coord};

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn prop_binary_parsers_never_panic_on_arbitrary_bytes(raw in proptest::collection::vec(any::<u8>(), 0..512)) {
        let _ = transcode_wyt_to_tga(&raw);
        let _ = transcode_wys_to_dds(&raw);
        let _ = parse_msa("mesh\\fuzz.msa", &raw);
        let _ = parse_msh(&raw);
        let _ = parse_bon_skeleton(&raw);
        let mut quats = Vec::new();
        let _ = parse_ani_quaternions_into(&raw, &mut quats);
        let _ = parse_valid_index_bin(&raw);
        let _ = ObjectMaskBank::from_encrypted_bytes(&raw, 1);
        let _ = parse_rc_bin(&raw);

        let table = TextureTableSoA::from_global_bytes(&raw, 4);
        let _ = table.find_by_stem_bytes(&raw);

        let _ = parse_msg_text(&raw);
        let _ = parse_msg_text_range(&raw, 0, 50);
        let _ = parse_msg_text_level_gated(&raw, 200, 6, false);
        let _ = find_msg_text_for_level(&raw, 200, 6);
        let mut flags = [0_u8; 64];
        let _ = parse_msg_level_flags(&raw, 1, &mut flags);
    }

    #[test]
    fn prop_ui_atlas_and_icon_coords_stay_in_bounds(
        txt in ".*",
        icon_idx in -50_i32..12000_i32,
        sheet_w in -100_i32..4096_i32,
    ) {
        let atlas = UiTextureAtlas::parse_text(&txt);
        let _ = atlas.get_set(0);
        let _ = atlas.get_set(599);
        let _ = atlas.get_set(600);

        if let Some((sheet, rect)) = compute_item_icon_coord(icon_idx, sheet_w) {
            prop_assert!((1..100).contains(&sheet));
            prop_assert!(rect.width >= 1 && rect.height == rect.width);
            prop_assert!(rect.start_x >= 0 && rect.start_y >= 0);
        }
    }

    #[test]
    fn prop_dynamic_blitter_never_panics_on_arbitrary_geometry(
        dx in -40_i32..300_i32,
        dy in -40_i32..300_i32,
        sx in -40_i32..300_i32,
        sy in -40_i32..300_i32,
        w in -40_i32..400_i32,
        h in -40_i32..400_i32,
        downsample in any::<bool>(),
    ) {
        let src = vec![0xAABB_CCDD_u32; 128 * 128];
        let dst_dim = if downsample { 256 } else { 128 };
        let mut dst = vec![0_u32; dst_dim * dst_dim];
        let written = blit_dynamic_subrect_32(
            &src,
            128,
            &mut dst,
            dst_dim,
            DynamicBlitParams {
                src_surface_w: 128,
                src_surface_h: 128,
                dst_surface_w: dst_dim,
                dst_surface_h: dst_dim,
                dst_x: dx,
                dst_y: dy,
                src_x: sx,
                src_y: sy,
                width: w,
                height: h,
            },
        );
        prop_assert!(written <= dst.len());
    }

    #[test]
    fn prop_skin_frame_tick_and_quat_conversion_are_total(
        bone_idx in -10_i32..120_i32,
        srv_ms in any::<u32>(),
        fps in 0_u32..120_u32,
        cut in 0_u32..500_u32,
        frames in 0_u32..100_u32,
        a in -10.0_f32..10.0_f32,
        b in -10.0_f32..10.0_f32,
        c in -10.0_f32..10.0_f32,
    ) {
        let _ = compute_skin_frame_tick(SkinFrameParams {
            bone_ani_index: bone_idx,
            server_time_ms: srv_ms,
            start_time_ms: 100,
            start_offset_ms: 50,
            fps,
            num_ani_cut: cut,
            ani_base_index: 2,
            num_ani_frame: frames,
        });
        let mat = [
            a, b, c, 0.0,
            -b, a, 0.0, 0.0,
            -c, 0.0, -a, 0.0,
            0.0, 0.0, 0.0, 1.0,
        ];
        let q = quat_from_d3d_matrix(&mat);
        for comp in q {
            prop_assert!(comp.is_finite());
        }
    }
}
