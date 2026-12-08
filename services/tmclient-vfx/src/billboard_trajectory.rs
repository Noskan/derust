//! Saturating `0..=255` ARGB channel clamping, fade-in/fade-out/pulse color evaluators,
//! and the 17 parametric particle trajectory curves of `TMEffectBillBoard`.

/// Legacy Direct3D9 `PI` literal used in `TMEffectBillBoard.cpp` (`3.1415927f`).
pub const LEGACY_PI: f32 = core::f32::consts::PI;

/// Converts an `f32` channel intensity to `u8` with NaN-safe saturating `0..=255` clamping.
///
/// Eliminates C++ negative-float-to-`unsigned int` Undefined Behavior when
/// `sinf(1.0 * 3.1415927f) == -8.74e-8f < 0.0` and prevents `> 255` channel bit-wrap flicker.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::billboard_trajectory::clamp_u8_from_f32;
///
/// assert_eq!(clamp_u8_from_f32(-12.5), 0);
/// assert_eq!(clamp_u8_from_f32(f32::NAN), 0);
/// assert_eq!(clamp_u8_from_f32(127.9), 127);
/// assert_eq!(clamp_u8_from_f32(999.0), 255);
/// ```
#[inline]
pub fn clamp_u8_from_f32(val: f32) -> u8 {
    if val.is_nan() { 0 } else { val.clamp(0.0, 255.0) as u8 }
}

/// Packs `(a, r, g, b)` byte channels into `0xAARRGGBB`.
#[inline]
pub const fn pack_argb(a: u8, r: u8, g: u8, b: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Saturates floating-point `(a, r, g, b)` channels to `0..=255` and packs `0xAARRGGBB`.
#[inline]
pub fn pack_argb_f32(a: f32, r: f32, g: f32, b: f32) -> u32 {
    pack_argb(
        clamp_u8_from_f32(a),
        clamp_u8_from_f32(r),
        clamp_u8_from_f32(g),
        clamp_u8_from_f32(b),
    )
}

/// Evaluates `m_nFade` (`0..=4`) into a saturating `0xAARRGGBB` vertex color.
#[inline]
pub fn eval_billboard_fade_diffuse(
    fade_mode: i32,
    progress: f32,
    base_alpha: f32,
    server_time: u32,
    phase_mod_100: u32,
    rgba: [u32; 4],
    current_diffuse: u32,
) -> u32 {
    let (a, r, g, b) = (
        rgba[0].min(255) as f32,
        rgba[1].min(255) as f32,
        rgba[2].min(255) as f32,
        rgba[3].min(255) as f32,
    );
    match fade_mode {
        1 => {
            let f = (progress * LEGACY_PI).sin().max(0.0);
            pack_argb_f32(a * f, r * f, g * f, b * f)
        }
        2 => {
            let f_other = 1.0 - base_alpha;
            let f_vel = (server_time.wrapping_add(200_u32.wrapping_mul(phase_mod_100 % 100)) % 3000) as f32 / 3000.0;
            let f = f_other * ((f_vel * LEGACY_PI) * 2.0).sin().abs() + base_alpha;
            pack_argb_f32(a * f, r * f, g * f, b * f)
        }
        3 => {
            let da = clamp_u8_from_f32(a * (progress * LEGACY_PI).sin());
            pack_argb(
                da,
                rgba[1].min(255) as u8,
                rgba[2].min(255) as u8,
                rgba[3].min(255) as u8,
            )
        }
        4 => {
            let f = if progress >= 0.3 {
                1.0 - ((progress - 0.3) * 1.428)
            } else {
                progress * 3.33
            };
            let da = clamp_u8_from_f32(a * f);
            pack_argb(
                da,
                rgba[1].min(255) as u8,
                rgba[2].min(255) as u8,
                rgba[3].min(255) as u8,
            )
        }
        _ => current_diffuse,
    }
}

/// Evaluates all 17 `TMEffectBillBoard` particle trajectories (`m_nParticleType` `1..=17`).
#[allow(clippy::too_many_arguments)]
#[inline]
pub fn eval_billboard_trajectory(
    particle_type: i32,
    progress: f32,
    server_time: u32,
    timespent: i32,
    has_owner: i32,
    mut pos: [f32; 3],
    sp: [f32; 3],
    dir: [f32; 3],
    owner_target_pos: [f32; 3],
    h: f32,
    v: f32,
    circle_speed: f32,
    mut rot_axis_angle: f32,
) -> ([f32; 3], f32) {
    let ang_base = (progress * LEGACY_PI) * circle_speed;
    match particle_type {
        1 => pos[1] = progress * v + sp[1],
        2 => {
            pos[1] = progress * v + sp[1];
            pos[0] = ang_base.sin() * h + sp[0];
        }
        3 => {
            pos[1] = progress * v + sp[1];
            pos[0] = ang_base.sin() * h + sp[0];
            pos[2] = ang_base.cos() * h + sp[2];
        }
        4 => {
            pos[1] = progress * v + sp[1];
            pos[0] = ang_base.sin() * h + sp[0];
            pos[2] = progress * h + sp[2];
        }
        5 => {
            pos[1] = progress * v + sp[1];
            pos[0] = progress * h + sp[0];
            pos[2] = ang_base.sin() * h + sp[2];
        }
        6 => {
            pos[1] = (ang_base * 6.0).sin() * v + sp[1];
            pos[0] = progress * h + sp[0];
            pos[2] = ang_base.sin() * h + sp[2];
        }
        7 => {
            pos[1] = (ang_base * 6.0).cos() * v + sp[1];
            pos[0] = ang_base.cos() * h + sp[0];
            pos[2] = progress * h + sp[2];
        }
        8 => {
            pos[1] = (ang_base * 6.0).cos() * v + sp[1];
            pos[0] = (progress * ang_base.cos()) * h + sp[0];
            pos[2] = (progress * ang_base.sin()) * h + sp[2];
        }
        9 => {
            if has_owner != 0 {
                let inv = 1.0 - progress;
                pos[0] = inv * sp[0] + owner_target_pos[0] * progress;
                pos[1] = inv * sp[1] + owner_target_pos[1] * progress;
                pos[2] = inv * sp[2] + owner_target_pos[2] * progress;
            }
        }
        10 => {
            let a2 = ((server_time % 2000) as f32 / 2000.0) * LEGACY_PI * 2.0;
            pos[0] += a2.sin() * h;
            pos[1] += a2.cos() * v;
            pos[2] += a2.cos() * h;
        }
        11 => {
            pos[0] = progress * h + sp[0];
            pos[1] = progress * v + sp[1];
        }
        12 => {
            pos[0] = progress * h + sp[0];
            pos[1] = progress * v + sp[1];
            pos[2] = progress * h + sp[2];
        }
        13 => {
            let scale_d = if progress >= 0.2 {
                2.0 + progress * 0.3
            } else {
                progress * 10.0
            };
            for ((p, &s), &d) in pos.iter_mut().zip(&sp).zip(&dir) {
                *p = s + d * scale_d;
            }
        }
        14 => rot_axis_angle = (progress * 0.1) * LEGACY_PI,
        15 => rot_axis_angle = (-progress * 0.1) * LEGACY_PI,
        16 => {
            let a2 = ((timespent.rem_euclid(2000) as f32) / 2000.0) * LEGACY_PI * 2.0;
            pos[0] += a2.sin() * h;
            pos[1] += a2.cos() * v;
            pos[2] += a2.cos() * h;
        }
        17 => {
            for ((p, &s), &d) in pos.iter_mut().zip(&sp).zip(&dir) {
                *p = s + d * (progress * 5.0);
            }
        }
        _ => {}
    }
    (pos, rot_axis_angle)
}
