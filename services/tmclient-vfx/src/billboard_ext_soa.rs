//! Deterministic Safe Rust steppers for ground-plane (`TMEffectBillBoard2`), dual-cross beam
//! (`TMEffectBillBoard3`), and 2D screen-space (`TMEffectBillBoard4`) billboards (**Wave 13**).

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

/// C ABI input for `TMEffectBillBoard2::FrameMove` (`104` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard2StepInput {
    pub server_time: u32,
    pub create_time: u32,
    pub life_time: u32,
    pub rot_vel: u32,
    pub phase_mod_10: u32,
    pub phase_mod_100: u32,
    pub fade_mode: i32,
    pub is_bright: i32,
    pub has_owner: i32,
    pub local_height: f32,
    pub scale_vel: f32,
    pub cur_axis_angle: f32,
    pub cur_diffuse: u32,
    pub cur_pos: [f32; 3],
    pub owner_xhy: [f32; 3],
    pub base_scale: [f32; 3],
    pub rgba: [u32; 4],
}

/// C ABI output from [`step_billboard2`] (`44` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard2StepOutput {
    pub create_time: u32,
    pub progress: f32,
    pub axis_angle: f32,
    pub diffuse: u32,
    pub pos: [f32; 3],
    pub effective_scale: [f32; 3],
    pub expired: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<Billboard2StepInput>() == 104);
const _: () = assert!(core::mem::size_of::<Billboard2StepOutput>() == 44);

#[inline]
fn scale_rgba(rgba: [u32; 4], w: f32) -> u32 {
    pack_argb_f32(
        rgba[0] as f32 * w,
        rgba[1] as f32 * w,
        rgba[2] as f32 * w,
        rgba[3] as f32 * w,
    )
}

/// Evaluates `TMEffectBillBoard2::FrameMove` (`client/src/effects/TMEffectBillBoard2.cpp`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::particle_emitters_soa::{Billboard2StepInput, step_billboard2};
///
/// let inp = Billboard2StepInput {
///     server_time: 1500,
///     create_time: 1000,
///     life_time: 1000,
///     fade_mode: 1,
///     base_scale: [1.0, 1.0, 1.0],
///     scale_vel: 0.002,
///     rgba: [255, 200, 100, 50],
///     ..Billboard2StepInput::default()
/// };
/// let out = step_billboard2(&inp);
/// assert_eq!(out.expired, 0);
/// assert!((out.effective_scale[0] - 2.0).abs() < 1e-5);
/// assert_eq!((out.diffuse >> 24) & 0xFF, 255);
/// ```
pub fn step_billboard2(inp: &Billboard2StepInput) -> Billboard2StepOutput {
    let create_time = if inp.create_time == 0 {
        inp.server_time
    } else {
        inp.create_time
    };
    let spent = if inp.server_time < create_time {
        inp.life_time as i32
    } else {
        inp.server_time.wrapping_sub(create_time) as i32
    };
    let expired = u8::from(inp.life_time != 0 && (inp.life_time as i32) < spent);
    let pos = if inp.has_owner != 0 {
        [inp.owner_xhy[0], inp.owner_xhy[1] + inp.local_height, inp.owner_xhy[2]]
    } else {
        inp.cur_pos
    };
    let progress = if inp.life_time != 0 {
        (spent as f32) / (inp.life_time as f32)
    } else if inp.is_bright != 0 {
        let sum = inp
            .server_time
            .wrapping_add(pos[2] as i32 as u32)
            .wrapping_add(pos[0] as i32 as u32)
            .wrapping_add(300_u32.wrapping_mul(inp.phase_mod_10 % 10));
        ((sum % 1000) as f32) / 1000.0
    } else {
        0.3
    };
    let f_vel5 = ((inp
        .server_time
        .wrapping_add(200_u32.wrapping_mul(inp.phase_mod_100 % 100)))
        % 5000) as f32
        / 5000.0;
    let diffuse = match inp.fade_mode {
        1 => scale_rgba(inp.rgba, (progress * LEGACY_PI).sin().abs()),
        2 => scale_rgba(inp.rgba, 0.2 * (f_vel5 * LEGACY_PI * 2.0).sin().abs() + 0.8),
        3 | 4 => scale_rgba(inp.rgba, 0.8 * (f_vel5 * LEGACY_PI * 2.0).sin().abs() + 0.2),
        _ => inp.cur_diffuse,
    };
    let axis_angle = if inp.rot_vel != 0 {
        ((inp.server_time % inp.rot_vel) as f32 / (inp.rot_vel as f32)) * (LEGACY_PI * 2.0)
    } else {
        inp.cur_axis_angle
    };
    let ds = if inp.life_time != 0 {
        (inp.server_time.wrapping_sub(create_time) as f32) * inp.scale_vel
    } else if inp.is_bright != 0 {
        progress * 500.0 * inp.scale_vel
    } else {
        0.0
    };
    let effective_scale = [inp.base_scale[0] + ds, inp.base_scale[1] + ds, inp.base_scale[2] + ds];
    Billboard2StepOutput {
        create_time,
        progress,
        axis_angle,
        diffuse,
        pos,
        effective_scale,
        expired,
        pad: [0; 3],
    }
}

/// C ABI input for `TMEffectBillBoard3::FrameMove` (`68` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard3StepInput {
    pub server_time: u32,
    pub create_time: u32,
    pub life_time: u32,
    pub short_time: u32,
    pub fade_mode: i32,
    pub scale_v: f32,
    pub cur_diffuse: u32,
    pub v0_pos: [f32; 3],
    pub v1_pos: [f32; 3],
    pub rgba: [u32; 4],
}

/// C ABI output from [`step_billboard3`] (`32` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard3StepOutput {
    pub diffuse: u32,
    pub new_start: [f32; 3],
    pub new_end: [f32; 3],
    pub expired: u8,
    pub update_diffuse: u8,
    pub update_positions: u8,
    pub pad: u8,
}

const _: () = assert!(core::mem::size_of::<Billboard3StepInput>() == 68);
const _: () = assert!(core::mem::size_of::<Billboard3StepOutput>() == 32);

/// Evaluates `TMEffectBillBoard3::FrameMove` (`client/src/effects/TMEffectBillBoard3.cpp`).
pub fn step_billboard3(inp: &Billboard3StepInput) -> Billboard3StepOutput {
    let dt = inp.server_time.wrapping_sub(inp.create_time);
    let progress = if inp.life_time != 0 {
        (dt as f32) / (inp.life_time as f32)
    } else {
        ((inp.server_time % 1000) as f32) / 1000.0
    };
    let expired = u8::from(inp.life_time != 0 && dt > inp.life_time);
    let (diffuse, update_diffuse) = if inp.fade_mode == 1 && progress < 1.0 {
        (scale_rgba(inp.rgba, (progress * LEGACY_PI).sin()), 1)
    } else {
        (inp.cur_diffuse, 0)
    };
    if inp.short_time != 0 {
        let denom = inp
            .life_time
            .wrapping_add(inp.create_time)
            .wrapping_sub(inp.short_time)
            .max(1);
        let f_short = (inp.server_time.wrapping_sub(inp.short_time) as f32) / (denom as f32);
        let s = [inp.v0_pos[0], inp.v0_pos[1] + inp.scale_v, inp.v0_pos[2]];
        let e = [inp.v1_pos[0], inp.v1_pos[1] + inp.scale_v, inp.v1_pos[2]];
        let inv = 1.0 - f_short;
        return Billboard3StepOutput {
            diffuse,
            new_start: s,
            new_end: [
                e[0] * inv + s[0] * f_short,
                e[1] * inv + s[1] * f_short,
                e[2] * inv + s[2] * f_short,
            ],
            expired,
            update_diffuse,
            update_positions: 1,
            pad: 0,
        };
    }
    Billboard3StepOutput {
        diffuse,
        expired,
        update_diffuse,
        ..Billboard3StepOutput::default()
    }
}

/// C ABI input for `TMEffectBillBoard4::FrameMove` (`84` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard4StepInput {
    pub server_time: u32,
    pub create_time: u32,
    pub life_time: u32,
    pub phase_mod_100: u32,
    pub cycle_count: i32,
    pub cycle_time: i32,
    pub fade_mode: i32,
    pub prev_progress: f32,
    pub pos_xy: [i32; 2],
    pub scale_xy: [f32; 2],
    pub scale_vel_xy: [f32; 2],
    pub particle_hv: [f32; 2],
    pub cur_diffuse: u32,
    pub rgba: [u32; 4],
}

/// C ABI output from [`step_billboard4`] (`36` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Billboard4StepOutput {
    pub create_time: u32,
    pub cycle_index: i32,
    pub progress: f32,
    pub diffuse: u32,
    pub quad_lr_tb: [f32; 4],
    pub expired: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<Billboard4StepInput>() == 84);
const _: () = assert!(core::mem::size_of::<Billboard4StepOutput>() == 36);

/// Evaluates `TMEffectBillBoard4::FrameMove` (`client/src/effects/TMEffectBillBoard4.cpp`).
pub fn step_billboard4(inp: &Billboard4StepInput) -> Billboard4StepOutput {
    let create_time = if inp.create_time == 0 {
        inp.server_time
    } else {
        inp.create_time
    };
    let spent = if inp.server_time < create_time {
        inp.life_time as i32
    } else {
        inp.server_time.wrapping_sub(create_time) as i32
    };
    if inp.life_time != 0 && (inp.life_time as i32) <= spent {
        return Billboard4StepOutput {
            create_time,
            expired: 1,
            ..Billboard4StepOutput::default()
        };
    }
    let cycle_index = if inp.cycle_time > 0 {
        let span = inp.cycle_time.saturating_mul(inp.cycle_count.max(0)).max(1);
        spent.rem_euclid(span) / inp.cycle_time
    } else {
        0
    };
    let mut progress = if inp.life_time != 0 {
        (spent as f32) / (inp.life_time as f32)
    } else {
        inp.prev_progress
    };
    if progress < 0.0 {
        progress = 0.01;
    } else if progress > 1.0 {
        progress = 1.0;
    }
    let diffuse = match inp.fade_mode {
        1 => scale_rgba(inp.rgba, (progress * LEGACY_PI).sin()),
        2 => {
            let f_vel = ((inp
                .server_time
                .wrapping_add(200_u32.wrapping_mul(inp.phase_mod_100 % 100)))
                % 3000) as f32
                / 3000.0;
            scale_rgba(inp.rgba, 0.2 * (f_vel * LEGACY_PI * 2.0).sin().abs() + 0.8)
        }
        3 => pack_argb_f32(
            inp.rgba[0] as f32 * (progress * LEGACY_PI).sin(),
            inp.rgba[1] as f32,
            inp.rgba[2] as f32,
            inp.rgba[3] as f32,
        ),
        _ => inp.cur_diffuse,
    };
    let (cx, cy) = (
        (inp.pos_xy[0] as f32) + inp.particle_hv[0] * progress,
        (inp.pos_xy[1] as f32) + inp.particle_hv[1] * progress,
    );
    let (hx, hy) = (
        inp.scale_xy[0] * progress * inp.scale_vel_xy[0],
        inp.scale_xy[1] * progress * inp.scale_vel_xy[1],
    );
    Billboard4StepOutput {
        create_time,
        cycle_index,
        progress,
        diffuse,
        quad_lr_tb: [cx - hx, cx + hx, cy - hy, cy + hy],
        expired: 0,
        pad: [0; 3],
    }
}
