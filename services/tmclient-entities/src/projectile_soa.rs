//! Deterministic ballistic, parabolic-arc, homing, wave, and triple-spiral trajectory
//! stepper for arrows and projectiles (`client/src/entities/TMArrow.cpp`).
//!
//! ## Latent Bugs Eliminated
//! - **Negative OOB `dwColor[(nLevel % 3) - 1]`**: At `TMArrow.cpp:53`, positive
//!   multiples of `3` (`nLevel == 3, 6, ...`) evaluated to index `-1`.
//!   [`arrow_type151_effect_color`] uses `rem_euclid(3)` safely.
//! - **Zero-lifetime division**: [`step_arrow`] clamps `lifetime_ms` to `>= 1`.

use core::f32::consts::{FRAC_PI_2, PI};

pub use crate::projectile_batch::ProjectileBatchSoA;

/// C-compatible input parameters for stepping a single `TMArrow` projectile.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ArrowStepInput {
    pub start_pos: [f32; 3],
    pub target_pos: [f32; 3],
    pub arc_height: f32,
    pub start_time_ms: u32,
    pub server_time_ms: u32,
    pub lifetime_ms: u32,
    pub proj_type: i32,
    pub level: i32,
}

/// C-compatible resolved kinematics for a single `TMArrow` projectile tick.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ArrowStepOutput {
    pub current_pos: [f32; 3],
    pub beam_tail_pos: [f32; 3],
    pub rot_pos1: [f32; 2],
    pub rot_pos2: [f32; 2],
    pub rot_pos3: [f32; 2],
    pub yaw_angle: f32,
    pub pitch_angle: f32,
    pub progress: f32,
    pub effect_tex_index: u32,
    pub trail_color_argb: u32,
    pub is_spiral_mode: u8,
    pub arrived: u8,
    pub beam_active: u8,
    pub reserved: u8,
}

/// Computes `TMArrow::TMArrow` projectile lifetime in milliseconds (`[1, 5000]`).
///
/// # Examples
///
/// ```
/// use tmclient_entities::projectile_soa::compute_arrow_lifetime_ms;
///
/// assert_eq!(compute_arrow_lifetime_ms(3.0, 0.0, 4.0, 151, 0), 250);
/// assert_eq!(compute_arrow_lifetime_ms(0.0, 0.0, 0.0, 151, 0), 1);
/// assert_eq!(compute_arrow_lifetime_ms(100.0, 0.0, 0.0, 104, 0), 5000);
/// ```
#[inline]
pub fn compute_arrow_lifetime_ms(dx: f32, dy: f32, dz: f32, proj_type: i32, level: i32) -> u32 {
    let dist_sq = (dx * dx) + (dy * dy) + (dz * dz);
    let len_u32 = if dist_sq.is_finite() && dist_sq > 0.0 {
        dist_sq.sqrt() as u32
    } else {
        0
    };
    let raw = match proj_type {
        151 | 10000 => 50_u32.saturating_mul(len_u32),
        152 if level == 2 => 70_u32.saturating_mul(len_u32),
        152 => 50_u32.saturating_mul(len_u32),
        153 | 105 | 10001 => 100_u32.saturating_mul(len_u32),
        104 => 150_u32.saturating_mul(len_u32),
        10002 => 1000,
        10003 => 800,
        _ => 0,
    };
    raw.clamp(1, 5000)
}

/// Safely resolves the `TMEffectMesh` tint color for `Type 151` arrows (`nLevel > 0`),
/// fixing the legacy `dwColor[(nLevel % 3) - 1]` negative index underflow on `nLevel == 3`.
#[inline]
pub const fn arrow_type151_effect_color(level: i32) -> Option<u32> {
    const COLORS: [u32; 3] = [0x0088_5522, 0x0000_AA00, 0x00AA_00FF];
    if level <= 0 {
        None
    } else {
        let idx = ((level - 1).rem_euclid(3)) as usize;
        Some(COLORS[idx])
    }
}

/// Evaluates symmetric parabolic vertical offset `4 * arc_height * t * (1 - t)` for `t in [0, 1]`.
#[inline]
pub fn parabolic_arc_offset(progress: f32, arc_height: f32) -> f32 {
    if !arc_height.is_finite() || arc_height == 0.0 {
        return 0.0;
    }
    let t = progress.clamp(0.0, 1.0);
    4.0_f32 * arc_height * t * (1.0_f32 - t)
}

/// Advances a homing target anchor toward `desired_target` by at most `max_step` world units.
#[inline]
pub fn steer_homing_target(current_target: [f32; 3], desired_target: [f32; 3], max_step: f32) -> [f32; 3] {
    if !max_step.is_finite() || max_step <= 0.0 {
        return current_target;
    }
    let dx = desired_target[0] - current_target[0];
    let dy = desired_target[1] - current_target[1];
    let dz = desired_target[2] - current_target[2];
    let dist_sq = (dx * dx) + (dy * dy) + (dz * dz);
    if !dist_sq.is_finite() || dist_sq <= max_step * max_step {
        return desired_target;
    }
    let inv = max_step / dist_sq.sqrt();
    [
        current_target[0] + dx * inv,
        current_target[1] + dy * inv,
        current_target[2] + dz * inv,
    ]
}

/// Steps one projectile (`TMArrow::FrameMove`) at `inp.server_time_ms`.
///
/// # Examples
///
/// ```
/// use tmclient_entities::projectile_soa::{ArrowStepInput, step_arrow};
///
/// let out = step_arrow(&ArrowStepInput {
///     start_pos: [0.0, 1.0, 0.0],
///     target_pos: [10.0, 1.0, 0.0],
///     arc_height: 2.0,
///     start_time_ms: 100,
///     server_time_ms: 350,
///     lifetime_ms: 500,
///     proj_type: 151,
///     level: 1,
/// });
/// assert!((out.progress - 0.5).abs() < 1e-6);
/// assert!((out.current_pos[0] - 5.0).abs() < 1e-5);
/// assert!((out.current_pos[1] - 3.0).abs() < 1e-5);
/// assert_eq!(out.arrived, 0);
/// ```
pub fn step_arrow(inp: &ArrowStepInput) -> ArrowStepOutput {
    let safe_life = inp.lifetime_ms.max(1) as f32;
    let raw_progress = if inp.start_time_ms <= inp.server_time_ms {
        (inp.server_time_ms - inp.start_time_ms) as f32 / safe_life
    } else {
        0.0
    };
    let t = raw_progress.clamp(0.0, 1.0);

    if inp.proj_type == 10002 || inp.proj_type == 10003 {
        let r_base = if inp.proj_type == 10002 { 1.5_f32 } else { 1.9_f32 };
        let radius = r_base - raw_progress;
        let a1 = raw_progress * 4.0;
        let a2 = (raw_progress - 0.5) * 4.0;
        let a3 = (raw_progress - 1.0) * 4.0;
        return ArrowStepOutput {
            current_pos: inp.start_pos,
            beam_tail_pos: inp.start_pos,
            rot_pos1: [a1.sin() * radius, a1.cos() * radius],
            rot_pos2: [a2.sin() * radius, a2.cos() * radius],
            rot_pos3: [a3.sin() * radius, a3.cos() * radius],
            yaw_angle: 0.0,
            pitch_angle: 0.0,
            progress: t,
            effect_tex_index: 0,
            trail_color_argb: 0xFFAA_AAEE,
            is_spiral_mode: 1,
            arrived: u8::from(raw_progress > 1.0),
            beam_active: 0,
            reserved: 0,
        };
    }

    let dx = inp.target_pos[0] - inp.start_pos[0];
    let dy = inp.target_pos[1] - inp.start_pos[1];
    let dz = inp.target_pos[2] - inp.start_pos[2];

    let yaw_angle = if inp.proj_type == 153 {
        (((inp.server_time_ms % 300) as f32 / 300.0) * PI) * 2.0
    } else {
        dx.atan2(dz) + FRAC_PI_2
    };
    let pitch_angle = dx.atan2(dy);
    let arrived = raw_progress >= 1.0;

    let inv_t = 1.0 - t;
    let mut cur_y = (inp.start_pos[1] * inv_t) + (inp.target_pos[1] * t) + parabolic_arc_offset(t, inp.arc_height);
    if inp.proj_type == 152 && inp.level == 2 && !arrived {
        cur_y += ((t * PI) * 4.0).sin() * 0.1;
    }
    let current_pos = if arrived {
        inp.target_pos
    } else {
        [
            (inp.start_pos[0] * inv_t) + (inp.target_pos[0] * t),
            cur_y,
            (inp.start_pos[2] * inv_t) + (inp.target_pos[2] * t),
        ]
    };

    let beam_active = !arrived && t > 0.2;
    let beam_tail_pos = if beam_active {
        let anchor = if inp.proj_type == 10001 {
            inp.start_pos
        } else {
            [
                ((inp.start_pos[0] * 2.0) + inp.target_pos[0]) / 3.0,
                ((inp.start_pos[1] * 2.0) + inp.target_pos[1]) / 3.0,
                ((inp.start_pos[2] * 2.0) + inp.target_pos[2]) / 3.0,
            ]
        };
        [
            (inp.start_pos[0] * inv_t) + (anchor[0] * t),
            (inp.start_pos[1] * inv_t) + (anchor[1] * t),
            (inp.start_pos[2] * inv_t) + (anchor[2] * t),
        ]
    } else {
        inp.start_pos
    };

    let tex_frame = (inp.server_time_ms % 320) / 80;
    let effect_tex_index = if inp.proj_type == 152 {
        tex_frame + 101
    } else {
        tex_frame + 11
    };
    let trail_color_argb = if inp.proj_type == 151 && inp.level == 1 {
        0xFFFF_AA00
    } else if inp.proj_type == 151 && inp.level == 2 {
        0xFF00_AA00
    } else {
        0xFFAA_AAEE
    };

    ArrowStepOutput {
        current_pos,
        beam_tail_pos,
        rot_pos1: [0.0, 0.0],
        rot_pos2: [0.0, 0.0],
        rot_pos3: [0.0, 0.0],
        yaw_angle,
        pitch_angle,
        progress: t,
        effect_tex_index,
        trail_color_argb,
        is_spiral_mode: 0,
        arrived: u8::from(arrived),
        beam_active: u8::from(beam_active),
        reserved: 0,
    }
}
