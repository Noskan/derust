//! C ABI FFI entrypoints connecting `TMEffectSWSwing.cpp`, `TMEffectBillBoard.cpp`,
//! `TMSkillMagicArrow.cpp`, and `TMSkillMeteorStorm.cpp` to `#![forbid(unsafe_code)]`
//! [`tmclient_vfx`] (**Wave 10 / Frente C**).
//!
//! Every `extern "C"` function validates non-null pointers and buffer capacities before
//! converting raw C pointers into bounded Rust references/slices.

use core::mem::size_of;
use std::slice;

use tmclient_vfx::billboard_soa::{BillboardStepInput, BillboardStepOutput, pack_argb_f32, step_billboard_single};
use tmclient_vfx::skill_kinematics::{
    MagicArrowConfig, MagicArrowStepInput, MagicArrowStepOutput, MeteorStormConfig, MeteorStormStepInput,
    MeteorStormStepOutput, resolve_magic_arrow_config, resolve_meteor_storm_config, step_magic_arrow,
    step_meteor_storm,
};
use tmclient_vfx::sw_swing_soa::{
    Fvf322Vertex, SW_SWING_HISTORY_LEN, SW_SWING_VERTEX_COUNT, SwSwingStepInput, SwSwingStepOutput,
    compute_sforce_fade_term, init_sw_swing_strip_vertices, resolve_sw_mix_color, step_sw_swing_ribbon,
};

const _: () = assert!(size_of::<Fvf322Vertex>() == 24);
const _: () = assert!(size_of::<SwSwingStepInput>() == 228);
const _: () = assert!(size_of::<SwSwingStepOutput>() == 12);
const _: () = assert!(size_of::<BillboardStepInput>() == 164);
const _: () = assert!(size_of::<BillboardStepOutput>() == 72);
const _: () = assert!(size_of::<MagicArrowConfig>() == 32);
const _: () = assert!(size_of::<MagicArrowStepInput>() == 56);
const _: () = assert!(size_of::<MagicArrowStepOutput>() == 44);
const _: () = assert!(size_of::<MeteorStormConfig>() == 24);
const _: () = assert!(size_of::<MeteorStormStepInput>() == 72);
const _: () = assert!(size_of::<MeteorStormStepOutput>() == 56);

/// Initializes the `32`-vertex `FVF-322` (`RDLVERTEX`, `24`B) ribbon strip for
/// `TMEffectSWSwing::TMEffectSWSwing()`, returning `1` on success or `0` on invalid bounds.
///
/// # Safety
///
/// `out_vertices` must reference at least `vertex_cap` (`>= 32`) writable `Fvf322Vertex` items.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_init_sw_swing_vertices(
    out_vertices: *mut Fvf322Vertex,
    vertex_cap: u32,
) -> i32 {
    if out_vertices.is_null() || (vertex_cap as usize) < SW_SWING_VERTEX_COUNT {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_vertices, SW_SWING_VERTEX_COUNT) };
    let mut local = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
    init_sw_swing_strip_vertices(&mut local);
    dst.copy_from_slice(&local);
    1
}

/// Evaluates `TMEffectSWSwing::FrameMove` bone-history quaternion Slerp and `32`-vertex
/// `FVF-322` triangle-strip generation, returning `1` on success or `0` on invalid arguments.
///
/// # Safety
///
/// `input` and `out_res` must be valid pointers; `mat_rot_48_f32` must reference at least
/// `rot_float_cap` (`>= 768`) readable `f32`s (`48` `4x4` matrices); `out_vertices` must
/// reference at least `vertex_cap` (`>= 32`) writable `Fvf322Vertex` elements.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_step_sw_swing(
    input: *const SwSwingStepInput,
    mat_rot_48_f32: *const f32,
    rot_float_cap: u32,
    out_vertices: *mut Fvf322Vertex,
    vertex_cap: u32,
    out_res: *mut SwSwingStepOutput,
) -> i32 {
    const NEEDED_FLOATS: usize = SW_SWING_HISTORY_LEN * 16;
    if input.is_null()
        || mat_rot_48_f32.is_null()
        || out_vertices.is_null()
        || out_res.is_null()
        || (rot_float_cap as usize) < NEEDED_FLOATS
        || (vertex_cap as usize) < SW_SWING_VERTEX_COUNT
    {
        return 0;
    }
    let rot_raw = unsafe { slice::from_raw_parts(mat_rot_48_f32, NEEDED_FLOATS) };
    let mut rot_history = [[0.0_f32; 16]; SW_SWING_HISTORY_LEN];
    for (dst_mat, src_chunk) in rot_history.iter_mut().zip(rot_raw.chunks_exact(16)) {
        dst_mat.copy_from_slice(src_chunk);
    }

    let dst_verts = unsafe { slice::from_raw_parts_mut(out_vertices, SW_SWING_VERTEX_COUNT) };
    let mut local_verts = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
    local_verts.copy_from_slice(dst_verts);

    let res = step_sw_swing_ribbon(unsafe { &*input }, &rot_history, &mut local_verts);
    if res.vertices_updated != 0 {
        dst_verts.copy_from_slice(&local_verts);
    }
    unsafe { *out_res = res };
    1
}

/// Resolves `m_cMixEffect` (`80..=144`) refine/element/sanc color without over-reading
/// `dwColMix[4]` when `mix_effect == 144`, returning `1` when active or `0` otherwise.
///
/// # Safety
///
/// `out_rgb_color` must reference a valid writable `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_resolve_sw_mix_color(mix_effect: u8, out_rgb_color: *mut u32) -> i32 {
    if out_rgb_color.is_null() {
        return 0;
    }
    match resolve_sw_mix_color(mix_effect) {
        Some(col) => {
            unsafe { *out_rgb_color = col };
            1
        }
        None => 0,
    }
}

/// Computes the `SForce` blade glow decay factor `1.0 - elapsed / duration` (`>= 0.0`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx_compute_sforce_term(sforce: i8, server_time: u32, start_time: u32) -> f32 {
    compute_sforce_fade_term(sforce, server_time, start_time)
}

/// Saturates floating-point `(a, r, g, b)` channels to `0..=255` and packs `0xAARRGGBB`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_vfx_pack_argb_f32(a: f32, r: f32, g: f32, b: f32) -> u32 {
    pack_argb_f32(a, r, g, b)
}

/// Steps one `TMEffectBillBoard::FrameMove` tick (lifetime, texture cycle, saturating fade,
/// 17-mode particle trajectory, and scale/animation pulses), returning `1` on success or `0`.
///
/// # Safety
///
/// `input` and `out_res` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_step_billboard(
    input: *const BillboardStepInput,
    out_res: *mut BillboardStepOutput,
) -> i32 {
    if input.is_null() || out_res.is_null() {
        return 0;
    }
    let res = step_billboard_single(unsafe { &*input });
    unsafe { *out_res = res };
    1
}

/// Resolves `TMSkillMagicArrow::TMSkillMagicArrow` constructor mesh, scale, colors, initial
/// yaw angle, and `[1, 5000]` clamped lifetime, returning `1` on success or `0` on null input.
///
/// # Safety
///
/// `start_xyz` and `target_xyz` must each reference `3` readable `f32` values; `out_cfg` must
/// reference a writable `MagicArrowConfig`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_init_magic_arrow(
    start_xyz: *const f32,
    target_xyz: *const f32,
    skill_type: i32,
    out_cfg: *mut MagicArrowConfig,
) -> i32 {
    if start_xyz.is_null() || target_xyz.is_null() || out_cfg.is_null() {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(start_xyz, 3) };
    let t = unsafe { slice::from_raw_parts(target_xyz, 3) };
    let cfg = resolve_magic_arrow_config([s[0], s[1], s[2]], [t[0], t[1], t[2]], skill_type);
    unsafe { *out_cfg = cfg };
    1
}

/// Steps one `TMSkillMagicArrow::FrameMove` tick (animated texture index, homing lock-off at
/// `progress > 0.30`, lateral sine wave for `type == 3`, and arrival expiry).
///
/// # Safety
///
/// `input` and `out_res` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_step_magic_arrow(
    input: *const MagicArrowStepInput,
    out_res: *mut MagicArrowStepOutput,
) -> i32 {
    if input.is_null() || out_res.is_null() {
        return 0;
    }
    let res = step_magic_arrow(unsafe { &*input });
    unsafe { *out_res = res };
    1
}

/// Resolves `TMSkillMeteorStorm::TMSkillMeteorStorm` constructor fall vector, distance, and
/// `[1, 5000]` clamped lifetime, returning `1` on success or `0` on null input.
///
/// # Safety
///
/// `raw_start_xyz` and `target_xyz` must each reference `3` readable `f32` values; `out_cfg`
/// must reference a writable `MeteorStormConfig`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_init_meteor_storm(
    raw_start_xyz: *const f32,
    target_xyz: *const f32,
    level: i32,
    out_cfg: *mut MeteorStormConfig,
) -> i32 {
    if raw_start_xyz.is_null() || target_xyz.is_null() || out_cfg.is_null() {
        return 0;
    }
    let s = unsafe { slice::from_raw_parts(raw_start_xyz, 3) };
    let t = unsafe { slice::from_raw_parts(target_xyz, 3) };
    let cfg = resolve_meteor_storm_config([s[0], s[1], s[2]], [t[0], t[1], t[2]], level);
    unsafe { *out_cfg = cfg };
    1
}

/// Steps one `TMSkillMeteorStorm::FrameMove` tick (staggered delay check, homing target update,
/// cannon level-2 fast-forward & parabolic arc, level-6 spiral, and trail cadence).
///
/// # Safety
///
/// `input` and `out_res` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_vfx_step_meteor_storm(
    input: *const MeteorStormStepInput,
    out_res: *mut MeteorStormStepOutput,
) -> i32 {
    if input.is_null() || out_res.is_null() {
        return 0;
    }
    let res = step_meteor_storm(unsafe { &*input });
    unsafe { *out_res = res };
    1
}
