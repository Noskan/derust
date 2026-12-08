//! Comprehensive branch-coverage suite exercising all remaining error Display arms,
//! 16-bit/1:1 blitter paths, Shepperd diagonal quaternion branches, `AnimationLookupTable`
//! class propagations, legend sheen tiers, UV scroll first-frame branches, all 9
//! `ReadRCBin` control types, `MeshList.txt` parsing, and the `tmclient-assets-cli` binary.

#![forbid(unsafe_code)]

use std::process::Command;

use tmclient_assets::binary_cursor::BinaryCursor;
use tmclient_assets::bone_ani::{
    AnimationLookupTable, MAX_BONE_ANIMATION_LIST, MAX_VALID_ANI_SLOTS, parse_ani_quaternions_into, parse_bon_skeleton,
    parse_valid_index_bin, quat_from_d3d_matrix,
};
use tmclient_assets::dyn_blitter::{DynamicBlitParams, blit_dynamic_subrect_16, blit_dynamic_subrect_32};
use tmclient_assets::error::AssetError;
use tmclient_assets::legend_stage::evaluate_legend_multitex_stage;
use tmclient_assets::msa_parser::{MsaAttributeRange, compute_bounds_from_floats, parse_common_mesh_list, parse_msa};
use tmclient_assets::msa_uv_anim::step_msa_uv_scroll;
use tmclient_assets::msg_text_loader::{
    find_msg_text_for_level, parse_msg_text, parse_msg_text_level_gated, parse_msg_text_range,
};
use tmclient_assets::msh_parser::{compute_bounds_from_raw_vertices, parse_msh};
use tmclient_assets::object_mask::{MASK_BYTES, OBJECT_MASK_ENC_KEYS, ObjectMaskBank};
use tmclient_assets::rc_bin_parser::{RcControlKind, parse_rc_bin};
use tmclient_assets::skin_resolver::{apply_costume_override, is_god2_exception, is_mantle_exception};
use tmclient_assets::tex_container::transcode_wys_to_dds;
use tmclient_assets::tex_list_soa::{TextureTableSoA, normalized_stem_len_and_hash};
use tmclient_assets::tex_policy::{DeviceTexCaps, TextureCategory, d3d_fmt, evaluate_texture_load_policy};
use tmclient_assets::tex_set_atlas::UiTextureAtlas;

#[test]
fn all_error_display_and_binary_cursor_branches() {
    let errs = [
        AssetError::Truncated {
            context: "ctx",
            needed: 10,
            available: 3,
        },
        AssetError::InvalidHeader { reason: "bad hdr" },
        AssetError::InvalidVertexStride { stride: 7 },
        AssetError::AttributeCountOverflow { count: 99 },
        AssetError::PaletteCountOverflow { count: 44 },
        AssetError::InvalidFaceInfluence { influence: 0 },
        AssetError::ChecksumMismatch {
            computed: 1,
            expected: 2,
        },
        AssetError::UnsupportedControlType {
            control_type: 77,
            offset: 12,
        },
        AssetError::SyntaxError {
            context: "atlas",
            line: 4,
        },
    ];
    for e in &errs {
        assert!(!e.to_string().is_empty());
    }

    let mut cur = BinaryCursor::new(b"hi\0world\x12\x34\x00\x00\x80\x3F");
    assert_eq!(cur.position(), 0);
    assert_eq!(cur.remaining(), 14);
    assert!(!cur.is_empty());
    assert_eq!(cur.read_cstr_bytes(5, 4, "cstr").unwrap(), b"hi");
    assert_eq!(cur.read_u8("u8").unwrap(), b'r');
    assert_eq!(cur.read_u16_le("ld").unwrap(), u16::from_le_bytes(*b"ld"));
    assert_eq!(cur.read_u16_le("1234").unwrap(), 0x3412);
    assert_eq!(cur.read_f32_le("one").unwrap(), 1.0_f32);
    assert!(cur.is_empty());
    assert!(cur.read_u16_le("eof16").is_err());
    assert!(cur.read_f32_le("eoff32").is_err());
    assert!(cur.read_u32_le("eof").is_err());

    assert_eq!(normalized_stem_len_and_hash(b".wys"), None);
    let empty_soa = TextureTableSoA::from_global_bytes(&[], 0);
    assert!(empty_soa.is_empty());
    assert_eq!(empty_soa.name_bytes(5), b"");
    assert_eq!(empty_soa.alpha_at(0), None);
}

#[test]
fn wys_invalid_dds_header_and_all_tex_policy_and_blitter_branches() {
    let mut bad_wys = vec![0_u8; 130];
    bad_wys[..5].copy_from_slice(b"WS10 ");
    bad_wys[5..9].copy_from_slice(&99_u32.to_le_bytes()); // dwSize != 124
    assert!(matches!(
        transcode_wys_to_dds(&bad_wys),
        Err(AssetError::InvalidHeader { .. })
    ));

    let mut dxt3_wys = vec![0_u8; 130];
    dxt3_wys[..5].copy_from_slice(b"WS10 ");
    dxt3_wys[5..9].copy_from_slice(&124_u32.to_le_bytes());
    dxt3_wys[85..89].copy_from_slice(b"7x0s");
    let (_, meta) = transcode_wys_to_dds(&dxt3_wys).unwrap();
    assert_eq!(&meta.fourcc, b"DXT3");

    for cat_u8 in 0..=3 {
        let cat = TextureCategory::from_u8(cat_u8);
        for is_wys in [false, true] {
            for alpha in *b"AaCNX" {
                for hw_dxt in [false, true] {
                    for f16 in [false, true] {
                        for mip in [0, 15, 25, 35, 45, 55] {
                            let p = evaluate_texture_load_policy(
                                cat,
                                is_wys,
                                alpha,
                                20,
                                DeviceTexCaps {
                                    default_d3d_format: d3d_fmt::X8R8G8B8,
                                    supports_hw_dxt: hw_dxt,
                                    force_16bit: f16,
                                    mip_map_setting: mip,
                                },
                            );
                            assert!(p.mip_levels == 1 || p.mip_levels == 4);
                        }
                    }
                }
            }
        }
    }

    // 16-bit 2x and 1:1 blits + 32-bit 1:1 blit + invalid pitch/zero-size rejections
    let src16 = vec![0x7FFF_u16; 64 * 64];
    let mut dst16_512 = vec![0_u16; 64 * 64];
    let w1 = blit_dynamic_subrect_16(
        &src16,
        64,
        &mut dst16_512,
        64,
        DynamicBlitParams {
            src_surface_w: 64,
            src_surface_h: 64,
            dst_surface_w: 64,
            dst_surface_h: 64,
            dst_x: 4,
            dst_y: 4,
            src_x: 2,
            src_y: 2,
            width: 16,
            height: 16,
        },
    );
    assert_eq!(w1, 256);

    let src16_big = vec![0x1234_u16; 512 * 512];
    let mut dst16_256 = vec![0_u16; 256 * 256];
    let w2 = blit_dynamic_subrect_16(
        &src16_big,
        512,
        &mut dst16_256,
        256,
        DynamicBlitParams {
            src_surface_w: 512,
            src_surface_h: 512,
            dst_surface_w: 256,
            dst_surface_h: 256,
            dst_x: 0,
            dst_y: 0,
            src_x: 500,
            src_y: 248,
            width: 40,
            height: 40,
        },
    );
    assert!(w2 > 0);
    // Vertical 2x OOB (`2 * 500 >= 512`) safely rejected with 0 writes
    assert_eq!(
        blit_dynamic_subrect_16(
            &src16_big,
            512,
            &mut dst16_256,
            256,
            DynamicBlitParams {
                src_surface_w: 512,
                src_surface_h: 512,
                dst_surface_w: 256,
                dst_surface_h: 256,
                dst_x: 0,
                dst_y: 0,
                src_x: 0,
                src_y: 500,
                width: 40,
                height: 40,
            },
        ),
        0
    );
    // 32-bit 1:1 blit path
    let src32_64 = vec![0xCAFE_BABE_u32; 64 * 64];
    let mut dst32_64 = vec![0_u32; 64 * 64];
    assert_eq!(
        blit_dynamic_subrect_32(
            &src32_64,
            64,
            &mut dst32_64,
            64,
            DynamicBlitParams {
                src_surface_w: 64,
                src_surface_h: 64,
                dst_surface_w: 64,
                dst_surface_h: 64,
                dst_x: 2,
                dst_y: 2,
                src_x: 4,
                src_y: 4,
                width: 8,
                height: 8,
            },
        ),
        64
    );
    assert_eq!(
        blit_dynamic_subrect_32(
            &[],
            0,
            &mut [],
            0,
            DynamicBlitParams {
                src_surface_w: 0,
                src_surface_h: 0,
                dst_surface_w: 0,
                dst_surface_h: 0,
                dst_x: 0,
                dst_y: 0,
                src_x: 0,
                src_y: 0,
                width: 10,
                height: 10,
            }
        ),
        0
    );
}

#[test]
fn legend_stages_uv_modes_quaternions_anim_lut_and_skin_branches() {
    for legend in [
        0_i16, 4, 5, 6, 7, 8, 9, 10, 11, 12, 116, 117, 118, 119, 120, 121, 122, 123, 124, 125,
    ] {
        for multi in [0_i16, 5, 9, 14] {
            for alpha in *b"AC" {
                for gpu in [false, true] {
                    let st = evaluate_legend_multitex_stage(multi, legend, alpha, multi == 5, alpha == b'A', gpu);
                    let _ = st.effect_texture_index;
                }
            }
        }
    }

    let ranges = [MsaAttributeRange {
        attrib_id: 0,
        face_start: 0,
        face_count: 1,
        vertex_start: 0,
        vertex_count: 2,
    }];
    let mut vbuf = [0.0_f32; 20];
    vbuf[6] = 0.2;
    vbuf[7] = 0.4;
    for mode in [0_u8, 1, 2, 3, 4, 5, 6, 7, 99, 100, 101] {
        let mut first = true;
        let _ = step_msa_uv_scroll(&mut vbuf, 530, &ranges, mode, 1500, &mut first);
        let _ = step_msa_uv_scroll(&mut vbuf, 530, &ranges, mode, 2500, &mut first);
    }
    assert_eq!(step_msa_uv_scroll(&mut [], 530, &ranges, 1, 100, &mut false), 0);

    // Exercise all 4 Shepperd quaternion branches (`tr+1 > 0`, `m11` max, `m22` max, `m33` max)
    let m_pos = [
        1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let m_x = [
        1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let m_y = [
        -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let m_z = [
        -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    assert!((quat_from_d3d_matrix(&m_pos)[3] - 1.0).abs() < 1e-6);
    assert!((quat_from_d3d_matrix(&m_x)[0] - 1.0).abs() < 1e-6);
    assert!((quat_from_d3d_matrix(&m_y)[1] - 1.0).abs() < 1e-6);
    assert!((quat_from_d3d_matrix(&m_z)[2] - 1.0).abs() < 1e-6);

    // Exercise all AnimationLookupTable propagation classes
    let mut lut = AnimationLookupTable::default();
    for &(cls, vid) in &[
        (0, 104),
        (0, 125),
        (0, 137),
        (0, 1311),
        (1, 104),
        (1, 125),
        (1, 304),
        (1, 136),
        (2, 103),
        (2, 306),
        (2, 106),
        (3, 107),
        (4, 103),
        (4, 107),
        (5, 110),
        (7, 107),
        (28, 107),
        (99, 100),
    ] {
        lut.register_loaded_clip(cls, vid, 3);
    }
    assert_eq!(lut.get(0, 5, 5), 3);
    assert_eq!(lut.get(99, 0, 0), 0);

    let valid_bin = vec![0_u8; MAX_BONE_ANIMATION_LIST * MAX_VALID_ANI_SLOTS * 4];
    assert_eq!(parse_valid_index_bin(&valid_bin).unwrap().len(), 100);
    assert!(parse_bon_skeleton(&[0_u8; 5]).is_err());
    let mut q_out = Vec::new();
    assert!(parse_ani_quaternions_into(&[1, 0, 0, 0, 1, 0, 0, 0], &mut q_out).is_err());

    // Skin exceptions & costumes
    assert!(is_mantle_exception("mesh\\mt0101175.wyt"));
    assert!(!is_mantle_exception("mesh\\mt0101194.wyt"));
    for pfx in [
        "mx",
        "mesh\\go01",
        "mesh\\dr02",
        "mesh\\dr01",
        "mesh\\bd01",
        "mesh\\be01",
        "mesh\\hy01",
        "mesh\\sp01",
        "mesh\\cr01",
        "mesh\\wb01",
        "mesh\\mi01",
        "mesh\\tw01",
        "mesh\\hs01",
        "mesh\\et01",
        "mesh\\rc01",
        "mesh\\fn01",
        "mesh\\ch01",
    ] {
        let _ = is_god2_exception(pfx, 1);
    }
    for cos in -1..=35 {
        let mut tex = String::from("mesh\\ch010201.wyt");
        let mut msh = String::from("mesh\\ch010101.msh");
        let mut step = 1;
        apply_costume_override(cos, &mut step, &mut tex, &mut msh);
    }
}

#[test]
fn all_rc_bin_variants_mesh_list_msg_loaders_and_cli_binary() {
    let mut rc_all = Vec::new();
    let push_ints = |dst: &mut Vec<u8>, tag: RcControlKind, count: usize| {
        dst.extend_from_slice(&(tag as i32).to_le_bytes());
        for i in 0..count {
            dst.extend_from_slice(&(i as i32 + 1).to_le_bytes());
        }
    };
    push_ints(&mut rc_all, RcControlKind::Panel, 10);
    push_ints(&mut rc_all, RcControlKind::Button, 10);
    push_ints(&mut rc_all, RcControlKind::CheckBox, 8);
    push_ints(&mut rc_all, RcControlKind::ListBox, 13);
    push_ints(&mut rc_all, RcControlKind::ProgressBar, 12);
    push_ints(&mut rc_all, RcControlKind::Text, 13);
    push_ints(&mut rc_all, RcControlKind::EditableText, 14);
    rc_all.extend_from_slice(&[b'Z'; 128]);
    push_ints(&mut rc_all, RcControlKind::Obj3D, 7);
    push_ints(&mut rc_all, RcControlKind::Grid, 10);

    let recs = parse_rc_bin(&rc_all).unwrap();
    assert_eq!(recs.len(), 9);
    for cut in 1..rc_all.len() {
        let _ = parse_rc_bin(&rc_all[..cut]);
    }

    let mut mask_raw = vec![0_u8; MASK_BYTES + 4];
    let mut csum = 0_i32;
    for y in 0..16_usize {
        for x in 0..16_usize {
            let j = y * 16 + x;
            let enc = OBJECT_MASK_ENC_KEYS[j % 170].wrapping_add(j as u8);
            mask_raw[j] = enc;
            csum = csum.wrapping_add((i32::from(enc as i8) % 4) + (2 * y as i32));
        }
    }
    mask_raw[MASK_BYTES..].copy_from_slice(&csum.to_le_bytes());
    let bank = ObjectMaskBank::from_encrypted_bytes(&mask_raw, 1).unwrap();
    assert_eq!(bank.mask_count(), 1);
    assert_eq!(bank.checksum(), csum);
    assert_eq!(bank.as_bytes().len(), MASK_BYTES);
    assert_eq!(bank.cell(9, 0, 0), None);

    let atlas = UiTextureAtlas::parse_text("[A]\nSetIndex: 1\nItemCount: 1\n0,1,2,3,4,5,6\n");
    assert_eq!(atlas.total_coords(), 1);

    let mut bad_rc = Vec::new();
    bad_rc.extend_from_slice(&99_i32.to_le_bytes());
    assert!(matches!(
        parse_rc_bin(&bad_rc),
        Err(AssetError::UnsupportedControlType { control_type: 99, .. })
    ));

    // FVF 322 `.msa` branch + empty bounds + MeshList.txt
    let mut msa322 = Vec::new();
    for v in [322_u32, 32, 1, 0, 0, 1, 0, 1] {
        msa322.extend_from_slice(&v.to_le_bytes());
    }
    msa322.extend_from_slice(b"aa_test.tga");
    msa322.extend_from_slice(&2_u32.to_le_bytes());
    msa322.extend_from_slice(&0_u16.to_le_bytes());
    msa322.extend_from_slice(&32_u32.to_le_bytes());
    for _ in 0..8 {
        msa322.extend_from_slice(&1.0_f32.to_le_bytes());
    }
    let parsed322 = parse_msa("effect\\aaspark.msa", &msa322).unwrap();
    assert_eq!(parsed322.dst_fvf, 322);
    assert!(parse_msa("", &msa322).is_err());
    assert_eq!(compute_bounds_from_floats(&[], 0, 0).radius, 1.0);
    assert_eq!(compute_bounds_from_raw_vertices(&[], 0, 0).radius, 1.0);
    assert!(parse_msh(&[0_u8; 32]).is_err());
    assert!(ObjectMaskBank::from_encrypted_bytes(&[0_u8; 260], 1).is_err());

    let mlist = parse_common_mesh_list("1 mesh\\\\sky001.msa\r\n99999 mesh\\\\oob.msa\r\n");
    assert_eq!(mlist[1].as_deref(), Some("mesh\\\\sky001.msa"));

    // MsgText loaders
    assert!(parse_msg_text(b"").is_empty());
    assert!(parse_msg_text_range(b"FFFFFF hi\n", 5, 2).is_empty());
    assert_eq!(parse_msg_text_range(b"FFFFFF a\n00FF00 b\n", 1, 1).len(), 1);
    assert!(parse_msg_text_level_gated(b"", 100, 5, true).is_empty());
    let (c1, t1) = find_msg_text_for_level(b"200 FFAAAA Special\n", 200, 6);
    assert_eq!((c1, t1), (0xFF00_0000, None));
    let (c2, t2) = find_msg_text_for_level(b"360 112233 HighLv\n", 360, 5);
    assert_eq!((c2, t2), (0xFF00_0000, None));
    let (c3, t3) = find_msg_text_for_level(b"200 112233 Normal\n", 200, 5);
    assert_eq!(c3, 0xFF11_2233);
    assert_eq!(t3.as_deref(), Some(b" Normal".as_slice()));

    // CLI binary `--synthetic --parity` & `--bench`
    let exe = env!("CARGO_BIN_EXE_tmclient-assets-cli");
    let out_p = Command::new(exe)
        .args(["--synthetic", "--parity", "--seeds", "4"])
        .output()
        .unwrap();
    assert!(out_p.status.success());
    let out_b = Command::new(exe)
        .args(["--synthetic", "--bench", "--scalar", "--seeds", "4", "--iters", "1"])
        .output()
        .unwrap();
    assert!(out_b.status.success());
}
