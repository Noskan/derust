//! Deterministic Safe Rust charge-diffuse (`dwA | dwR | dwG | dwB` alpha-preserving) and
//! start-aura steppers for `TMEffectCharge` (`TMEffectCharge.cpp`) and `TMEffectStart`
//! (`TMEffectStart.cpp`, **Wave 13**).
//!
//! ## Mandatory Latent Bug Fix (`TMEffectCharge.cpp:164-185`)
//!
//! Legacy C++ computed `dwA = ((unsigned int)((float)m_dwA * fDif)) << 24` on lines 164 & 180
//! and then dropped `dwA` from `pVertex[i].diffuse = dwB | dwG | dwR;`, zeroing the vertex
//! alpha channel on every frame. [`step_effect_charge`] packs all four channels via saturating
//! [`pack_argb_f32`], preserving `dwA` in bits `24..31`.

use crate::billboard_soa::{LEGACY_PI, clamp_u8_from_f32, pack_argb, pack_argb_f32};

/// C ABI input for `TMEffectCharge::FrameMove` (`72` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChargeStepInput {
    /// Current `GetServerTime()`.
    pub server_time: u32,
    /// Effect start timestamp (`m_dwStartTime`).
    pub start_time: u32,
    /// Lifetime in milliseconds (`1000`).
    pub life_time: u32,
    /// Random phase seed (`m_dwRand`).
    pub rand_seed: u32,
    /// Charge variant (`0..=3`).
    pub n_type: i32,
    /// `1` when `m_pOwner != nullptr`.
    pub has_owner: i32,
    /// `1` when `m_pOwner->m_dwObjType == 3` (`TMHuman`).
    pub owner_is_human: i32,
    /// `1` when human owner is mounted (`m_cMount == 1`).
    pub owner_mounted: i32,
    /// Current effect position `[x, y, z]`.
    pub cur_pos: [f32; 3],
    /// Resolved owner position `[x, y, z]` (`m_vecSkinPos` if mounted, else `{x, height, y}`).
    pub owner_pos: [f32; 3],
    /// Base `[A, R, G, B]` color channels (`0..=255`).
    pub rgba: [u32; 4],
}

/// C ABI output from [`step_effect_charge`] (`40` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ChargeStepOutput {
    /// Updated `m_dwStartTime` (reset when `n_type == 2 && progress > 1.0`).
    pub start_time: u32,
    /// Normalized lifetime progress.
    pub progress: f32,
    /// Updated `m_fAngle`.
    pub angle: f32,
    /// Updated world position `[x, y, z]`.
    pub pos: [f32; 3],
    /// Packed `0xAARRGGBB` vertex color **preserving scaled `dwA` alpha channel**.
    pub diffuse: u32,
    /// Texture index (`57` for `n_type == 0`, else `99`).
    pub tex_index: i32,
    /// Render `m_fScaleH` for meshes `704` and `705`.
    pub scale_h: f32,
    /// `1` when `progress <= 1.0` and vertex buffers should be updated.
    pub update_vb: u8,
    /// `1` when effect expired (`progress > 1.0 && n_type != 2`).
    pub expired: u8,
    /// Explicit C ABI padding.
    pub pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<ChargeStepInput>() == 72);
const _: () = assert!(core::mem::size_of::<ChargeStepOutput>() == 40);

/// Steps `TMEffectCharge::FrameMove`, preserving `dwA` in `dwA | dwR | dwG | dwB` (`Bug #3` fix).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::{ChargeStepInput, step_effect_charge};
///
/// let inp = ChargeStepInput {
///     server_time: 1500,
///     start_time: 1000,
///     life_time: 1000,
///     n_type: 1,
///     rgba: [200, 100, 50, 25],
///     ..ChargeStepInput::default()
/// };
/// let out = step_effect_charge(&inp);
/// assert_eq!(out.expired, 0);
/// assert_eq!((out.diffuse >> 24) & 0xFF, 200);
/// ```
pub fn step_effect_charge(inp: &ChargeStepInput) -> ChargeStepOutput {
    let base_scale = if inp.has_owner != 0 && inp.owner_is_human != 0 {
        1.8
    } else {
        1.0
    };
    let scale_h = if inp.n_type == 3 {
        1.4 * base_scale
    } else {
        0.8 * base_scale
    };
    let tex_index = if inp.n_type == 0 { 57 } else { 99 };
    let progress = if inp.life_time != 0 {
        (inp.server_time.wrapping_sub(inp.start_time) as f32) / (inp.life_time as f32)
    } else {
        0.0
    };
    if progress > 1.0 {
        return if inp.n_type == 2 {
            ChargeStepOutput {
                start_time: inp.server_time,
                progress,
                pos: inp.cur_pos,
                tex_index,
                scale_h,
                ..ChargeStepOutput::default()
            }
        } else {
            ChargeStepOutput {
                start_time: inp.start_time,
                progress,
                pos: inp.cur_pos,
                tex_index,
                scale_h,
                expired: 1,
                ..ChargeStepOutput::default()
            }
        };
    }
    let f_dif = (progress * LEGACY_PI).sin().abs();
    let mut pos = if inp.has_owner != 0 {
        let mut p = inp.owner_pos;
        if inp.n_type == 3 {
            p[1] += f_dif;
        }
        p
    } else {
        inp.cur_pos
    };
    if inp.n_type == 1 {
        pos[1] += progress;
    }
    let diffuse = pack_argb_f32(
        inp.rgba[0] as f32 * f_dif,
        inp.rgba[1] as f32 * f_dif,
        inp.rgba[2] as f32 * f_dif,
        inp.rgba[3] as f32 * f_dif,
    );
    let half_dif = (progress * LEGACY_PI * 0.5).sin().abs();
    let phase = ((inp.rand_seed.wrapping_add(inp.start_time)) % 10) as f32 / 10.0;
    let angle = half_dif * LEGACY_PI * 6.0 + phase;
    ChargeStepOutput {
        start_time: inp.start_time,
        progress,
        angle,
        pos,
        diffuse,
        tex_index,
        scale_h,
        update_vb: 1,
        expired: 0,
        pad: [0; 2],
    }
}

/// C ABI input for `TMEffectStart::FrameMove` & `Render` (`48` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub n_type: i32,
    pub has_owner: i32,
    pub owner_mounted: i32,
    pub cur_pos: [f32; 3],
    pub owner_pos: [f32; 3],
}

/// C ABI output for `TMEffectStart::FrameMove` & `Render` (`40` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StartStepOutput {
    pub progress: f32,
    pub angle: f32,
    pub scale_h: f32,
    pub scale_v: f32,
    pub pos: [f32; 3],
    pub diffuse: u32,
    pub tex_index: i32,
    pub use_angle: u8,
    pub update_vb: u8,
    pub expired: u8,
    pub pad: u8,
}

const _: () = assert!(core::mem::size_of::<StartStepInput>() == 48);
const _: () = assert!(core::mem::size_of::<StartStepOutput>() == 40);

/// Struct wrapper around [`step_effect_start`] for C ABI FFI.
#[inline]
pub fn step_effect_start_struct(inp: &StartStepInput) -> StartStepOutput {
    step_effect_start(
        inp.server_time,
        inp.start_time,
        inp.life_time,
        inp.n_type,
        inp.has_owner,
        inp.owner_mounted,
        inp.cur_pos,
        inp.owner_pos,
    )
}

/// Evaluates `TMEffectStart::FrameMove` & `Render` parameters (`TMEffectStart.cpp`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::step_effect_start;
///
/// let out = step_effect_start(2500, 1000, 3000, 5, 0, 0, [1.0, 2.0, 3.0], [0.0; 3]);
/// assert_eq!(out.tex_index, 152);
/// assert_eq!(out.use_angle, 1);
/// assert_eq!(out.diffuse & 0xFF, 255);
/// ```
#[allow(clippy::too_many_arguments)]
pub fn step_effect_start(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    n_type: i32,
    has_owner: i32,
    owner_mounted: i32,
    cur_pos: [f32; 3],
    owner_pos: [f32; 3],
) -> StartStepOutput {
    let tex_index = match n_type {
        2 => 54,
        3 => 20,
        4 => 51,
        5 => 152,
        _ => n_type.saturating_add(51),
    };
    let use_angle = u8::from(matches!(n_type, 0 | 2 | 3 | 4 | 5));
    let dt = server_time.wrapping_sub(start_time);
    let progress = if life_time != 0 {
        (dt as f32) / (life_time as f32)
    } else {
        ((dt % 2000) as f32) / 2000.0
    };
    if progress > 1.0 {
        return StartStepOutput {
            progress,
            pos: cur_pos,
            tex_index,
            use_angle,
            expired: u8::from(life_time != 0),
            ..StartStepOutput::default()
        };
    }
    let f_dif = (progress * LEGACY_PI).sin().abs();
    let uc = clamp_u8_from_f32(255.0 * f_dif);
    let diffuse = pack_argb(0, uc, uc, uc);
    let (scale_h, scale_v) = match n_type {
        1 => {
            let s = progress * 0.7 + 0.2;
            (s, s)
        }
        4 => {
            let rest = if owner_mounted != 0 { 0.69 } else { 0.3 };
            let s = f_dif * rest + 0.7;
            (s, s)
        }
        5 => (f_dif * 0.5 + 0.3, f_dif * 0.9 + 0.5),
        _ => {
            let s = f_dif * 0.5 + 0.5;
            (s, s)
        }
    };
    let pos = if has_owner != 0 { owner_pos } else { cur_pos };
    StartStepOutput {
        progress,
        angle: progress * LEGACY_PI,
        scale_h,
        scale_v,
        pos,
        diffuse,
        tex_index,
        use_angle,
        update_vb: 1,
        expired: 0,
        pad: 0,
    }
}
