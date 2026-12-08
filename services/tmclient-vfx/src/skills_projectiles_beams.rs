//! Deterministic Safe Rust projectile, ice-chain, slow-slash, thunder-bolt, bash, and
//! luster-furnish skill kinematics (**Wave 13**).

use core::f32::consts::FRAC_PI_2;

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

/// C ABI input for `TMSkillFreezeBlade::FrameMove` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FreezeBladeStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub n_type: i32,
    pub n_type3: i32,
    pub ground_mask: i32,
}

/// C ABI output for `TMSkillFreezeBlade::FrameMove` (`28` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreezeBladeStepOutput {
    pub progress: f32,
    pub pos_y: f32,
    pub vertex_color: u32,
    pub scale_h: f32,
    pub scale_v: f32,
    pub render_angle: f32,
    pub waiting_delay: u8,
    pub expired: u8,
    pub update_scale_h: u8,
    pub update_scale_v: u8,
}

const _: () = assert!(core::mem::size_of::<FreezeBladeStepInput>() == 24);
const _: () = assert!(core::mem::size_of::<FreezeBladeStepOutput>() == 28);

/// Steps `TMSkillFreezeBlade::FrameMove` (`client/src/skills/TMSkillFreezeBlade.cpp`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skills_melee_magic::step_freeze_blade;
///
/// let out = step_freeze_blade(1800, 1000, 2000, 0, 1, 25);
/// assert_eq!(out.expired, 0);
/// assert!((out.pos_y - 2.5).abs() < 1e-5);
/// ```
pub fn step_freeze_blade(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    n_type: i32,
    n_type3: i32,
    ground_mask: i32,
) -> FreezeBladeStepOutput {
    if (server_time as f32 - start_time as f32) < 0.0 {
        return FreezeBladeStepOutput {
            waiting_delay: 1,
            ..FreezeBladeStepOutput::default()
        };
    }
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    if progress >= 1.0 {
        return FreezeBladeStepOutput {
            progress,
            expired: 1,
            ..FreezeBladeStepOutput::default()
        };
    }
    let vertex_color = if progress >= 0.6 {
        let w = (((progress - 0.6) * 1.25) * LEGACY_PI).cos().max(0.0);
        pack_argb_f32(85.0 * w, 17.0 * w, 51.0 * w, 102.0 * w)
    } else {
        0x5511_3366
    };
    let (mut scale_h, mut scale_v, mut uh, mut uv) = (1.0, 1.0, 0_u8, 0_u8);
    if (2..9).contains(&n_type) {
        if progress < 0.1 {
            scale_v = progress * 11.0 + 0.1;
            uv = 1;
        } else if progress > 0.9 {
            scale_v = 1.2 - (progress - 0.9) * 11.0;
            uv = 1;
        }
    } else if progress < 0.1 {
        scale_v = progress * 15.0 + 0.2;
        uv = 1;
    }
    if n_type3 == 1 {
        scale_v = progress * 3.0;
        scale_h = progress * 2.0;
        uh = 1;
        uv = 1;
    }
    let render_angle = if n_type3 == 1 {
        progress * 5.0 + FRAC_PI_2
    } else {
        FRAC_PI_2
    };
    FreezeBladeStepOutput {
        progress,
        pos_y: (ground_mask as f32) * 0.1,
        vertex_color,
        scale_h,
        scale_v,
        render_angle,
        waiting_delay: 0,
        expired: 0,
        update_scale_h: uh,
        update_scale_v: uv,
    }
}

/// C ABI input for `TMSkillIceSpear::FrameMove` (`52` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IceSpearStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub has_owner: i32,
    pub start_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub owner_xhy: [f32; 3],
}

/// C ABI output for `TMSkillIceSpear::FrameMove` (`36` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct IceSpearStepOutput {
    pub progress: f32,
    pub angle: f32,
    pub target_pos: [f32; 3],
    pub pos: [f32; 3],
    pub detach_owner: u8,
    pub expired: u8,
    pub pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<IceSpearStepInput>() == 52);
const _: () = assert!(core::mem::size_of::<IceSpearStepOutput>() == 36);

/// Steps `TMSkillIceSpear::FrameMove` (`client/src/skills/TMSkillIceSpear.cpp`).
pub fn step_ice_spear(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    has_owner: i32,
    start_pos: [f32; 3],
    target_pos: [f32; 3],
    owner_xhy: [f32; 3],
) -> IceSpearStepOutput {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    let detach_owner = u8::from(progress > 0.5 && has_owner != 0);
    let tgt = if has_owner != 0 && detach_owner == 0 {
        [owner_xhy[0], owner_xhy[1] + 1.0, owner_xhy[2]]
    } else {
        target_pos
    };
    let angle = (tgt[0] - start_pos[0]).atan2(tgt[2] - start_pos[2]) - FRAC_PI_2;
    if progress >= 1.0 {
        return IceSpearStepOutput {
            progress,
            angle,
            target_pos: tgt,
            pos: tgt,
            detach_owner,
            expired: 1,
            pad: [0; 2],
        };
    }
    let inv = 1.0 - progress;
    let pos = [
        start_pos[0] * inv + tgt[0] * progress,
        start_pos[1] * inv + tgt[1] * progress,
        start_pos[2] * inv + tgt[2] * progress,
    ];
    IceSpearStepOutput {
        progress,
        angle,
        target_pos: tgt,
        pos,
        detach_owner,
        expired: 0,
        pad: [0; 2],
    }
}

/// C ABI input for `TMSkillSlowSlash::FrameMove` (`72` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlowSlashStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub last_time: u32,
    pub n_type: i32,
    pub has_owner: i32,
    pub cur_pos: [f32; 3],
    pub start_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub owner_pos: [f32; 3],
}

/// C ABI output for `TMSkillSlowSlash::FrameMove` (`28` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SlowSlashStepOutput {
    pub pos: [f32; 3],
    pub color: u32,
    pub size: f32,
    pub particle_h: f32,
    pub detach_owner: u8,
    pub emit_now: u8,
    pub expired: u8,
    pub pad: u8,
}

const _: () = assert!(core::mem::size_of::<SlowSlashStepInput>() == 72);
const _: () = assert!(core::mem::size_of::<SlowSlashStepOutput>() == 28);

/// Steps `TMSkillSlowSlash::FrameMove` (`client/src/skills/TMSkillSlowSlash.cpp`).
#[allow(clippy::too_many_arguments)]
pub fn step_slow_slash(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    last_time: u32,
    n_type: i32,
    has_owner: i32,
    cur_pos: [f32; 3],
    start_pos: [f32; 3],
    target_pos: [f32; 3],
    owner_pos: [f32; 3],
) -> SlowSlashStepOutput {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    let detach_owner = u8::from(progress > 0.5 && has_owner != 0);
    if progress > 1.0 {
        return SlowSlashStepOutput {
            pos: cur_pos,
            detach_owner,
            expired: 1,
            ..SlowSlashStepOutput::default()
        };
    }
    if server_time.wrapping_sub(last_time) <= 500 {
        return SlowSlashStepOutput {
            pos: cur_pos,
            detach_owner,
            ..SlowSlashStepOutput::default()
        };
    }
    let pos = if has_owner != 0 && detach_owner == 0 {
        owner_pos
    } else if progress >= 0.5 {
        target_pos
    } else {
        let t = progress * 2.0;
        let inv = 1.0 - t;
        [
            start_pos[0] * inv + target_pos[0] * t,
            start_pos[1] * inv + target_pos[1] * t,
            start_pos[2] * inv + target_pos[2] * t,
        ]
    };
    let (color, particle_h, size) = match n_type {
        1 => (0xAA55_99AA, 0.6, 0.05),
        2 => (0xFFFF_EEFF, 1.2, 0.02),
        _ => (0xAAAA_AA00, 0.2, 0.05),
    };
    SlowSlashStepOutput {
        pos,
        color,
        size,
        particle_h,
        detach_owner,
        emit_now: 1,
        expired: 0,
        pad: 0,
    }
}

/// Resolves `TMSkillThunderBolt` 3-color tuple with safe `0..=2` clamping (`TMSkillThunderBolt.cpp:29`).
#[inline]
pub fn resolve_thunder_bolt_colors(n_type: i32) -> [u32; 3] {
    const TABLE: [[u32; 3]; 3] = [
        [0xFF77_AAAA, 0xFF77_77AA, 0xFF77_77FF],
        [0xFFFF_AA00, 0xFFFF_AA00, 0xFFFF_AA00],
        [0xFF00_FF77, 0xFF00_FFAA, 0xFF00_FFAA],
    ];
    TABLE[n_type.clamp(0, 2) as usize]
}

/// Steps `TMSkillBash::FrameMove`, returning `(spawn_pos, emit_now, expired)`.
pub fn step_skill_bash(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    last_time: u32,
    base_pos: [f32; 3],
    rand_x3: i32,
    rand_y3: i32,
) -> ([f32; 3], u8, u8) {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    if progress > 1.0 {
        return (base_pos, 0, 1);
    }
    if server_time.wrapping_sub(last_time) > 250 {
        let pos = [
            ((rand_x3.rem_euclid(3) as f32) - progress * 10.0) * 0.2 + base_pos[0],
            ((rand_y3.rem_euclid(3) as f32) - progress * 10.0) * 0.2 + base_pos[2],
            0.0,
        ];
        return (pos, 1, 0);
    }
    (base_pos, 0, 0)
}

/// Steps `TMSKillLusterFurnish::FrameMove`, returning `(lerped_pos, expired)`.
#[inline]
pub fn step_luster_furnish(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    start_pos: [f32; 3],
    end_pos: [f32; 3],
) -> ([f32; 3], u8) {
    let progress = ((server_time as f32) - (start_time as f32)) / (life_time.max(1) as f32);
    if progress > 1.0 {
        return (end_pos, 1);
    }
    let inv = 1.0 - progress;
    (
        [
            start_pos[0] * inv + end_pos[0] * progress,
            start_pos[1] * inv + end_pos[1] * progress,
            start_pos[2] * inv + end_pos[2] * progress,
        ],
        0,
    )
}

/// Dormant `TMSkillSnow` return status (`0`) matching `TMSkillSnow.cpp`.
#[inline]
pub const fn step_skill_snow_noop(_server_time: u32) -> i32 {
    0
}
