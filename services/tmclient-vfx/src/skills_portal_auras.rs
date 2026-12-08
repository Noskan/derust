//! Deterministic Safe Rust portal, holy-touch, haste, speed-up, cure, heal, heaven-dust,
//! and poison buff helpers (**Wave 13**).

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

const HASTE_COLORS: [u32; 5] = [0xFFFF_0000, 0xFFAA_00FF, 0xFF00_AA00, 0xFFFF_EEFF, 0xFFFF_AA00];

/// Resolves `TMSkillTownPortal` initial tint (`2 -> 0x55FF`, `3 -> 0xFF5500`, else `0xFFFF_FFFF`).
#[inline]
pub const fn resolve_town_portal_color(n_type: i32) -> u32 {
    match n_type {
        2 => 0x0000_55FF,
        3 => 0x00FF_5500,
        _ => 0xFFFF_FFFF,
    }
}

/// C ABI input for `TMSkillTownPortal::FrameMove` (`32` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TownPortalStepInput {
    pub server_time: u32,
    pub start_time: u32,
    pub life_time: u32,
    pub last_time: u32,
    pub n_type: i32,
    pub rgb: [u32; 3],
}

/// C ABI output for `TMSkillTownPortal::FrameMove` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TownPortalStepOutput {
    pub progress: f32,
    pub angle: f32,
    pub scale_hv: f32,
    pub ring_y_offset: f32,
    pub vertex_diffuse: u32,
    pub spawn_ring: u8,
    pub expired: u8,
    pub pad: [u8; 2],
}

const _: () = assert!(core::mem::size_of::<TownPortalStepInput>() == 32);
const _: () = assert!(core::mem::size_of::<TownPortalStepOutput>() == 24);

/// Steps `TMSkillTownPortal::FrameMove` (`client/src/skills/TMSkillTownPortal.cpp`).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skills_aoe_buffs::step_town_portal;
///
/// let out = step_town_portal(1500, 1000, 1000, 1200, 2, [0, 0x55, 0xFF]);
/// assert_eq!(out.expired, 0);
/// assert_eq!(out.spawn_ring, 1);
/// assert!((out.ring_y_offset - 1.0).abs() < 1e-5);
/// ```
pub fn step_town_portal(
    server_time: u32,
    start_time: u32,
    life_time: u32,
    last_time: u32,
    n_type: i32,
    rgb: [u32; 3],
) -> TownPortalStepOutput {
    let progress = ((server_time.wrapping_sub(start_time) as i32) as f32) / (life_time.max(1) as f32);
    if progress > 1.0 {
        return TownPortalStepOutput {
            progress,
            expired: 1,
            ..TownPortalStepOutput::default()
        };
    }
    let f_dif = (progress * LEGACY_PI).sin().abs();
    let vertex_diffuse = pack_argb_f32(0.0, rgb[0] as f32 * f_dif, rgb[1] as f32 * f_dif, rgb[2] as f32 * f_dif);
    let scale_hv = if n_type == 1 {
        progress * 0.7 + 0.2
    } else {
        f_dif * 0.5 + 0.5
    };
    let spawn_ring = u8::from((server_time.wrapping_sub(last_time) as i32) > 100);
    TownPortalStepOutput {
        progress,
        angle: progress * LEGACY_PI,
        scale_hv,
        ring_y_offset: progress * 2.0,
        vertex_diffuse,
        spawn_ring,
        expired: 0,
        pad: [0; 2],
    }
}

/// C ABI configuration for `TMSkillHolyTouch` (`16` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HolyTouchConfig {
    pub ring_color: u32,
    pub shade_color: u32,
    pub sound_index: i32,
    pub spawn_pillars: u8,
    pub spawn_particles: u8,
    pub pad: [u8; 2],
}

/// C ABI configuration for `TMSkillHaste` (`12` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HasteConfig {
    pub particle_color: u32,
    pub ray_tex_index: i32,
    pub tint_ray: u8,
    pub pad: [u8; 3],
}

const _: () = assert!(core::mem::size_of::<HolyTouchConfig>() == 16);
const _: () = assert!(core::mem::size_of::<HasteConfig>() == 12);

/// Resolves `(ring_color, shade_color, sound_index, spawn_pillars, spawn_particles)` for `TMSkillHolyTouch`.
#[inline]
pub const fn resolve_holy_touch_config(n_type: i32) -> (u32, u32, i32, u8, u8) {
    match n_type {
        0 => (0xFFAA_AAAA, 0x5555_5555, 159, 1, 1),
        1 => (0xFFAA_77FF, 0x5555_3388, 158, 0, 0),
        2 => (0xFFAA_0000, 0x5588_3333, 159, 0, 1),
        _ => (0xFFFF_FFFF, 0x5555_5555, 159, 0, 0),
    }
}

/// Resolves `(particle_color, ray_tex_index, tint_ray)` for `TMSkillHaste` with safe `0..=4` bounds guard.
#[inline]
pub fn resolve_haste_config(n_type: i32) -> (u32, i32, u8) {
    let col = HASTE_COLORS[n_type.clamp(0, 4) as usize];
    let (tex, tint) = match n_type {
        1 => (51, 0),
        2..=4 => (122, 1),
        _ => (52, 0),
    };
    (col, tex, tint)
}

/// Resolves `(ring_scale, flare_scale, sound_index)` for `TMSkillSpeedUp`.
#[inline]
pub fn resolve_speed_up_config(n_type: i32) -> (f32, f32, i32) {
    let base = (n_type as f32) * 1.5;
    (base + 0.01, base + 1.5, if n_type == 1 { 154 } else { 166 })
}

/// Resolves FPS-adaptive `(particle_count, billboard_count)` for `TMSkillCure`.
#[inline]
pub fn resolve_cure_counts(fps: f32) -> (i32, i32) {
    let p = resolve_fps_particle_count(fps, 16, 12, 8, 2);
    let b = if fps < 10.0 {
        2
    } else if fps < 25.0 {
        4
    } else {
        5
    };
    (p, b)
}

/// Resolves FPS-adaptive particle burst count for `TMSkillHeal`, `TMSkillHeavensDust`, and `TMSkillCure`.
#[inline]
pub fn resolve_fps_particle_count(fps: f32, high: i32, under_30: i32, under_20: i32, under_10: i32) -> i32 {
    if fps < 10.0 {
        under_10
    } else if fps < 20.0 {
        under_20
    } else if fps < 30.0 {
        under_30
    } else {
        high
    }
}

/// Resolves billboard uniform scale for `TMSkillPoison` (`n_type == 0` small cloud vs large cloud).
#[inline]
pub fn resolve_poison_billboard_scale(n_type: i32, rand_mod_5: i32) -> f32 {
    let r = rand_mod_5.rem_euclid(5) as f32;
    if n_type == 0 {
        r * 0.1 + 0.2
    } else {
        (r + 5.0) * 4.0 + 1.0
    }
}
