//! Deterministic trajectory, homing cutoff, yaw/mesh orientation, texture phase timers,
//! and Struct-of-Arrays (SoA) batch stepping for `TMSkillMagicArrow` and `TMSkillMeteorStorm`.
//!
//! ## Latent C++ Bugs Eliminated
//! - **Uninitialized `m_fAngle` & `m_fProgress`** (`TMSkillMagicArrow.cpp:92, 168`):
//!   [`resolve_magic_arrow_config`] computes the initial heading yaw before `TMEffectMesh`
//!   construction so neither constructor nor early `Render()` reads garbage floats.
//! - **Zero `m_dwLifeTime` division guard**: `life_time.max(1)` prevents `NaN` trajectories.

use core::f32::consts::{FRAC_PI_2, PI};

pub use crate::skill_batch_soa::SkillProjectileBatchSoA;
pub use crate::skill_meteor::{
    MeteorStormConfig, MeteorStormStepInput, MeteorStormStepOutput, MeteorVolleyEntry, compute_meteor_volley_schedule,
    resolve_meteor_storm_config, step_meteor_storm,
};

/// Resolved constructor configuration for `TMSkillMagicArrow::TMSkillMagicArrow`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagicArrowConfig {
    /// Mesh uniform horizontal/vertical scale (`m_fScaleH` / `m_fScaleV`).
    pub scale: f32,
    /// Initial yaw angle in radians (`atan2(dx, dz) - PI / 2`).
    pub initial_angle: f32,
    /// Effect mesh ID (`701`, `8`, `505`, or `504`).
    pub mesh_index: i32,
    /// Launch sound ID (`161` or `155`).
    pub sound_index: i32,
    /// Clamped lifetime in milliseconds (`1..=5000`).
    pub life_time: u32,
    /// Primary mesh `0xAARRGGBB` color (`m_dwColor`).
    pub color: u32,
    /// Secondary ground lightmap / trail `0xAARRGGBB` color (`m_dwColor2`).
    pub color2: u32,
    /// `1` when ground `TMShade` and launch sound spawn (`skill_type` not in `3..=5`).
    pub spawn_lightmap_and_sound: u8,
    /// `1` when `m_efAlphaType` uses `EF_DEFAULT` and `m_cUScroll = 0` (`skill_type` in `{3, 4}`).
    pub default_alpha_no_scroll: u8,
    /// Explicit C ABI alignment padding.
    pub pad: [u8; 2],
}

/// Input snapshot for one `TMSkillMagicArrow::FrameMove` tick.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagicArrowStepInput {
    /// Current `TimerManager::GetServerTime()` in milliseconds.
    pub server_time: u32,
    /// Spawn start timestamp (`m_dwStartTime`).
    pub start_time: u32,
    /// Clamped flight duration (`m_dwLifeTime`, `>= 1` ms).
    pub life_time: u32,
    /// Magic arrow variant (`0..=5`).
    pub skill_type: i32,
    /// `1` when homing target `m_pOwner` is still attached.
    pub has_owner: i32,
    /// Spawn start position `[x, y, z]`.
    pub start_pos: [f32; 3],
    /// Current target position `[x, y, z]`.
    pub target_pos: [f32; 3],
    /// Owner `[x_2d, y_2d]` ground coordinates (`TMObject::m_vecPosition.x/y`).
    pub owner_xy: [f32; 2],
    /// Owner terrain/model height (`TMObject::m_fHeight`).
    pub owner_height: f32,
}

/// Deterministic output from [`step_magic_arrow`].
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MagicArrowStepOutput {
    /// `1` when `progress >= 1.0` (arrow reached target and should be deleted).
    pub expired: u8,
    /// `1` when `progress > 0.30` and `m_pOwner` must detach (homing lock-off).
    pub detach_owner: u8,
    /// `1` when `skill_type` in `{3, 4}` updates `m_pEffectMesh` every tick with `+ PI` yaw.
    pub continuous_mesh_sync: u8,
    /// Explicit C ABI alignment padding.
    pub pad: u8,
    /// Active effect mesh texture index (`m_pEffectMesh->m_nTextureIndex`).
    pub texture_index: i32,
    /// Normalized flight progress (`elapsed / life_time`).
    pub progress: f32,
    /// Base arrow heading yaw angle in radians (`m_fAngle`).
    pub angle: f32,
    /// Effective mesh orientation yaw (`angle + PI` for types `3 | 4`, else `angle`).
    pub mesh_angle: f32,
    /// Updated target position `[x, y, z]`.
    pub target_pos: [f32; 3],
    /// Updated projectile world position `[x, y, z]` (with lateral sine wave for `type == 3`).
    pub pos: [f32; 3],
}

/// Resolves `TMSkillMagicArrow` constructor parameters and initial yaw angle.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skill_kinematics::resolve_magic_arrow_config;
///
/// let cfg = resolve_magic_arrow_config([0.0, 1.0, 0.0], [10.0, 1.0, 0.0], 0);
/// assert_eq!(cfg.mesh_index, 701);
/// assert_eq!(cfg.life_time, 500);
/// assert!(cfg.initial_angle.is_finite());
/// ```
pub fn resolve_magic_arrow_config(start: [f32; 3], target: [f32; 3], skill_type: i32) -> MagicArrowConfig {
    let dx = target[0] - start[0];
    let dy = target[1] - start[1];
    let dz = target[2] - start[2];
    let length = (dx * dx + dy * dy + dz * dz).sqrt();
    let initial_angle = dx.atan2(dz) - FRAC_PI_2;

    let mut scale = 0.69_f32;
    let mut mesh_index = 701_i32;
    let mut sound_index = 161_i32;
    let mut color = 0xFFAA_88FF_u32;
    let mut color2 = 0xFF44_22AA_u32;
    let mut raw_life = (50.0 * length) as u32;

    match skill_type {
        1 => {
            scale = 1.0;
            mesh_index = 8;
            sound_index = 155;
            color = 1_145_324_612;
            color2 = (-5_601_280_i32) as u32;
            raw_life = (length * 120.0) as u32;
        }
        2 => {
            scale = 1.0;
            mesh_index = 8;
            sound_index = 155;
            color = 0xFF00_4488;
            color2 = 0xFF00_1122;
            raw_life = (f64::from(length) * 200.0) as u32;
        }
        3 => {
            scale = 1.0;
            mesh_index = 505;
            color = 0xFFFF_FFFF;
            raw_life = 4000;
        }
        4 => {
            scale = 1.0;
            mesh_index = 504;
            color = 0xFFFF_FFFF;
            raw_life = 4000;
        }
        5 => {
            scale = 0.60;
            mesh_index = 8;
            sound_index = 155;
            color = 0xFF22_6644;
            color2 = 0xFF11_2211;
            raw_life = (f64::from(length) * 200.0) as u32;
        }
        _ => {}
    }

    MagicArrowConfig {
        scale,
        initial_angle,
        mesh_index,
        sound_index,
        life_time: raw_life.clamp(1, 5000),
        color,
        color2,
        spawn_lightmap_and_sound: u8::from(!matches!(skill_type, 3..=5)),
        default_alpha_no_scroll: u8::from(matches!(skill_type, 3 | 4)),
        pad: [0; 2],
    }
}

/// Resolves the animated texture frame index for `TMSkillMagicArrow::FrameMove`.
#[inline]
pub const fn eval_magic_arrow_texture(skill_type: i32, server_time: u32) -> i32 {
    match skill_type {
        1 => ((server_time % 300) / 50 + 61) as i32,
        2 | 5 => ((server_time % 300) / 50 + 101) as i32,
        3 => 97,
        4 => 200,
        _ => ((server_time % 240) / 40 + 20) as i32,
    }
}

/// Steps one `TMSkillMagicArrow::FrameMove` tick.
pub fn step_magic_arrow(inp: &MagicArrowStepInput) -> MagicArrowStepOutput {
    let texture_index = eval_magic_arrow_texture(inp.skill_type, inp.server_time);
    let safe_life = inp.life_time.max(1) as f32;
    let elapsed = inp.server_time.wrapping_sub(inp.start_time) as i32;
    let progress = (elapsed as f32) / safe_life;
    let detach_owner = u8::from(progress > 0.30 && inp.has_owner != 0);
    let still_homing = inp.has_owner != 0 && detach_owner == 0;
    let target_pos = if still_homing {
        [inp.owner_xy[0], inp.owner_height + 1.0, inp.owner_xy[1]]
    } else {
        inp.target_pos
    };
    let dx = target_pos[0] - inp.start_pos[0];
    let dz = target_pos[2] - inp.start_pos[2];
    let angle = dx.atan2(dz) - FRAC_PI_2;
    let continuous_mesh_sync = u8::from(inp.skill_type == 3 || inp.skill_type == 4);
    let mesh_angle = if continuous_mesh_sync != 0 { angle + PI } else { angle };

    if progress >= 1.0 {
        return MagicArrowStepOutput {
            expired: 1,
            detach_owner,
            continuous_mesh_sync,
            pad: 0,
            texture_index,
            progress,
            angle,
            mesh_angle,
            target_pos,
            pos: target_pos,
        };
    }

    let inv = 1.0 - progress;
    let mut pos = [
        inp.start_pos[0] * inv + target_pos[0] * progress,
        inp.start_pos[1] * inv + target_pos[1] * progress,
        inp.start_pos[2] * inv + target_pos[2] * progress,
    ];
    if inp.skill_type == 3 {
        pos[0] += (progress * 4.0 * PI).sin();
    }

    MagicArrowStepOutput {
        expired: 0,
        detach_owner,
        continuous_mesh_sync,
        pad: 0,
        texture_index,
        progress,
        angle,
        mesh_angle,
        target_pos,
        pos,
    }
}
