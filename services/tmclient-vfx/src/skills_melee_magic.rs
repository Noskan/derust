//! Deterministic Safe Rust melee, shield, beam, and projectile skill kinematics for
//! `TMSkillMagicShield`, `TMSkillDoubleSwing`, `TMSkillJudgement`, `TMSkillFreezeBlade`,
//! `TMSkillIceSpear`, `TMSkillSlowSlash`, `TMSkillThunderBolt`, `TMSkillBash`,
//! `TMSKillLusterFurnish`, `TMSkillFlash`, and `TMSkillSnow` (**Wave 13**).
//!
//! ## Mandatory Latent C++ Bugs Fixed
//!
//! 1. **`TMSkillMagicShield.cpp:18-19`**: Constructor wrote
//!    `m_vecPosition = { m_pOwner->m_vecPosition.x, m_pOwner->m_fHeight, m_vecPosition.y }`,
//!    reading `this->m_vecPosition.y` (`0.0f`) instead of `m_pOwner->m_vecPosition.y`.
//!    [`resolve_magic_shield_spawn_pos`] maps `[owner_xy[0], owner_height, owner_xy[1]]`.
//! 2. **`TMSkillDoubleSwing.cpp:36-69, 167, 253`**: When `m_nLevel` was outside `0..=4`,
//!    `m_pLightMap` stayed `nullptr` and crashed on `AddChild` / `RenderUnder()` / `SetPosition()`.
//!    [`resolve_double_swing_config`] guards `(0..=4).contains(&level)` via `has_lightmap`.

use core::f32::consts::FRAC_PI_2;

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};
use crate::effect_mesh_soa::calc_distance_lifetime;

pub use crate::skills_projectiles_beams::{
    FreezeBladeStepInput, FreezeBladeStepOutput, IceSpearStepInput, IceSpearStepOutput, SlowSlashStepInput,
    SlowSlashStepOutput, resolve_thunder_bolt_colors, step_freeze_blade, step_ice_spear, step_luster_furnish,
    step_skill_bash, step_skill_snow_noop, step_slow_slash,
};

/// Canonical 4-pillar X/Z half-meter offsets (`nX = [-2, 0, -1, -1]`, `nY = [0, -1, 0, -1]`)
/// shared by `TMSkillFlash`, `TMSkillHolyTouch`, and `TMEffectLevelUp`.
pub const QUAD_PILLAR_XZ: [[f32; 2]; 4] = [[-1.0, 0.0], [0.0, -0.5], [-0.5, 0.0], [-0.5, -0.5]];

/// Resolves initial `TMSkillMagicShield` 3D world position, fixing the self-referential
/// `this->m_vecPosition.y` (`0.0`) bug in `TMSkillMagicShield.cpp:19`.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skills_melee_magic::resolve_magic_shield_spawn_pos;
///
/// assert_eq!(resolve_magic_shield_spawn_pos(1, [124.5, 338.25], 2.75), [124.5, 2.75, 338.25]);
/// assert_eq!(resolve_magic_shield_spawn_pos(0, [124.5, 338.25], 2.75), [0.0, 0.0, 0.0]);
/// ```
#[inline]
pub const fn resolve_magic_shield_spawn_pos(has_owner: i32, owner_xy: [f32; 2], owner_height: f32) -> [f32; 3] {
    if has_owner != 0 {
        [owner_xy[0], owner_height, owner_xy[1]]
    } else {
        [0.0, 0.0, 0.0]
    }
}

/// C ABI input for `TMSkillMagicShield::FrameMove` (`60` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagicShieldStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub visible_time: u32,
    pub n_type: i32,
    pub has_owner: i32,
    pub cur_pos: [f32; 3],
    pub owner_pos: [f32; 3],
    pub rgba: [u32; 4],
}

/// C ABI output from [`step_magic_shield`] (`40` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagicShieldStepOutput {
    pub progress: f32,
    pub angle: f32,
    pub pos: [f32; 3],
    pub diffuse: u32,
    pub mesh_idx1: i32,
    pub mesh_idx2: i32,
    pub tex_index: i32,
    pub hide_now: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<MagicShieldStepInput>() == 60);
const _: () = assert!(core::mem::size_of::<MagicShieldStepOutput>() == 40);

/// Evaluates `TMSkillMagicShield::FrameMove` (`client/src/skills/TMSkillMagicShield.cpp`).
pub fn step_magic_shield(inp: &MagicShieldStepInput) -> MagicShieldStepOutput {
    let dt = inp.server_time.wrapping_sub(inp.start_time) as i32;
    let progress = (dt as f32) / (inp.visible_time.max(1) as f32);
    let tex_index = match inp.n_type {
        0 => 57,
        1 => 45,
        4 => 202,
        _ => 99,
    };
    let (mesh_idx1, mesh_idx2) = if inp.n_type == 4 { (501, 502) } else { (704, 705) };
    if progress > 1.0 {
        return MagicShieldStepOutput {
            progress,
            pos: inp.cur_pos,
            mesh_idx1,
            mesh_idx2,
            tex_index,
            hide_now: 1,
            ..MagicShieldStepOutput::default()
        };
    }
    let mut pos = if inp.has_owner != 0 { inp.owner_pos } else { inp.cur_pos };
    let mut f_dif = (progress * LEGACY_PI).sin().abs();
    if inp.n_type == 2 {
        pos[1] -= 0.3;
    } else if inp.n_type == 3 {
        pos[1] += f_dif;
    } else if inp.n_type == 4 {
        f_dif *= 0.5;
    }
    let a = if inp.n_type == 4 {
        inp.rgba[0] as f32 * f_dif
    } else {
        0.0
    };
    let diffuse = pack_argb_f32(
        a,
        inp.rgba[1] as f32 * f_dif,
        inp.rgba[2] as f32 * f_dif,
        inp.rgba[3] as f32 * f_dif,
    );
    MagicShieldStepOutput {
        progress,
        angle: progress * LEGACY_PI * 2.0,
        pos,
        diffuse,
        mesh_idx1,
        mesh_idx2,
        tex_index,
        hide_now: 0,
        pad: [0; 3],
    }
}

/// C ABI constructor configuration for `TMSkillDoubleSwing` (`32` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DoubleSwingConfig {
    pub life_time: u32,
    pub mesh_index: i32,
    pub shade_size: i32,
    pub shade_color: u32,
    pub vertex_color: u32,
    pub mesh_scale_h: f32,
    pub mesh_scale_v: f32,
    pub has_lightmap: u8,
    pub spawn_center_flares: u8,
    pub pad: [u8; 2],
}

/// C ABI per-tick input for `TMSkillDoubleSwing::FrameMove` (`60` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DoubleSwingStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub old_time: u32,
    pub level: i32,
    pub has_owner: i32,
    pub start_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub owner_xhy: [f32; 3],
}

/// C ABI output from [`step_double_swing`] (`40` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DoubleSwingStepOutput {
    pub progress: f32,
    pub angle: f32,
    pub angle2: f32,
    pub target_pos: [f32; 3],
    pub pos: [f32; 3],
    pub detach_owner: u8,
    pub expired: u8,
    pub spawn_trail: u8,
    pub pad: u8,
}

const _: () = assert!(core::mem::size_of::<DoubleSwingConfig>() == 32);
const _: () = assert!(core::mem::size_of::<DoubleSwingStepInput>() == 60);
const _: () = assert!(core::mem::size_of::<DoubleSwingStepOutput>() == 40);

/// Resolves `TMSkillDoubleSwing` parameters with a safe `0..=4` `has_lightmap` bounds guard (`Bug #2a` fix).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skills_melee_magic::resolve_double_swing_config;
///
/// assert_eq!(resolve_double_swing_config([0.0; 3], [5.0, 0.0, 0.0], 2).has_lightmap, 1);
/// assert_eq!(resolve_double_swing_config([0.0; 3], [5.0, 0.0, 0.0], 7).has_lightmap, 0);
/// assert_eq!(resolve_double_swing_config([0.0; 3], [5.0, 0.0, 0.0], -1).has_lightmap, 0);
/// ```
pub fn resolve_double_swing_config(start: [f32; 3], target: [f32; 3], level: i32) -> DoubleSwingConfig {
    let life_time = calc_distance_lifetime(start, target, 300, 5000);
    let (has_lightmap, shade_size, shade_color) = match level {
        0 => (1, 3, 0x0000_5533),
        1 => (1, 5, 0x0077_0000),
        2 => (1, 3, 0x0000_3355),
        3 => (1, 3, 0x0055_3355),
        4 => (1, 0, 0x0077_0000),
        _ => (0, 0, 0),
    };
    let (mesh_scale_h, mesh_scale_v) = match level {
        0 => (1.5, 1.5),
        1 => (5.0, 2.0),
        4 => (5.8, 3.0),
        _ => (1.0, 1.0),
    };
    let vertex_color = match level {
        1 => 0xFFFF_0000,
        4 => 0xFFDD_4400,
        _ => 0xFFAA_AAAA,
    };
    DoubleSwingConfig {
        life_time,
        mesh_index: if level == 2 { 12 } else { 702 },
        shade_size,
        shade_color,
        vertex_color,
        mesh_scale_h,
        mesh_scale_v,
        has_lightmap,
        spawn_center_flares: u8::from(level == 2 || level == 3),
        pad: [0; 2],
    }
}

/// Steps `TMSkillDoubleSwing::FrameMove` (`client/src/skills/TMSkillDoubleSwing.cpp`).
pub fn step_double_swing(inp: &DoubleSwingStepInput) -> DoubleSwingStepOutput {
    let progress = (inp.server_time.wrapping_sub(inp.start_time) as f32) / (inp.life_time.max(1) as f32);
    let detach_owner = u8::from(progress > 0.5 && inp.has_owner != 0);
    let target_pos = if inp.has_owner != 0 && detach_owner == 0 {
        [inp.owner_xhy[0], inp.owner_xhy[1] + 1.0, inp.owner_xhy[2]]
    } else {
        inp.target_pos
    };
    let d = [
        target_pos[0] - inp.start_pos[0],
        target_pos[1] - inp.start_pos[1],
        target_pos[2] - inp.start_pos[2],
    ];
    let angle = d[0].atan2(d[2]) - FRAC_PI_2;
    let angle2 = if inp.level == 2 {
        ((inp.server_time % 1000) as f32 * LEGACY_PI * 2.0) / 1000.0
    } else {
        0.0
    };
    if (inp.level == 4 && progress > 0.5) || progress >= 1.0 {
        return DoubleSwingStepOutput {
            progress,
            angle,
            angle2,
            target_pos,
            pos: target_pos,
            detach_owner,
            expired: 1,
            ..DoubleSwingStepOutput::default()
        };
    }
    let mult = if inp.level == 4 { 2.0 } else { 3.0 };
    let inv = 1.0 - progress;
    let pos = [
        inp.start_pos[0] * inv + (target_pos[0] + d[0] * mult) * progress,
        inp.start_pos[1] * inv + (target_pos[1] + d[1] * mult) * progress,
        inp.start_pos[2] * inv + (target_pos[2] + d[2] * mult) * progress,
    ];
    let spawn_trail = u8::from(inp.level != 3 && inp.server_time.wrapping_sub(inp.old_time) > 100);
    DoubleSwingStepOutput {
        progress,
        angle,
        angle2,
        target_pos,
        pos,
        detach_owner,
        expired: 0,
        spawn_trail,
        pad: 0,
    }
}

/// Returns `1` when `TMSkillJudgement` integer-ratio expiry `(dt / life_time) > 1` triggers.
#[inline]
pub fn step_judgement_expired(server_time: u32, start_time: u32, life_time: u32) -> u8 {
    u8::from((server_time.wrapping_sub(start_time) / life_time.max(1)) > 1)
}
