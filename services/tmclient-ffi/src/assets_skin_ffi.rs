//! C ABI FFI bindings connecting `MeshManager.cpp` (quaternion batch conversion)
//! and `TMSkinMesh.cpp` (`FrameMove`, `MantleException`, `God2Exception`, `SetCostume`)
//! to `#![forbid(unsafe_code)]` `tmclient-assets`.

use std::ffi::CStr;
use std::os::raw::c_char;
use std::slice;

use tmclient_assets::bone_ani::quat_from_d3d_matrix;
use tmclient_assets::skin_resolver::{
    SkinFrameParams, SkinFrameTick, apply_costume_override, compute_skin_frame_tick, is_god2_exception,
    is_mantle_exception,
};

/// Batch converts `count` Direct3D9 `4x4` `f32` matrices into `[qx, qy, qz, qw]` quaternions.
///
/// # Safety
///
/// `matrices_f32` must reference `count * 16` readable floats and `out_quats_f32` `count * 4`
/// writable floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_quat_batch_from_matrices(
    matrices_f32: *const f32,
    out_quats_f32: *mut f32,
    count: usize,
) {
    if matrices_f32.is_null() || out_quats_f32.is_null() || count == 0 {
        return;
    }
    let mats = unsafe { slice::from_raw_parts(matrices_f32, count * 16) };
    let quats = unsafe { slice::from_raw_parts_mut(out_quats_f32, count * 4) };
    for (m16, q4) in mats.as_chunks::<16>().0.iter().zip(quats.as_chunks_mut::<4>().0) {
        *q4 = quat_from_d3d_matrix(m16);
    }
}

/// Safe `TMSkinMesh::FrameMove` tick calculator (`1` if valid and `out_tick` written, else `0`).
///
/// # Safety
///
/// `out_tick` must reference a valid writable `SkinFrameTick`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_compute_skin_frame_tick(
    params: SkinFrameParams,
    out_tick: *mut SkinFrameTick,
) -> i32 {
    if out_tick.is_null() {
        return 0;
    }
    if let Some(tick) = compute_skin_frame_tick(params) {
        unsafe { *out_tick = tick };
        1
    } else {
        0
    }
}

/// C ABI wrapper for [`is_mantle_exception`] (`TMSkinMesh::MantleException`).
///
/// # Safety
///
/// `texture` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_is_mantle_exception(texture: *const c_char) -> i32 {
    if texture.is_null() {
        return 0;
    }
    let s = unsafe { CStr::from_ptr(texture).to_string_lossy() };
    i32::from(is_mantle_exception(&s))
}

/// C ABI wrapper for [`is_god2_exception`] (`TMSkinMesh::God2Exception`).
///
/// # Safety
///
/// `ani_name` must be null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_is_god2_exception(ani_name: *const c_char, part_index: i32) -> i32 {
    if ani_name.is_null() || part_index < 0 {
        return 0;
    }
    let s = unsafe { CStr::from_ptr(ani_name).to_string_lossy() };
    i32::from(is_god2_exception(&s, part_index as u32))
}

/// C ABI wrapper for [`apply_costume_override`] (`TMSkinMesh::SetCostume`).
///
/// # Safety
///
/// `cos_step` must reference a valid `i32`, `tex_buf` `tex_cap` writable bytes (NUL-terminated),
/// and `msh_buf` `msh_cap` writable bytes (NUL-terminated).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_apply_costume(
    cos_type: i32,
    cos_step: *mut i32,
    tex_buf: *mut c_char,
    tex_cap: usize,
    msh_buf: *mut c_char,
    msh_cap: usize,
) {
    if cos_step.is_null() || tex_buf.is_null() || msh_buf.is_null() || tex_cap < 2 || msh_cap < 2 {
        return;
    }
    let mut tex = unsafe { CStr::from_ptr(tex_buf).to_string_lossy().into_owned() };
    let mut msh = unsafe { CStr::from_ptr(msh_buf).to_string_lossy().into_owned() };
    let step_ref = unsafe { &mut *cos_step };
    apply_costume_override(cos_type, step_ref, &mut tex, &mut msh);

    let tb = tex.as_bytes();
    let tlen = tb.len().min(tex_cap - 1);
    let tdst = unsafe { slice::from_raw_parts_mut(tex_buf.cast::<u8>(), tex_cap) };
    tdst[..tlen].copy_from_slice(&tb[..tlen]);
    tdst[tlen] = 0;

    let mb = msh.as_bytes();
    let mlen = mb.len().min(msh_cap - 1);
    let mdst = unsafe { slice::from_raw_parts_mut(msh_buf.cast::<u8>(), msh_cap) };
    mdst[..mlen].copy_from_slice(&mb[..mlen]);
    mdst[mlen] = 0;
}
