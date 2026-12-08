//! Integration tests verifying C ABI layouts, null-pointer guards, and roundtrip
//! execution of `assets_tex_ffi`, `assets_mesh_ffi`, and `assets_ui_ffi`.

use core::mem::size_of;
use std::os::raw::c_char;

use tmclient_assets::msa_parser::{MeshBounds3, MsaAttributeRange};
use tmclient_assets::object_mask::{MASK_BYTES, OBJECT_MASK_ENC_KEYS};
use tmclient_assets::rc_bin_parser::{RcControlKind, RcControlRecord};
use tmclient_assets::skin_resolver::{SkinFrameParams, SkinFrameTick};
use tmclient_assets::tex_list_soa::TEXTURE_LIST_RECORD_SIZE;
use tmclient_assets::tex_set_atlas::TextureCoordRect;
use tmclient_ffi::assets_mesh_ffi::{
    CMsaParsedMeta, CMshParsedMeta, tmclient_assets_begin_parse_msa, tmclient_assets_begin_parse_msh,
    tmclient_assets_copy_parsed_msa, tmclient_assets_copy_parsed_msh, tmclient_assets_decrypt_object_mask,
    tmclient_assets_step_msa_uv_scroll,
};
use tmclient_ffi::assets_skin_ffi::{
    tmclient_assets_apply_costume, tmclient_assets_compute_skin_frame_tick, tmclient_assets_is_god2_exception,
    tmclient_assets_is_mantle_exception, tmclient_assets_quat_batch_from_matrices,
};
use tmclient_ffi::assets_tex_ffi::{
    CTextureListInfo, tmclient_assets_copy_ui_atlas_set, tmclient_assets_eval_tex_policy,
    tmclient_assets_find_tex_index_by_stem, tmclient_assets_parse_ui_atlas, tmclient_assets_read_tex_list_bytes,
    tmclient_assets_transcode_texture, tmclient_assets_transcoded_tex_size,
};
use tmclient_ffi::assets_ui_ffi::{
    tmclient_assets_find_msg_for_level, tmclient_assets_get_msg_line, tmclient_assets_get_rc_record,
    tmclient_assets_parse_msg_level_flags, tmclient_assets_parse_msg_lines, tmclient_assets_parse_rc_bin,
};

#[test]
fn c_abi_struct_sizes_match_cpp_render_headers() {
    assert_eq!(size_of::<CTextureListInfo>(), 264);
    assert_eq!(size_of::<TextureCoordRect>(), 28);
    assert_eq!(size_of::<MsaAttributeRange>(), 20);
    assert_eq!(size_of::<MeshBounds3>(), 40);
    assert_eq!(size_of::<RcControlRecord>(), 192);
}

#[test]
fn tex_list_transcode_and_atlas_ffi_roundtrip() {
    let mut raw = vec![0_u8; TEXTURE_LIST_RECORD_SIZE * 2];
    raw[TEXTURE_LIST_RECORD_SIZE..TEXTURE_LIST_RECORD_SIZE + 17].copy_from_slice(b"mesh\\Bownew1.wys\0");
    raw[TEXTURE_LIST_RECORD_SIZE + 510] = b'A';

    let mut slots = [CTextureListInfo {
        file_name: [0; 255],
        alpha: 0,
        last_used_time: 99,
        show_time: 99,
    }; 3];

    let cnt = unsafe { tmclient_assets_read_tex_list_bytes(raw.as_ptr(), raw.len(), slots.as_mut_ptr(), 3) };
    assert_eq!(cnt, 2);
    assert_eq!(slots[1].alpha, b'A');
    assert_eq!(slots[1].last_used_time, 0);

    let idx = unsafe { tmclient_assets_find_tex_index_by_stem(slots.as_ptr(), 3, c"MESH/bownew1.wyt".as_ptr()) };
    assert_eq!(idx, 1);

    // .wyt FFI transcode
    let mut wyt = [0_u8; 24];
    wyt[..4].copy_from_slice(b"WT10");
    let need = tmclient_assets_transcoded_tex_size(wyt.len(), 0);
    assert_eq!(need, 38);
    let mut out = vec![0_u8; need];
    let written = unsafe { tmclient_assets_transcode_texture(wyt.as_ptr(), wyt.len(), 0, out.as_mut_ptr(), out.len()) };
    assert_eq!(written, 38);
    assert_eq!(&out[20..38], b"TRUEVISION-XFILE.\0");

    let pol = tmclient_assets_eval_tex_policy(2, 1, b'A', 50, 22, 1, 0, 45);
    assert_eq!((pol.d3d_format, pol.mip_levels), (0, 4));

    let atlas_txt = b"[Btn]\r\nSetIndex: 4\r\nItemCount: 2\r\n1,0,0,16,16,0,0\r\n1,16,0,16,16,0,0\r\n";
    let total = unsafe { tmclient_assets_parse_ui_atlas(atlas_txt.as_ptr(), atlas_txt.len()) };
    assert_eq!(total, 2);
    let mut coords = [TextureCoordRect::default(); 2];
    let c4 = unsafe { tmclient_assets_copy_ui_atlas_set(4, coords.as_mut_ptr(), 2) };
    assert_eq!(c4, 2);
    assert_eq!(coords[1].start_x, 16);
}

#[test]
fn mesh_mask_skin_and_ui_rcbin_ffi_roundtrip() {
    // object.bin FFI
    let mut obj = vec![0_u8; MASK_BYTES + 4];
    let mut csum = 0_i32;
    for y in 0..16_usize {
        for x in 0..16_usize {
            let j = y * 16 + x;
            let enc = (3_u8).wrapping_add(OBJECT_MASK_ENC_KEYS[j % 170]).wrapping_add(j as u8);
            obj[j] = enc;
            csum = csum.wrapping_add((i32::from(enc as i8) % 4) + (2 * y as i32));
        }
    }
    obj[MASK_BYTES..].copy_from_slice(&csum.to_le_bytes());
    let mut dec = [0_u8; MASK_BYTES];
    assert_eq!(
        unsafe { tmclient_assets_decrypt_object_mask(obj.as_ptr(), obj.len(), 1, dec.as_mut_ptr()) },
        1
    );
    assert_eq!(dec[0], 3);

    // .msa + UV scroll FFI
    let mut msa = Vec::new();
    for v in [274_u32, 32, 1, 0, 0, 1, 0, 1] {
        msa.extend_from_slice(&v.to_le_bytes());
    }
    msa.extend_from_slice(b"Bownew1.tga");
    msa.extend_from_slice(&2_u32.to_le_bytes());
    msa.extend_from_slice(&0_u16.to_le_bytes());
    msa.extend_from_slice(&32_u32.to_le_bytes());
    for f in [1.0_f32, 2.0, -3.0, 0.0, 1.0, 0.0, 0.25, 0.5] {
        msa.extend_from_slice(&f.to_le_bytes());
    }
    let mut msa_meta = unsafe { core::mem::zeroed::<CMsaParsedMeta>() };
    assert_eq!(
        unsafe {
            tmclient_assets_begin_parse_msa(c"mesh\\Bownew1.msa".as_ptr(), msa.as_ptr(), msa.len(), &mut msa_meta)
        },
        1
    );
    let mut ib = vec![0_u8; msa_meta.index_byte_size as usize];
    let mut vb = vec![0.0_f32; (msa_meta.vertex_byte_size / 4) as usize];
    assert_eq!(
        unsafe { tmclient_assets_copy_parsed_msa(ib.as_mut_ptr(), ib.len(), vb.as_mut_ptr(), vb.len()) },
        1
    );
    let mut first = 1_i32;
    let upd = unsafe {
        tmclient_assets_step_msa_uv_scroll(
            vb.as_mut_ptr(),
            1,
            530,
            msa_meta.attributes.as_ptr(),
            1,
            1,
            1000,
            &mut first,
        )
    };
    assert_eq!(upd, 1);

    // .msh + quat + skin FFI
    let mut msh = Vec::new();
    for h in [0_u32, 7, 4376, 12, 2, 0, 1, 3] {
        msh.extend_from_slice(&h.to_le_bytes());
    }
    for f in [1.5_f32, -2.5, 0.5] {
        msh.extend_from_slice(&f.to_le_bytes());
    }
    for idx in [0_u16, 0, 0] {
        msh.extend_from_slice(&idx.to_le_bytes());
    }
    let mut msh_meta = unsafe { core::mem::zeroed::<CMshParsedMeta>() };
    assert_eq!(
        unsafe { tmclient_assets_begin_parse_msh(msh.as_ptr(), msh.len(), &mut msh_meta) },
        1
    );
    let mut msh_vb = vec![0_u8; msh_meta.vertex_byte_size as usize];
    let mut msh_ib = vec![0_u8; msh_meta.index_byte_size as usize];
    assert_eq!(
        unsafe {
            tmclient_assets_copy_parsed_msh(
                core::ptr::null_mut(),
                0,
                core::ptr::null_mut(),
                0,
                msh_vb.as_mut_ptr(),
                msh_vb.len(),
                msh_ib.as_mut_ptr(),
                msh_ib.len(),
            )
        },
        1
    );

    let id_mat = [
        1.0_f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    let mut q_out = [0.0_f32; 4];
    unsafe { tmclient_assets_quat_batch_from_matrices(id_mat.as_ptr(), q_out.as_mut_ptr(), 1) };
    assert!((q_out[3] - 1.0).abs() < 1e-6);

    let mut tick = SkinFrameTick {
        frame_offset: 0,
        tick: 0,
        matrix_base_addr: 0,
    };
    assert_eq!(
        unsafe {
            tmclient_assets_compute_skin_frame_tick(
                SkinFrameParams {
                    bone_ani_index: 0,
                    server_time_ms: 600,
                    start_time_ms: 0,
                    start_offset_ms: 0,
                    fps: 30,
                    num_ani_cut: 10,
                    ani_base_index: 0,
                    num_ani_frame: 16,
                },
                &mut tick,
            )
        },
        1
    );
    assert_eq!(
        unsafe { tmclient_assets_is_mantle_exception(c"mesh\\mt0101180.wyt".as_ptr()) },
        1
    );
    assert_eq!(
        unsafe { tmclient_assets_is_god2_exception(c"mesh\\dr01".as_ptr(), 0) },
        1
    );
    let mut step = 1_i32;
    let mut tbuf = [0_u8; 64];
    let mut mbuf = [0_u8; 64];
    tbuf[..17].copy_from_slice(b"mesh\\ch010101.wyt");
    mbuf[..17].copy_from_slice(b"mesh\\ch010101.msh");
    unsafe {
        tmclient_assets_apply_costume(
            8,
            &mut step,
            tbuf.as_mut_ptr().cast::<c_char>(),
            64,
            mbuf.as_mut_ptr().cast::<c_char>(),
            64,
        );
    }
    assert_eq!(step, 2);

    // ReadRCBin & LoadMsgText FFI
    let mut rc_bin = Vec::new();
    rc_bin.extend_from_slice(&(RcControlKind::CheckBox as i32).to_le_bytes());
    for v in [99_i32, 0, 3, 10, 20, 16, 16, -1] {
        rc_bin.extend_from_slice(&v.to_le_bytes());
    }
    assert_eq!(
        unsafe { tmclient_assets_parse_rc_bin(rc_bin.as_ptr(), rc_bin.len()) },
        1
    );
    let mut rec = RcControlRecord::default();
    assert_eq!(unsafe { tmclient_assets_get_rc_record(0, &mut rec) }, 1);
    assert_eq!(rec.id, 99);

    let msg_txt = b"FFAA00 Ola Kersef\r\n";
    assert_eq!(
        unsafe { tmclient_assets_parse_msg_lines(msg_txt.as_ptr(), msg_txt.len(), 1, 0, 0, 0) },
        1
    );
    let mut col = 0_u32;
    let mut lbuf = [0_u8; 64];
    assert_eq!(
        unsafe { tmclient_assets_get_msg_line(0, &mut col, lbuf.as_mut_ptr().cast::<c_char>(), 64) },
        1
    );
    assert_eq!(col, 0xFFFF_AA00);

    let lv_txt = b"100 112233 Parabens nivel 100\r\n";
    let mut lv_str = [0_u8; 64];
    let lv_col = unsafe {
        tmclient_assets_find_msg_for_level(
            lv_txt.as_ptr(),
            lv_txt.len(),
            100,
            5,
            lv_str.as_mut_ptr().cast::<c_char>(),
            64,
        )
    };
    assert_eq!(lv_col, 0xFF11_2233);
    let mut flags = [0_u8; 400];
    assert_eq!(
        unsafe { tmclient_assets_parse_msg_level_flags(lv_txt.as_ptr(), lv_txt.len(), 1, flags.as_mut_ptr(), 400,) },
        1
    );
    assert_eq!(flags[99], 1);
}
