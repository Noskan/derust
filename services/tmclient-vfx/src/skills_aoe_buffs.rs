//! Deterministic Safe Rust AoE, fire, portal, aura, and buff skill kinematics for
//! `TMSkillExplosion2`, `TMSkillFire`, `TMSkillSpChange`, `TMSkillTownPortal`,
//! `TMSkillHolyTouch`, `TMSkillHaste`, `TMSkillSpeedUp`, `TMSkillCure`, `TMSkillHeal`,
//! `TMSkillHeavensDust`, and `TMSkillPoison` (**Wave 13**).
//!
//! ## Mandatory Latent C++ Bugs Fixed
//!
//! - **`TMSkillExplosion2.cpp:84-92`**: When `m_nType` was outside `0..=2`, `pFire` stayed
//!   `nullptr` and crashed inside `m_pEffectContainer->AddChild(pFire)`.
//!   [`resolve_explosion2_fire_spec`] sets `valid = 0` for any unsupported `n_type`.
//! - **`TMSkillHaste.cpp:48, 71`**: Unchecked `dwCol[nType]` read OOB outside `0..=4`;
//!   [`resolve_haste_config`] clamps `n_type` safely into `0..=4`.

use crate::billboard_soa::pack_argb_f32;

pub use crate::skills_portal_auras::{
    HasteConfig, HolyTouchConfig, TownPortalStepInput, TownPortalStepOutput, resolve_cure_counts,
    resolve_fps_particle_count, resolve_haste_config, resolve_holy_touch_config, resolve_poison_billboard_scale,
    resolve_speed_up_config, resolve_town_portal_color, step_town_portal,
};
pub use crate::skills_wave13_batch_soa::Wave13SkillBatchSoA;

const EXPLOSION2_DIR_X: [f32; 8] = [1.0, 1.0, 0.0, -1.0, -1.0, -1.0, 0.0, 1.0];
const EXPLOSION2_DIR_Z: [f32; 8] = [0.0, 1.0, 1.0, 1.0, 0.0, -1.0, -1.0, -1.0];

/// C ABI `TMSkillFire` child specification for `TMSkillExplosion2` (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Explosion2FireSpec {
    pub fire_type: i32,
    pub color1: u32,
    pub color2: u32,
    /// `1` when `n_type` is in `0..=2`; `0` suppresses `AddChild(nullptr)` (`Bug #2b` fix).
    pub valid: u8,
    pub pad: [u8; 3],
}

/// C ABI input for `TMSkillExplosion2::FrameMove` (`32` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Explosion2RingInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub last_time: u32,
    pub term: u32,
    pub range: f32,
    pub center_xz: [f32; 2],
}

/// C ABI input for `TMSkillFire::FrameMove` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkillFireStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub last_time: u32,
    pub n_type: i32,
    pub fps: f32,
}

/// C ABI input for `TMSkillSpChange::FrameMove` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpChangeStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub n_type: i32,
    pub angle: f32,
    pub particle_spawned: i32,
}

/// C ABI 8-way radial ring output for `TMSkillExplosion2::FrameMove` (`72` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Explosion2StepOutput {
    pub progress: f32,
    pub ring_xz: [[f32; 2]; 8],
    pub emit_ring: u8,
    pub expired: u8,
    pub pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<Explosion2FireSpec>() == 16);
const _: () = assert!(core::mem::size_of::<Explosion2RingInput>() == 32);
const _: () = assert!(core::mem::size_of::<SkillFireStepInput>() == 24);
const _: () = assert!(core::mem::size_of::<SpChangeStepInput>() == 24);
const _: () = assert!(core::mem::size_of::<Explosion2StepOutput>() == 72);

/// Resolves child `TMSkillFire` parameters for `TMSkillExplosion2`, guarding `n_type` in `0..=2`.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skills_aoe_buffs::resolve_explosion2_fire_spec;
///
/// assert_eq!(resolve_explosion2_fire_spec(0, 0x4444_4444).valid, 1);
/// assert_eq!(resolve_explosion2_fire_spec(2, 0).fire_type, 5);
/// assert_eq!(resolve_explosion2_fire_spec(9, 0).valid, 0);
/// ```
#[inline]
pub const fn resolve_explosion2_fire_spec(n_type: i32, base_color: u32) -> Explosion2FireSpec {
    match n_type {
        0 => Explosion2FireSpec {
            fire_type: 2,
            color1: base_color,
            color2: 0x2233_1100,
            valid: 1,
            pad: [0; 3],
        },
        1 => Explosion2FireSpec {
            fire_type: 4,
            color1: 4386,
            color2: 4386,
            valid: 1,
            pad: [0; 3],
        },
        2 => Explosion2FireSpec {
            fire_type: 5,
            color1: 17544,
            color2: 17544,
            valid: 1,
            pad: [0; 3],
        },
        _ => Explosion2FireSpec {
            fire_type: 0,
            color1: 0,
            color2: 0,
            valid: 0,
            pad: [0; 3],
        },
    }
}

/// Steps `TMSkillExplosion2::FrameMove` 8-direction expanding fire ring (`TMSkillExplosion2.cpp`).
pub fn step_explosion2_ring(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    last_time: u32,
    term: u32,
    range: f32,
    center_xz: [f32; 2],
) -> Explosion2StepOutput {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    if progress > 1.0 {
        return Explosion2StepOutput {
            progress,
            expired: 1,
            ..Explosion2StepOutput::default()
        };
    }
    let emit_ring = u8::from(server_time.wrapping_sub(last_time) > term);
    let mut ring_xz = [[0.0_f32; 2]; 8];
    if emit_ring != 0 {
        let radius = progress * range;
        for ((slot, &dx), &dz) in ring_xz.iter_mut().zip(&EXPLOSION2_DIR_X).zip(&EXPLOSION2_DIR_Z) {
            *slot = [center_xz[0] + dx * radius, center_xz[1] + dz * radius];
        }
    }
    Explosion2StepOutput {
        progress,
        ring_xz,
        emit_ring,
        expired: 0,
        pad: [0; 2],
    }
}

/// Resolves `(life_time, shade_size, spawn_shade)` for `TMSkillFire::TMSkillFire`.
#[inline]
pub const fn resolve_skill_fire_init(n_type: i32) -> (u32, i32, u8) {
    match n_type {
        2 | 3 | 5 | 6 => (800, 2, 1),
        7 => (1000, 0, 0),
        8 => (100, 0, 0),
        _ => (2400, 4, 1),
    }
}

/// C ABI per-frame output for `TMSkillFire::FrameMove` (`40` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SkillFireStepOutput {
    pub tex_index: i32,
    pub bill_life: u32,
    pub scale_xyz: [f32; 3],
    pub scale_vel: f32,
    pub cycle_count: i32,
    pub cycle_time: i32,
    pub particle_v: f32,
    pub early_wait: u8,
    pub detach_owner: u8,
    pub emit_now: u8,
    pub expired: u8,
}

const _: () = assert!(core::mem::size_of::<SkillFireStepOutput>() == 40);

/// Steps `TMSkillFire::FrameMove` (`client/src/skills/TMSkillFire.cpp`).
pub fn step_skill_fire(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    last_time: u32,
    n_type: i32,
    fps: f32,
) -> SkillFireStepOutput {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    if progress < 0.01 {
        return SkillFireStepOutput {
            early_wait: 1,
            ..SkillFireStepOutput::default()
        };
    }
    let detach_owner = u8::from(progress > 0.5);
    if progress > 1.0 {
        return SkillFireStepOutput {
            detach_owner,
            expired: 1,
            ..SkillFireStepOutput::default()
        };
    }
    let mut cadence: u32 = match n_type {
        1 => 300,
        2 | 5 => 180,
        3 | 6 => 10_000,
        7 => 1000,
        _ => 100,
    };
    if fps < 10.0 {
        cadence *= 6;
    } else if fps < 20.0 {
        cadence *= 5;
    } else if fps < 30.0 {
        cadence *= 3;
    }
    if server_time.wrapping_sub(last_time) <= cadence {
        return SkillFireStepOutput {
            detach_owner,
            ..SkillFireStepOutput::default()
        };
    }
    let (tex_index, bill_life, scale_xyz, scale_vel, cycle_count, cycle_time, particle_v) = match n_type {
        0 => (33, 500, [0.7; 3], 0.001, 9, 11, 3.0),
        1 => (33, 1000, [1.2, 1.0, 1.2], 0.002, 9, 111, 4.0),
        2 => (33, 1000, [0.4; 3], 0.001, 9, 111, 4.0),
        3 => (33, 1000, [0.6; 3], 0.001, 9, 111, 1.7),
        4 => (71, 1000, [0.6; 3], 0.001, 8, 111, 1.7),
        5 => (71, 1000, [0.4; 3], 0.001, 8, 111, 4.0),
        6 => (71, 1000, [0.4; 3], 0.001, 8, 111, 1.7),
        7 => (2, 1000, [0.8; 3], 0.001, 1, 1, 1.7),
        8 => (33, 1000, [1.2, 1.0, 1.2], 0.002, 9, 111, 0.0),
        _ => {
            return SkillFireStepOutput {
                detach_owner,
                ..SkillFireStepOutput::default()
            };
        }
    };
    SkillFireStepOutput {
        tex_index,
        bill_life,
        scale_xyz,
        scale_vel,
        cycle_count,
        cycle_time,
        particle_v,
        early_wait: 0,
        detach_owner,
        emit_now: 1,
        expired: 0,
    }
}

/// C ABI output for `TMSkillSpChange::FrameMove` (`20` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpChangeStepOutput {
    pub lightmap_color: u32,
    pub stream_color: u32,
    pub burst_dir_xz: [f32; 2],
    pub expired: u8,
    pub spawn_burst_type0: u8,
    pub spawn_stream_type1: u8,
    pub pad: u8,
}

const _: () = assert!(core::mem::size_of::<SpChangeStepOutput>() == 20);

/// Steps `TMSkillSpChange::FrameMove` (`client/src/skills/TMSkillSpChange.cpp`).
pub fn step_sp_change(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    n_type: i32,
    angle: f32,
    particle_spawned: i32,
) -> SpChangeStepOutput {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    if progress > 1.0 {
        return SpChangeStepOutput {
            expired: 1,
            ..SpChangeStepOutput::default()
        };
    }
    let fade = if progress > 0.7 {
        (1.0 - (progress - 0.7) / 0.3).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let lightmap_color = pack_argb_f32(
        255.0 * fade,
        255.0 * progress * fade,
        0.0,
        255.0 * (1.0 - progress) * fade,
    );
    let spawn_burst_type0 = u8::from(progress > 0.5 && particle_spawned == 0 && n_type == 0);
    let spawn_stream_type1 = u8::from(n_type == 1);
    let burst_dir_xz = if n_type == 1 {
        let a = progress * 14.0;
        [a.cos(), -a.sin()]
    } else {
        [angle.cos(), -angle.sin()]
    };
    let stream_color = (4_286_019_300.0_f64 * f64::from(progress.clamp(0.0, 1.0))) as u64 as u32;
    SpChangeStepOutput {
        lightmap_color,
        stream_color,
        burst_dir_xz,
        expired: 0,
        spawn_burst_type0,
        spawn_stream_type1,
        pad: 0,
    }
}
