//! C ABI FFI bindings connecting `MeshManager.cpp`, `TMMesh.cpp`, and `CMesh.cpp`
//! to `#![forbid(unsafe_code)]` `tmclient-assets` `.msa`/`.msh` mesh parsers,
//! `object.bin` decryptor, and `RDVERTEX2` UV scroll animator.

use std::cell::RefCell;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::slice;

use tmclient_assets::msa_parser::{MAX_MSA_ATTRIBUTES, MeshBounds3, MsaAttributeRange, ParsedMsaMesh, parse_msa_into};
use tmclient_assets::msa_uv_anim::step_msa_uv_scroll;
use tmclient_assets::msh_parser::{MshHeader, ParsedSkinMsh, parse_msh_into};
use tmclient_assets::object_mask::{MASK_BYTES, ObjectMaskBank};

/// C ABI summary produced by [`tmclient_assets_begin_parse_msa`].
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CMsaParsedMeta {
    /// Output Direct3D FVF (`322` or `src_fvf + 256`, e.g. `530`).
    pub dst_fvf: u32,
    /// Output byte stride per vertex (`src_size` or `src_size + 8`).
    pub dst_vertex_size: u32,
    /// Number of decoded vertices.
    pub vertex_count: u32,
    /// Number of valid attribute ranges (`1..=32`).
    pub att_count: u32,
    /// Required byte size for `IDirect3DIndexBuffer9` (`indices_u16.len() * 2`).
    pub index_byte_size: u32,
    /// Required byte size for `IDirect3DVertexBuffer9` (`vertices_f32.len() * 4`).
    pub vertex_byte_size: u32,
    /// `1` if the path starts with `effect\`, `0` otherwise.
    pub is_effect_namespace: i32,
    /// Full-mesh bounding box, center, and cull radius (`>= 1.0`).
    pub bounds: MeshBounds3,
    /// Decoded `D3DXATTRIBUTERANGE` table (`32` entries).
    pub attributes: [MsaAttributeRange; MAX_MSA_ATTRIBUTES],
    /// NUL-terminated texture stems per attribute (`32 x 32` bytes).
    pub texture_stems: [[u8; 32]; MAX_MSA_ATTRIBUTES],
    /// NUL-terminated fallback file stem (`32` bytes).
    pub fallback_stem: [u8; 32],
}

/// C ABI summary produced by [`tmclient_assets_begin_parse_msh`].
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CMshParsedMeta {
    /// Validated 32-byte `.msh` header (`num_palette <= 40`, `1 <= num_face_influence <= 4`).
    pub header: MshHeader,
    /// Triangle primitive count (`header.index_count / 3`).
    pub num_faces: u32,
    /// Byte length of `bone_matrices` (`header.num_palette * 64`).
    pub palette_matrix_bytes: u32,
    /// Byte length of `bone_names` (`header.num_palette * 4`).
    pub palette_name_bytes: u32,
    /// Byte length of the vertex stream (`header.vertex_count * header.vertex_size`).
    pub vertex_byte_size: u32,
    /// Byte length of the 16-bit index stream (`header.index_count * 2`).
    pub index_byte_size: u32,
    /// Full-mesh bounding box, center, and cull radius (`>= 1.0`).
    pub bounds: MeshBounds3,
}

thread_local! {
    static MSA_CACHE: RefCell<ParsedMsaMesh> = RefCell::new(ParsedMsaMesh::default());
    static MSH_CACHE: RefCell<ParsedSkinMsh> = RefCell::new(ParsedSkinMsh::default());
}

/// Verifies the wrapping 32-bit checksum of `object.bin` and decrypts `mask_count` `16x16`
/// collision masks into `out_masks` (`mask_count * 256` bytes), returning `1` on success or `0`.
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes and `out_masks` `mask_count * 256`
/// writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_decrypt_object_mask(
    raw_bytes: *const u8,
    raw_len: usize,
    mask_count: usize,
    out_masks: *mut u8,
) -> i32 {
    if raw_bytes.is_null() || out_masks.is_null() || mask_count == 0 {
        return 0;
    }
    let Some(out_len) = mask_count.checked_mul(MASK_BYTES) else {
        return 0;
    };
    let raw = unsafe { slice::from_raw_parts(raw_bytes, raw_len) };
    let Ok(bank) = ObjectMaskBank::from_encrypted_bytes(raw, mask_count) else {
        return 0;
    };
    let dst = unsafe { slice::from_raw_parts_mut(out_masks, out_len) };
    dst.copy_from_slice(bank.as_bytes());
    1
}

/// Validates and decodes a binary `.msa` buffer into thread-local `MSA_CACHE`, filling `out_meta`.
/// Returns `1` on success or `0` on malformed/truncated input.
///
/// # Safety
///
/// `file_path` must be a valid C string, `raw_bytes` `raw_len` readable bytes, and `out_meta`
/// a valid writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_begin_parse_msa(
    file_path: *const c_char,
    raw_bytes: *const u8,
    raw_len: usize,
    out_meta: *mut CMsaParsedMeta,
) -> i32 {
    if file_path.is_null() || raw_bytes.is_null() || out_meta.is_null() {
        return 0;
    }
    let path_str = unsafe { CStr::from_ptr(file_path).to_string_lossy() };
    let raw = unsafe { slice::from_raw_parts(raw_bytes, raw_len) };

    MSA_CACHE.with(|cell| {
        let mut msa = cell.borrow_mut();
        if parse_msa_into(&path_str, raw, &mut msa).is_err() {
            return 0;
        }
        let mut meta = CMsaParsedMeta {
            dst_fvf: msa.dst_fvf,
            dst_vertex_size: msa.dst_vertex_size,
            vertex_count: msa.vertex_count,
            att_count: msa.attributes.len() as u32,
            index_byte_size: (msa.indices_u16.len() * 2) as u32,
            vertex_byte_size: (msa.vertices_f32.len() * 4) as u32,
            is_effect_namespace: i32::from(msa.is_effect_namespace),
            bounds: msa.bounds,
            attributes: [MsaAttributeRange::default(); MAX_MSA_ATTRIBUTES],
            texture_stems: [[0_u8; 32]; MAX_MSA_ATTRIBUTES],
            fallback_stem: [0_u8; 32],
        };
        for (dst_a, src_a) in meta.attributes.iter_mut().zip(&msa.attributes) {
            *dst_a = *src_a;
        }
        for (dst_s, src_s) in meta.texture_stems.iter_mut().zip(&msa.texture_stems) {
            let sb = src_s.as_bytes();
            let clen = sb.len().min(31);
            dst_s[..clen].copy_from_slice(&sb[..clen]);
        }
        let fb = msa.file_stem.as_bytes();
        let fblen = fb.len().min(31);
        meta.fallback_stem[..fblen].copy_from_slice(&fb[..fblen]);

        unsafe { *out_meta = meta };
        1
    })
}

/// Copies the decoded `.msa` 16-bit index buffer and expanded `f32` vertex buffer from
/// `MSA_CACHE` into locked Direct3D9 buffers (`ib_dst`, `vb_dst`).
///
/// # Safety
///
/// When `ib_len > 0`, `ib_dst` must reference `ib_len` writable bytes; when `vb_float_len > 0`,
/// `vb_dst` must reference `vb_float_len` writable `f32` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_copy_parsed_msa(
    ib_dst: *mut u8,
    ib_len: usize,
    vb_dst: *mut f32,
    vb_float_len: usize,
) -> i32 {
    MSA_CACHE.with(|cell| {
        let msa = cell.borrow();
        if ib_len > 0 {
            if ib_dst.is_null() || ib_len != msa.indices_u16.len() * 2 {
                return 0;
            }
            let dst = unsafe { slice::from_raw_parts_mut(ib_dst, ib_len) };
            for (chunk, &idx) in dst.as_chunks_mut::<2>().0.iter_mut().zip(&msa.indices_u16) {
                *chunk = idx.to_le_bytes();
            }
        }
        if vb_float_len > 0 {
            if vb_dst.is_null() || vb_float_len != msa.vertices_f32.len() {
                return 0;
            }
            let dst = unsafe { slice::from_raw_parts_mut(vb_dst, vb_float_len) };
            dst.copy_from_slice(&msa.vertices_f32);
        }
        1
    })
}

/// Steps in-place `RDVERTEX2` (`FVF == 530`, 10-float stride) UV scroll animations.
///
/// # Safety
///
/// `vb_f32` must reference `vertex_count * 10` writable floats, `ranges` `att_count` readable
/// `MsaAttributeRange` items, and `first_frame` a valid `i32` (`0` or `1`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_step_msa_uv_scroll(
    vb_f32: *mut f32,
    vertex_count: u32,
    dst_fvf: u32,
    ranges: *const MsaAttributeRange,
    att_count: u32,
    c_multi: u8,
    server_time_ms: u32,
    first_frame: *mut i32,
) -> usize {
    if vb_f32.is_null() || ranges.is_null() || first_frame.is_null() || dst_fvf != 530 {
        return 0;
    }
    let floats = (vertex_count as usize).saturating_mul(10);
    let vbuf = unsafe { slice::from_raw_parts_mut(vb_f32, floats) };
    let att_slice = unsafe { slice::from_raw_parts(ranges, (att_count as usize).min(MAX_MSA_ATTRIBUTES)) };
    let mut ff = unsafe { *first_frame != 0 };
    let updated = step_msa_uv_scroll(vbuf, dst_fvf, att_slice, c_multi, server_time_ms, &mut ff);
    unsafe { *first_frame = i32::from(ff) };
    updated
}

/// Validates and decodes a binary `.msh` skeletal mesh into `MSH_CACHE`, filling `out_meta`.
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes and `out_meta` a writable struct.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_begin_parse_msh(
    raw_bytes: *const u8,
    raw_len: usize,
    out_meta: *mut CMshParsedMeta,
) -> i32 {
    if raw_bytes.is_null() || out_meta.is_null() {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(raw_bytes, raw_len) };
    MSH_CACHE.with(|cell| {
        let mut msh = cell.borrow_mut();
        if parse_msh_into(raw, &mut msh).is_err() {
            return 0;
        }
        unsafe {
            *out_meta = CMshParsedMeta {
                header: msh.header,
                num_faces: msh.num_faces,
                palette_matrix_bytes: (msh.bone_matrices_f32.len() * 4) as u32,
                palette_name_bytes: (msh.bone_names.len() * 4) as u32,
                vertex_byte_size: msh.vertex_bytes.len() as u32,
                index_byte_size: msh.index_bytes.len() as u32,
                bounds: msh.bounds,
            };
        }
        1
    })
}

/// Copies decoded `.msh` palette matrices, bone IDs, vertices, and indices from `MSH_CACHE`.
///
/// # Safety
///
/// Destination pointers must reference sufficient writable capacity matching `CMshParsedMeta`.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_copy_parsed_msh(
    out_bone_matrices: *mut f32,
    bone_matrix_floats: usize,
    out_bone_names: *mut u32,
    bone_name_count: usize,
    out_vb: *mut u8,
    vb_bytes: usize,
    out_ib: *mut u8,
    ib_bytes: usize,
) -> i32 {
    MSH_CACHE.with(|cell| {
        let msh = cell.borrow();
        if bone_matrix_floats > 0 {
            if out_bone_matrices.is_null() || bone_matrix_floats != msh.bone_matrices_f32.len() {
                return 0;
            }
            unsafe { slice::from_raw_parts_mut(out_bone_matrices, bone_matrix_floats) }
                .copy_from_slice(&msh.bone_matrices_f32);
        }
        if bone_name_count > 0 {
            if out_bone_names.is_null() || bone_name_count != msh.bone_names.len() {
                return 0;
            }
            unsafe { slice::from_raw_parts_mut(out_bone_names, bone_name_count) }.copy_from_slice(&msh.bone_names);
        }
        if vb_bytes > 0 {
            if out_vb.is_null() || vb_bytes != msh.vertex_bytes.len() {
                return 0;
            }
            unsafe { slice::from_raw_parts_mut(out_vb, vb_bytes) }.copy_from_slice(&msh.vertex_bytes);
        }
        if ib_bytes > 0 {
            if out_ib.is_null() || ib_bytes != msh.index_bytes.len() {
                return 0;
            }
            unsafe { slice::from_raw_parts_mut(out_ib, ib_bytes) }.copy_from_slice(&msh.index_bytes);
        }
        1
    })
}
