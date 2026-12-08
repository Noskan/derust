//! Pure Safe Rust kinematics, cosine color fades, and safe level-palette resolution for
//! `TMEffectSkinMesh` (`client/src/effects/TMEffectSkinMesh.cpp`, **Wave 13**).
//!
//! Fixes two latent C++ bugs in `TMEffectSkinMesh.cpp`:
//! - **Out-of-bounds static palette read (`lines 329, 392`)**: `dwCol[m_nLevel]` indexed a
//!   3-element array with unchecked `m_nLevel` (`0..=6`); [`resolve_skin_poison_color`] clamps
//!   out-of-range levels safely into `0..=2`.
//! - **Self-referential Z typo (`line 519`, motion type `6`)**: computed
//!   `{ m_pOwner->m_vecPosition.x, m_pOwner->m_fHeight, this->m_vecPosition.y } - m_vecStartPos`
//!   instead of `m_pOwner->m_vecPosition.y`.

use core::f32::consts::FRAC_PI_2;

use crate::billboard_soa::LEGACY_PI;

const LEGACY_TAU: f32 = 6.283_185_5;
const SKIN_POISON_PALETTE: [u32; 3] = [0xFFFF_AA00, 0xFFFF_0000, 0xFFFF_AAFF];

/// Computes `((|target - start| as u32) * ms_per_unit).clamp(1, max_ms)` for distance-scaled VFX
/// lifetimes (`TMEffectSkinMesh`, `TMSkillDoubleSwing`, and `TMSkillIceSpear`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::calc_distance_lifetime;
///
/// assert_eq!(calc_distance_lifetime([0.0, 0.0, 0.0], [0.0, 0.0, 0.0], 200, 5000), 1);
/// assert_eq!(calc_distance_lifetime([0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 200, 5000), 1000);
/// assert_eq!(calc_distance_lifetime([0.0, 0.0, 0.0], [99.0, 0.0, 0.0], 300, 5000), 5000);
/// ```
#[inline]
pub fn calc_distance_lifetime(start: [f32; 3], target: [f32; 3], ms_per_unit: u32, max_ms: u32) -> u32 {
    let (dx, dy, dz) = (target[0] - start[0], target[1] - start[1], target[2] - start[2]);
    let dist_u32 = (dx * dx + dy * dy + dz * dz).sqrt().max(0.0) as u32;
    dist_u32.saturating_mul(ms_per_unit).clamp(1, max_ms.max(1))
}

/// Resolves `TMSkillPoison` trail color for `TMEffectSkinMesh` motions `2` and `4` (`0..=2` clamped).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::resolve_skin_poison_color;
///
/// assert_eq!(resolve_skin_poison_color(0), 0xFFFF_AA00);
/// assert_eq!(resolve_skin_poison_color(6), 0xFFFF_AAFF);
/// ```
#[inline]
pub fn resolve_skin_poison_color(level: i32) -> u32 {
    SKIN_POISON_PALETTE[level.clamp(0, 2) as usize]
}

/// Resolves secondary `SetVecMantua` slot (`2`, `3`, or `4`) in `TMEffectSkinMesh::InitObject`.
#[inline]
pub const fn resolve_skin_mesh2_mantua(skin_mesh_type: i32, look2_mesh0: i32) -> i32 {
    if skin_mesh_type == 20 && look2_mesh0 == 7 {
        4
    } else if skin_mesh_type == 20 {
        3
    } else {
        2
    }
}

/// C ABI input snapshot for one `TMEffectSkinMesh::FrameMove` tick (`156` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkinMeshStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub motion_type: i32,
    pub fade_mode: i32,
    pub level: i32,
    pub has_owner: i32,
    pub cur_pos_2d: [f32; 2],
    pub cur_height: f32,
    pub cur_angle: f32,
    pub start_angle: f32,
    pub start_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub start_rgb: [f32; 3],
    pub end_rgb: [f32; 3],
    pub cur_rgb: [f32; 3],
    pub cur_skin_scale: f32,
    pub owner_xy: [f32; 2],
    pub owner_height: f32,
    pub owner_angle: f32,
    pub owner_scale: f32,
    pub owner_temp1: [f32; 3],
    pub owner_temp2: [f32; 3],
}

/// C ABI deterministic output from [`step_effect_skin_mesh`] (`64` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkinMeshStepOutput {
    pub start_time: u32,
    pub pos_2d: [f32; 2],
    pub height: f32,
    pub angle: f32,
    pub target_pos: [f32; 3],
    pub color_rgb: [f32; 3],
    pub skin_scale: f32,
    pub skin_fps: u32,
    pub ani_slot: i32,
    pub poison_color: u32,
    pub waiting_delay: u8,
    pub expired: u8,
    pub spawn_poison: u8,
    pub update_skin_scale: u8,
}

const _: () = assert!(core::mem::size_of::<SkinMeshStepInput>() == 156);
const _: () = assert!(core::mem::size_of::<SkinMeshStepOutput>() == 64);

/// Evaluates one deterministic `TMEffectSkinMesh::FrameMove` tick across all 10 motion modes.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::{SkinMeshStepInput, step_effect_skin_mesh};
///
/// let inp = SkinMeshStepInput {
///     server_time: 1500,
///     start_time: 1000,
///     life_time: 1000,
///     motion_type: 6,
///     has_owner: 1,
///     start_pos: [10.0, 1.0, 10.0],
///     target_pos: [10.0, 1.0, 10.0],
///     owner_xy: [10.0, 20.0],
///     owner_height: 1.0,
///     cur_rgb: [1.0, 1.0, 1.0],
///     ..SkinMeshStepInput::default()
/// };
/// let out = step_effect_skin_mesh(&inp);
/// assert_eq!(out.expired, 0);
/// assert!((out.pos_2d[1] - 15.0).abs() < 1e-4);
/// ```
pub fn step_effect_skin_mesh(inp: &SkinMeshStepInput) -> SkinMeshStepOutput {
    let start_time = if inp.start_time == 0 {
        inp.server_time
    } else {
        inp.start_time
    };
    let mut out = SkinMeshStepOutput {
        start_time,
        pos_2d: inp.cur_pos_2d,
        height: inp.cur_height,
        angle: inp.cur_angle,
        target_pos: inp.target_pos,
        color_rgb: inp.cur_rgb,
        skin_scale: inp.cur_skin_scale,
        ani_slot: -1,
        ..SkinMeshStepOutput::default()
    };
    if inp.server_time < start_time {
        out.waiting_delay = 1;
        return out;
    }
    let dt = inp.server_time - start_time;
    if inp.life_time != 0 && (dt > inp.life_time || dt > 10_000) {
        out.expired = 1;
        return out;
    }
    let progress = if inp.life_time != 0 {
        (dt as f32) / (inp.life_time as f32)
    } else {
        1.0
    };
    if progress < 0.01 {
        return out;
    }
    if inp.life_time != 0 {
        if inp.fade_mode == 1 {
            let w = (progress * LEGACY_PI * 0.5).cos();
            out.color_rgb = [inp.start_rgb[0] * w, inp.start_rgb[1] * w, inp.start_rgb[2] * w];
        } else if inp.fade_mode == 2 {
            let w0 = (progress * LEGACY_PI * 0.5).cos();
            let w1 = ((1.0 - progress) * LEGACY_PI * 0.5).cos();
            out.color_rgb = [
                inp.start_rgb[0] * w0 + inp.end_rgb[0] * w1,
                inp.start_rgb[1] * w0 + inp.end_rgb[1] * w1,
                inp.start_rgb[2] * w0 + inp.end_rgb[2] * w1,
            ];
        }
    }
    if progress < 1.0 && inp.has_owner != 0 {
        out.target_pos = [inp.owner_xy[0], inp.owner_height, inp.owner_xy[1]];
    }
    apply_skin_motion(inp, dt, progress, &mut out);
    out
}

fn apply_skin_motion(inp: &SkinMeshStepInput, dt: u32, progress: f32, out: &mut SkinMeshStepOutput) {
    match inp.motion_type {
        1 => out.height = (dt as f32) / 1000.0 + inp.start_pos[1],
        2 => {
            let (dx, dz) = if inp.has_owner != 0 {
                (inp.owner_xy[0] - inp.start_pos[0], inp.owner_xy[1] - inp.start_pos[2])
            } else {
                (
                    out.target_pos[0] - inp.start_pos[0],
                    out.target_pos[2] - inp.start_pos[2],
                )
            };
            out.angle = dx.atan2(dz) + FRAC_PI_2;
            if progress < 1.0 {
                let inv = 1.0 - progress;
                out.pos_2d = [
                    inp.start_pos[0] * inv + out.target_pos[0] * progress,
                    inp.start_pos[2] * inv + out.target_pos[2] * progress,
                ];
                out.height = inp.start_pos[1] * inv + out.target_pos[1] * progress;
                out.spawn_poison = 1;
                out.poison_color = resolve_skin_poison_color(inp.level);
            }
            out.skin_fps = if inp.level != 0 { 4 } else { 5 };
            out.ani_slot = if inp.level != 0 { 3 } else { 2 };
        }
        3 => {
            let ang = ((dt % 1000) as f32 * LEGACY_TAU / 1000.0) + inp.start_angle;
            if inp.has_owner != 0 {
                out.pos_2d = [ang.cos() + inp.owner_xy[0], ang.sin() + inp.owner_xy[1]];
                out.height = inp.owner_height + 0.5;
            } else {
                out.pos_2d = [ang.cos() + inp.start_pos[0], ang.sin() + inp.start_pos[2]];
                out.height = 0.5 * (inp.start_pos[1] + out.target_pos[1]);
            }
            out.spawn_poison = 1;
            out.poison_color = 0xFFFF_0000;
            out.skin_fps = 5;
            out.ani_slot = 3;
        }
        4 => {
            out.angle = (out.target_pos[0] - inp.start_pos[0]).atan2(out.target_pos[2] - inp.start_pos[2]) + FRAC_PI_2;
            if progress < 1.0 {
                let phase = dt.wrapping_add((inp.start_pos[0] * 100.0) as i32 as u32) % 1000;
                let orb = ((phase as f32) * LEGACY_TAU / 1000.0) + inp.start_angle;
                let inv = 1.0 - progress;
                out.pos_2d = [
                    orb.cos() * 0.2 + inp.start_pos[0] * inv + out.target_pos[0] * progress,
                    orb.sin() * 0.2 + inp.start_pos[2] * inv + out.target_pos[2] * progress,
                ];
                out.height = inp.start_pos[1] * inv + out.target_pos[1] * progress;
                out.spawn_poison = 1;
                out.poison_color = resolve_skin_poison_color(inp.level);
            }
            out.skin_fps = 5;
            out.ani_slot = 2;
        }
        5 | 7 => {
            if inp.has_owner != 0 {
                let phase = dt.wrapping_add((inp.start_pos[0] * 100.0) as i32 as u32) % 1000;
                let mut p_ang = (phase as f32) * LEGACY_TAU / 1000.0;
                let (h_human, f_off) = if inp.motion_type == 7 {
                    p_ang += LEGACY_PI / 6.0;
                    (1.9, LEGACY_PI * 0.25)
                } else {
                    (2.0, 0.0)
                };
                let back = inp.owner_angle - LEGACY_PI - f_off;
                out.pos_2d = [
                    back.cos() * 0.3 + inp.owner_xy[0] + p_ang.cos() * 0.1,
                    back.sin() * 0.3 + inp.owner_xy[1] + p_ang.sin() * 0.1,
                ];
                out.height = h_human * inp.owner_scale + inp.owner_height + (p_ang + f_off).sin() * 0.05;
                out.angle = inp.owner_angle;
                out.skin_fps = if inp.motion_type == 5 {
                    if (4..=6).contains(&inp.level) {
                        10
                    } else if inp.level == 3 {
                        5
                    } else {
                        0
                    }
                } else {
                    4
                };
                out.ani_slot = if inp.motion_type == 5 { 2 } else { 3 };
            }
        }
        6 => {
            let (dx, dz) = if inp.has_owner != 0 {
                (inp.owner_xy[0] - inp.start_pos[0], inp.owner_xy[1] - inp.start_pos[2])
            } else {
                (
                    out.target_pos[0] - inp.start_pos[0],
                    out.target_pos[2] - inp.start_pos[2],
                )
            };
            out.angle = dx.atan2(dz) + FRAC_PI_2;
            if progress < 1.0 {
                let inv = 1.0 - progress;
                out.pos_2d = [
                    inp.start_pos[0] * inv + out.target_pos[0] * progress,
                    inp.start_pos[2] * inv + out.target_pos[2] * progress,
                ];
                out.height = inp.start_pos[1] * inv + out.target_pos[1] * progress;
            }
        }
        8 => out.height = inp.start_pos[1] - (dt as f32) * 0.002,
        9 => {
            if progress < 1.0 {
                out.height = (1.0 - progress) * 3.0 + inp.start_pos[1];
            }
        }
        10 => {
            if inp.has_owner != 0 {
                out.pos_2d = [
                    0.5 * (inp.owner_temp1[0] + inp.owner_temp2[0]),
                    0.5 * (inp.owner_temp1[2] + inp.owner_temp2[2]),
                ];
                out.height = inp.owner_temp1[1];
                out.angle = inp.owner_angle;
            }
            let limit = 0.569_99_f32;
            if progress > limit {
                let w = (((progress - limit) * LEGACY_PI) / ((1.0 - limit) * 2.0)).cos();
                for c in &mut out.color_rgb {
                    *c *= w;
                }
                out.skin_scale = (progress - limit) + 1.0;
                out.update_skin_scale = 1;
            }
            out.skin_fps = 15_u32.saturating_mul(inp.life_time) / 1000;
            out.ani_slot = 2;
        }
        _ => {}
    }
}
