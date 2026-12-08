//! Deterministic Safe Rust particle, spark, falling-dust, fire-stream, firework, gold-arc,
//! and Struct-of-Arrays (SoA) emitter kernels for `TMEffectDust`, `TMEffectParticle`,
//! `TMEffectSpark`, `TMEffectSpark2`, `TMFireEffect`, `TMEffectFireWork`, `TMEffectGold`,
//! and `TMEffectBillBoard2..4` (**Wave 13**).
//!
//! ## Latent C++ Bugs Eliminated
//! - `TMEffectSpark.cpp:19-22`: clamps `nSparkCount` to `0..=5` and saturates `life_time - 100`.
//! - `TMFireEffect.cpp:24`: clamps `length * 1000.0 - 10.0` prior to `u32` cast.

use crate::billboard_soa::LEGACY_PI;
use crate::d3d_math::transform_coord;

pub use crate::billboard_ext_soa::{
    Billboard2StepInput, Billboard2StepOutput, Billboard3StepInput, Billboard3StepOutput, Billboard4StepInput,
    Billboard4StepOutput, step_billboard2, step_billboard3, step_billboard4,
};
pub use crate::particle_batch_soa::ParticleEmitterBatchSoA;

const PARTICLE_PALETTE: [u32; 7] = [
    0xFFFF_FFFF,
    0xFFFF_AAAA,
    0xFFFF_FFAA,
    0xFFAA_FFAA,
    0xFFAA_AAFF,
    0xFFAA_FFFF,
    0xFFFF_AAFF,
];

/// Resolves one of the 7 pastel ARGB colors in `TMEffectParticle` (`rand_val % 7`).
#[inline]
pub const fn resolve_particle_palette(rand_val: u32) -> u32 {
    PARTICLE_PALETTE[(rand_val % 7) as usize]
}

/// Computes normalized cone-burst direction for `TMEffectParticle` (`nType == 5`) using pure
/// Y-rotation (`yaw_rad`) followed by axis-angle Rodrigues rotation (`roll_rad`) around `axis`.
pub fn eval_particle_cone_dir(axis: [f32; 3], yaw_rad: f32, roll_rad: f32) -> [f32; 3] {
    let (sy, cy) = yaw_rad.sin_cos();
    let v1 = [axis[0] * cy + axis[2] * sy, axis[1], -axis[0] * sy + axis[2] * cy];
    let ax_len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
    let u = if ax_len > 1e-6 {
        [axis[0] / ax_len, axis[1] / ax_len, axis[2] / ax_len]
    } else {
        [0.0, 1.0, 0.0]
    };
    let (sr, cr) = roll_rad.sin_cos();
    let dot = u[0] * v1[0] + u[1] * v1[1] + u[2] * v1[2];
    let cross = [
        u[1] * v1[2] - u[2] * v1[1],
        u[2] * v1[0] - u[0] * v1[2],
        u[0] * v1[1] - u[1] * v1[0],
    ];
    let rot = [
        v1[0] * cr + cross[0] * sr + u[0] * dot * (1.0 - cr),
        v1[1] * cr + cross[1] * sr + u[1] * dot * (1.0 - cr),
        v1[2] * cr + cross[2] * sr + u[2] * dot * (1.0 - cr),
    ];
    let len = (rot[0] * rot[0] + rot[1] * rot[1] + rot[2] * rot[2]).sqrt();
    if len > 1e-6 {
        [rot[0] / len, rot[1] / len, rot[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// C ABI input for `TMEffectDust::FrameMove` (`20` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DustStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub base_y: f32,
    pub dropped_in: [u8; 4],
}

/// C ABI output for `TMEffectDust::FrameMove` (`32` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DustStepOutput {
    pub progress: f32,
    pub stone_y: [f32; 4],
    pub dropped_out: [u8; 4],
    pub just_impacted: [u8; 4],
    pub expired: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<DustStepInput>() == 20);
const _: () = assert!(core::mem::size_of::<DustStepOutput>() == 32);

/// Steps falling rocks in `TMEffectDust::FrameMove` (`client/src/effects/TMEffectDust.cpp`).
pub fn step_dust_stones(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    base_y: f32,
    dropped_in: [u8; 4],
) -> DustStepOutput {
    let progress = (server_time.wrapping_sub(start_time) as f32) / (life_time.max(1) as f32);
    if progress > 1.0 {
        return DustStepOutput {
            progress,
            stone_y: [base_y; 4],
            dropped_out: dropped_in,
            expired: 1,
            ..DustStepOutput::default()
        };
    }
    let mut stone_y = [base_y; 4];
    let mut dropped_out = dropped_in;
    let mut just_impacted = [0_u8; 4];
    for (((idx, sy), d_out), imp) in stone_y
        .iter_mut()
        .enumerate()
        .zip(&mut dropped_out)
        .zip(&mut just_impacted)
    {
        let raw_y = (base_y + 6.0 + (5 * idx) as f32) - progress * 21.0;
        if base_y > raw_y && *d_out == 0 {
            *d_out = 1;
            *imp = 1;
        }
        *sy = raw_y.max(base_y);
    }
    DustStepOutput {
        progress,
        stone_y,
        dropped_out,
        just_impacted,
        expired: 0,
        pad: [0; 3],
    }
}

/// Clamps `nSparkCount` to `0..=5`, fixing the uninitialized `m_nSparkCount` read in `TMEffectSpark.cpp:19`.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::particle_emitters_soa::{clamp_spark_count, safe_spark_lifetime};
///
/// assert_eq!(clamp_spark_count(12), 5);
/// assert_eq!(clamp_spark_count(-4), 0);
/// assert_eq!(safe_spark_lifetime(50), 0);
/// ```
#[inline]
pub fn clamp_spark_count(requested: i32) -> i32 {
    requested.clamp(0, 5)
}

/// Subtracts `100 ms` from `TMEffectSpark` lifetime without unsigned underflow.
#[inline]
pub const fn safe_spark_lifetime(life_time: u32) -> u32 {
    life_time.saturating_sub(100)
}

/// C ABI 5-segment lightning polyline output for `TMEffectSpark` and `TMEffectSpark2` (`164` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SparkChainOutput {
    pub seg_start: [[f32; 3]; 5],
    pub seg_end: [[f32; 3]; 5],
    pub shade_xz: [[f32; 2]; 5],
    pub count: i32,
}

const _: () = assert!(core::mem::size_of::<SparkChainOutput>() == 164);

/// Evaluates up to `5` jittered lightning segments and shade midpoints (`TMEffectSpark` / `TMEffectSpark2`).
pub fn step_spark_chain(
    start_pos: [f32; 3],
    end_pos: [f32; 3],
    raw_count: i32,
    range: f32,
    jitter_mod_9: &[[i32; 3]; 5],
) -> SparkChainOutput {
    let count = clamp_spark_count(raw_count) as usize;
    let mut out = SparkChainOutput {
        count: count as i32,
        ..SparkChainOutput::default()
    };
    if count == 0 {
        return out;
    }
    let mut prev = start_pos;
    let denom = count as f32;
    for (((idx, s_out), e_out), sh_out) in out
        .seg_start
        .iter_mut()
        .enumerate()
        .zip(&mut out.seg_end)
        .zip(&mut out.shade_xz)
        .take(count)
    {
        let p = ((idx + 1) as f32) / denom;
        let inv = 1.0 - p;
        let mut cur = [
            start_pos[0] * inv + end_pos[0] * p,
            start_pos[1] * inv + end_pos[1] * p,
            start_pos[2] * inv + end_pos[2] * p,
        ];
        if idx + 1 < count {
            let mut grade = ((count - idx) as f32) * 0.15;
            if grade > 0.3 {
                grade = 0.5;
            }
            let jit = jitter_mod_9[idx];
            cur[0] += ((jit[0].rem_euclid(9) - 5) as f32) * grade * range;
            cur[1] += ((jit[1].rem_euclid(9) - 5) as f32) * grade * range;
            cur[2] += ((jit[2].rem_euclid(9) - 5) as f32) * grade * range;
        }
        *s_out = prev;
        *e_out = cur;
        *sh_out = [0.5 * (prev[0] + cur[0]), 0.5 * (prev[2] + cur[2])];
        prev = cur;
    }
    out
}

/// Transforms bone-local endpoints by `mat_combined` and steps the 5-segment `TMEffectSpark2` chain.
pub fn step_spark2_bone_chain(
    local_start: [f32; 3],
    local_end: [f32; 3],
    mat_combined: &[f32; 16],
    range: f32,
    jitter_mod_9: &[[i32; 3]; 5],
) -> SparkChainOutput {
    let ws = transform_coord(local_start, mat_combined);
    let we = transform_coord(local_end, mat_combined);
    step_spark_chain(ws, we, 5, range, jitter_mod_9)
}

/// C ABI spawn configuration for `TMFireEffect` (`20` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireEffectConfig {
    pub dir: [f32; 3],
    pub length: f32,
    pub life_time: u32,
}

/// C ABI per-frame input for `TMFireEffect::FrameMove` (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FireEffectStepInput {
    pub server_time: u32,
    pub create_time: u32,
    pub life_time: u32,
    pub cur_entity: i32,
}

/// C ABI per-frame output for `TMFireEffect::FrameMove` (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FireEffectStepOutput {
    pub next_entity: i32,
    pub tex_offset: i32,
    pub scale_vel: f32,
    pub expired: u8,
    pub spawn_billboard: u8,
    pub pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<FireEffectConfig>() == 20);
const _: () = assert!(core::mem::size_of::<FireEffectStepInput>() == 16);
const _: () = assert!(core::mem::size_of::<FireEffectStepOutput>() == 16);

/// Initializes `TMFireEffect` normalized direction and safe `[1, 2500]` lifetime.
pub fn init_fire_effect(start_pos: [f32; 3], target_pos: [f32; 3]) -> FireEffectConfig {
    let (dx, dy, dz) = (
        target_pos[0] - start_pos[0],
        target_pos[1] - start_pos[1],
        target_pos[2] - start_pos[2],
    );
    let length = (dx * dx + dy * dy + dz * dz).sqrt();
    let dir = if length > 1e-6 {
        [dx / length, dy / length, dz / length]
    } else {
        [0.0, 0.0, 1.0]
    };
    let life_time = ((length * 1000.0 - 10.0).max(1.0) as u32).clamp(1, 2500);
    FireEffectConfig { dir, length, life_time }
}

/// Steps `TMFireEffect::FrameMove` (`client/src/effects/TMFireEffect.cpp`).
pub fn step_fire_effect(server_time: u32, create_time: u32, life_time: u32, cur_entity: i32) -> FireEffectStepOutput {
    if life_time != 0 && server_time > create_time && (server_time - create_time) > life_time {
        return FireEffectStepOutput {
            next_entity: cur_entity,
            expired: 1,
            ..FireEffectStepOutput::default()
        };
    }
    let dt = server_time.wrapping_sub(create_time);
    let progress = (dt as f32) / (life_time.max(1) as f32);
    if (0.0..1.0).contains(&progress) && (progress * 20.0) > (cur_entity as f32) {
        let next = cur_entity.saturating_add(1);
        return FireEffectStepOutput {
            next_entity: next,
            tex_offset: next.rem_euclid(2),
            scale_vel: (next as f32) * 0.0002,
            expired: 0,
            spawn_billboard: 1,
            pad: [0; 2],
        };
    }
    FireEffectStepOutput {
        next_entity: cur_entity,
        ..FireEffectStepOutput::default()
    }
}

/// Evaluates ballistic firework shell/spark trajectory (`TMEffectFireWork`, `p0 + v0 * t + 0.5 * g * t^2`).
#[inline]
pub fn step_firework_particle(
    init_pos: [f32; 3],
    init_vel: [f32; 3],
    elapsed_s: f32,
    life_s: f32,
) -> ([f32; 3], f32, u8) {
    let t = elapsed_s.max(0.0);
    let pos = [
        init_pos[0] + init_vel[0] * t,
        init_pos[1] + init_vel[1] * t - 4.9 * t * t,
        init_pos[2] + init_vel[2] * t,
    ];
    let maturity = if life_s > 1e-6 {
        (t / life_s).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (pos, maturity, u8::from(life_s > 0.0 && t <= life_s))
}

/// Evaluates parabolic gold-drop arc (`TMEffectGold`).
#[inline]
pub fn step_gold_arc(start: [f32; 3], end: [f32; 3], peak_h: f32, progress: f32) -> ([f32; 3], u8) {
    let p = progress.clamp(0.0, 1.0);
    let inv = 1.0 - p;
    let pos = [
        start[0] * inv + end[0] * p,
        start[1] * inv + end[1] * p + (p * LEGACY_PI).sin() * peak_h,
        start[2] * inv + end[2] * p,
    ];
    (pos, u8::from(progress <= 1.0))
}
