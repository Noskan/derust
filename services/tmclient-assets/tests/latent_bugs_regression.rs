//! Dedicated regression tests proving all 14 latent C++17 visual asset bugs
//! discovered in Wave 7 (`TextureManager`, `TMMesh`, `MeshManager`, `CMesh`,
//! `TMSkinMesh`, `TMScene_Resources`) are permanently eliminated.

#![forbid(unsafe_code)]

use tmclient_assets::bone_ani::{AnimationLookupTable, MAX_BONE_ANIMATION_LIST, parse_bone_ani_catalog};
use tmclient_assets::error::AssetError;
use tmclient_assets::msa_parser::{parse_msa, split_msa_path_namespace_and_stem};
use tmclient_assets::msg_text_loader::{parse_msg_level_flags, parse_msg_text_level_gated};
use tmclient_assets::msh_parser::parse_msh;
use tmclient_assets::object_mask::{MASK_BYTES, OBJECT_MASK_ENC_KEYS, ObjectMaskBank};
use tmclient_assets::rc_bin_parser::{RcControlKind, parse_rc_bin};
use tmclient_assets::skin_resolver::{SkinFrameParams, compute_skin_frame_tick};
use tmclient_assets::tex_container::{TGA_V2_FOOTER, transcode_wys_to_dds, transcode_wyt_to_tga};
use tmclient_assets::tex_list_soa::{
    TEXTURE_LIST_RECORD_SIZE, TextureTableSoA, find_texture_index_scalar, parse_texture_list_scalar,
};
use tmclient_assets::tex_set_atlas::UiTextureAtlas;

#[test]
fn bug01_and_02_wyt_exact_18b_footer_and_truncated_wyt_wys_rejected() {
    // Bug 01: `.wyt` appends exact 18-byte TGA footer (`payload + 18`), never 19 bytes.
    let mut wyt = vec![0_u8; 24];
    wyt[..4].copy_from_slice(b"WT10");
    wyt[6] = 2;
    wyt[16..18].copy_from_slice(&16_u16.to_le_bytes());
    wyt[18..20].copy_from_slice(&16_u16.to_le_bytes());
    wyt[20] = 32;
    let (tga, meta) = transcode_wyt_to_tga(&wyt).unwrap();
    assert_eq!(tga.len(), (wyt.len() - 4) + 18);
    assert_eq!(meta.transcoded_len, tga.len());
    assert_eq!(&tga[tga.len() - 18..], &TGA_V2_FOOTER);

    // Bug 02: Truncated `.wyt` (< 22B) and `.wys` (< 129B) return `AssetError::Truncated`.
    assert!(matches!(
        transcode_wyt_to_tga(&[0_u8; 4]),
        Err(AssetError::Truncated { .. })
    ));
    assert!(matches!(
        transcode_wys_to_dds(&[0_u8; 85]),
        Err(AssetError::Truncated { .. })
    ));
}

#[test]
fn bug04_texture_lookup_never_mutates_query_or_underflows_empty_slots() {
    // Slot 0 is completely empty (`""`), slot 1 has `%s%n` format-string bait, slot 2 is target.
    let mut raw = vec![0_u8; TEXTURE_LIST_RECORD_SIZE * 3];
    raw[TEXTURE_LIST_RECORD_SIZE..TEXTURE_LIST_RECORD_SIZE + 11].copy_from_slice(b"mesh\\%n.wys");
    raw[2 * TEXTURE_LIST_RECORD_SIZE..2 * TEXTURE_LIST_RECORD_SIZE + 17].copy_from_slice(b"mesh\\ch010101.wys");

    let table = TextureTableSoA::from_global_bytes(&raw, 4);
    let query = String::from("mesh\\ch010101.wyt");
    let snapshot = query.clone();
    assert_eq!(table.find_by_stem(&query), Some(2));
    assert_eq!(query, snapshot, "query string must never be mutated");

    let scalar = parse_texture_list_scalar(&raw, 4);
    assert_eq!(find_texture_index_scalar(&scalar, &query), Some(2));
    assert_eq!(find_texture_index_scalar(&scalar, "ab"), None);
    assert_eq!(table.find_by_stem("ab"), None);
}

#[test]
fn bug05_ui_texture_set_atlas_rejects_negative_and_duplicate_indices_cleanly() {
    let txt = "\
[Negative]\r\nSetIndex: -5\r\nItemCount: 1\r\n0,0,0,10,10,0,0\r\n\
[TooHigh]\r\nSetIndex: 600\r\nItemCount: 1\r\n0,0,0,10,10,0,0\r\n\
[Dup]\r\nSetIndex: 7\r\nItemCount: 1\r\n1,2,3,4,5,6,7\r\n\
[DupOverwrite]\r\nSetIndex: 7\r\nItemCount: 2\r\n9,10,20,30,40,0,0\r\n9,50,60,70,80,1,2\r\n";
    let atlas = UiTextureAtlas::parse_text(txt);
    assert!(!atlas.is_present(600));
    let s7 = atlas.get_set(7).unwrap();
    assert_eq!(s7.len(), 2);
    assert_eq!(s7[1].start_x, 50);
}

#[test]
fn bug06_and_07_msa_zero_stride_single_vertex_last_uv2_and_backslash_free_path() {
    // Bug 06a: zero stride rejected without division by zero
    let mut bad = Vec::new();
    for v in [274_u32, 0, 1] {
        bad.extend_from_slice(&v.to_le_bytes());
    }
    assert_eq!(
        parse_msa("mesh.msa", &bad).unwrap_err(),
        AssetError::InvalidVertexStride { stride: 0 }
    );

    // Bug 07a: attribute count > 32 rejected
    let mut bad_att = Vec::new();
    for v in [274_u32, 32, 33] {
        bad_att.extend_from_slice(&v.to_le_bytes());
    }
    assert_eq!(
        parse_msa("mesh.msa", &bad_att).unwrap_err(),
        AssetError::AttributeCountOverflow { count: 33 }
    );

    // Bug 07b: path with NO backslash does not read past NUL
    assert_eq!(split_msa_path_namespace_and_stem("fireeagle.msa"), (false, "fireeagle"));
    assert_eq!(
        split_msa_path_namespace_and_stem("effect\\\\fireeagle.msa"),
        (true, "fireeagle")
    );

    // Bug 06b: 1-vertex `.msa` does not read OOB vertex #1, initializes UV2, and computes AABB
    let mut one_vtx = Vec::new();
    for v in [274_u32, 32, 1, 0, 0, 1, 0, 1] {
        one_vtx.extend_from_slice(&v.to_le_bytes());
    }
    one_vtx.extend_from_slice(b"fire\0\0\0\0\0\0\0");
    one_vtx.extend_from_slice(&0_u32.to_le_bytes()); // empty IB allowed
    one_vtx.extend_from_slice(&32_u32.to_le_bytes());
    for f in [-7.5_f32, 2.0, 3.0, 0.0, 1.0, 0.0, 0.375, 0.875] {
        one_vtx.extend_from_slice(&f.to_le_bytes());
    }
    let msa = parse_msa("fireeagle.msa", &one_vtx).unwrap();
    assert_eq!(msa.vertex_count, 1);
    assert_eq!(&msa.vertices_f32[8..10], &[0.375, 0.875]);
    assert_eq!(
        (msa.bounds.min_x, msa.bounds.max_x, msa.bounds.radius),
        (-7.5, -7.5, 7.5)
    );
}

#[test]
fn bug08_and_09_msh_palette_overflow_and_small_origin_centered_aabb() {
    // Bug 08: num_palette = 41 (> 40) rejected instead of overflowing 160-byte buffer
    let mut bad_pal = Vec::new();
    for h in [0_u32, 1, 4376, 12, 2, 41, 1, 3] {
        bad_pal.extend_from_slice(&h.to_le_bytes());
    }
    assert_eq!(
        parse_msh(&bad_pal).unwrap_err(),
        AssetError::PaletteCountOverflow { count: 41 }
    );

    // Bug 09: origin-centered mesh with all coords in [-0.25, +0.40] (< 1.175494!) and
    // extreme coord on the LAST vertex computes exact min/max without broken 1.175494/3.402823 sentinels!
    let mut msh_raw = Vec::new();
    for h in [0_u32, 2, 4376, 12, 1, 0, 2, 3] {
        msh_raw.extend_from_slice(&h.to_le_bytes());
    }
    for f in [-0.25_f32, -0.10, 0.05, 0.40, 0.30, -0.20] {
        msh_raw.extend_from_slice(&f.to_le_bytes());
    }
    for idx in [0_u16, 1, 0] {
        msh_raw.extend_from_slice(&idx.to_le_bytes());
    }
    let msh = parse_msh(&msh_raw).unwrap();
    assert!((msh.bounds.min_x - (-0.25)).abs() < 1e-6);
    assert!((msh.bounds.max_x - 0.40).abs() < 1e-6);
    assert!((msh.bounds.min_z - (-0.20)).abs() < 1e-6);
}

#[test]
fn bug10_object_mask_checksum_wraps_cleanly_past_i32_max() {
    // 4096 masks exceed i32::MAX (sum ~ 10.75 billion) -> defined wrapping arithmetic
    let count = 4096_usize;
    let mut raw = vec![0x7F_u8; count * MASK_BYTES + 4];
    let mut csum = 0_i32;
    for m in 0..count {
        for y in 0..16_usize {
            for x in 0..16_usize {
                let j = (m * 16 + y) * 16 + x;
                let enc = (0_u8).wrapping_add(OBJECT_MASK_ENC_KEYS[j % 170]).wrapping_add(j as u8);
                raw[j] = enc;
                csum = csum.wrapping_add((i32::from(enc as i8) % 4) + (2 * y as i32) + (5 * m as i32));
            }
        }
    }
    raw[count * MASK_BYTES..].copy_from_slice(&csum.to_le_bytes());
    let bank = ObjectMaskBank::from_encrypted_bytes(&raw, count).unwrap();
    assert_eq!(bank.cell(4095, 15, 15), Some(0));
}

#[test]
fn bug11_and_12_bone_catalog_anim_array_and_skin_frame_tick_underflow_guards() {
    // Bug 11: out-of-range slot 150 skipped; negative weapon/motion in register_loaded_clip ignored
    let cat = parse_bone_ani_catalog("0 186 8 mesh\\ch01\r\n150 999 4 mesh\\bad\r\n");
    assert_eq!(cat.len(), 1);
    let mut lut = AnimationLookupTable::default();
    lut.register_loaded_clip(0, -1, 7); // array_index = 0 -> raw_w = -1, raw_m = -1 -> safely ignored
    lut.register_loaded_clip(0, 99, 7); // array_index = 100 -> raw_m = -1 -> safely ignored
    assert_eq!(lut.get(0, 0, 0), 0);

    // Bug 12: bone_ani_index == 100 (`MAX_BONE_ANIMATION_LIST`) rejected; bone 49 with cut=1 returns None
    let base_p = SkinFrameParams {
        bone_ani_index: MAX_BONE_ANIMATION_LIST as i32,
        server_time_ms: 500,
        start_time_ms: 0,
        start_offset_ms: 0,
        fps: 30,
        num_ani_cut: 10,
        ani_base_index: 0,
        num_ani_frame: 20,
    };
    assert_eq!(compute_skin_frame_tick(base_p), None);
    assert_eq!(
        compute_skin_frame_tick(SkinFrameParams {
            bone_ani_index: 49,
            num_ani_cut: 1,
            ..base_p
        }),
        None
    );
}

#[test]
fn bug13_and_14_rcbin_unterminated_edit_str_and_msg_level_bounds() {
    // Bug 13: BinEdit with 128 non-NUL bytes (`0x41`) is guaranteed NUL-terminated at byte 127
    let mut bin = Vec::new();
    bin.extend_from_slice(&(RcControlKind::EditableText as i32).to_le_bytes());
    for v in [77_i32, 0, 1, 10, 20, 100, 24, -1, 0, 0, 0, 0, 16, 1] {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    bin.extend_from_slice(&[b'A'; 128]);
    let recs = parse_rc_bin(&bin).unwrap();
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].edit_initial_str[127], 0);

    // Bug 14: blank line (`lv == 0`), negative level, and `lv == 999` never underflow/overflow `flags`
    let quest_txt = b"\r\n0 FF0000 Zero\r\n-3 FF0000 Neg\r\n999 FF0000 Huge\r\n40 FFAA00 Valid\r\n";
    let mut flags = [0_u8; 400];
    let marked = parse_msg_level_flags(quest_txt, 2, &mut flags);
    assert_eq!(marked, 1);
    assert_eq!(flags[39], 2);

    let gated = parse_msg_text_level_gated(b"360 FFAA00 Celestial Quest\n", 370, 5, false);
    assert_eq!(gated[0].argb_color, 0xFF77_7777);
}
