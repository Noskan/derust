//! Contiguous Struct-of-Arrays (SoA) batch stepper for Wave 13 melee, shield, portal,
//! spirit-change, freeze-blade, and radial explosion skills.

use core::f32::consts::FRAC_PI_2;

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

/// Pre-allocated Struct-of-Arrays arena stepping Wave 13 skills across 6 modes with
/// precomputed trajectory yaw/extrapolated endpoints and safe `0..=4` / `0..=2` bounds flags.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skills_aoe_buffs::Wave13SkillBatchSoA;
///
/// let mut batch = Wave13SkillBatchSoA::with_capacity(4);
/// batch.push(1, 5, 1000, 1000, [0.0, 1.5, 0.0], [10.0, 1.5, 10.0], 0xFFFF_8844);
/// assert_eq!(batch.out_lightmap_ok[0], 0);
/// batch.step_batch(1400);
/// assert_eq!(batch.out_alive[0], 1);
/// ```
#[derive(Clone, Debug, Default)]
pub struct Wave13SkillBatchSoA {
    pub kind: Vec<i32>,
    pub sub_level: Vec<i32>,
    pub start_ms: Vec<u32>,
    pub life_ms: Vec<u32>,
    pub start_x: Vec<f32>,
    pub start_y: Vec<f32>,
    pub start_z: Vec<f32>,
    pub extrap_x: Vec<f32>,
    pub extrap_y: Vec<f32>,
    pub extrap_z: Vec<f32>,
    pub base_yaw: Vec<f32>,
    pub rgb_f32: Vec<[f32; 3]>,
    pub out_x: Vec<f32>,
    pub out_y: Vec<f32>,
    pub out_z: Vec<f32>,
    pub out_angle: Vec<f32>,
    pub out_diffuse: Vec<u32>,
    pub out_lightmap_ok: Vec<u8>,
    pub out_alive: Vec<u8>,
}

impl Wave13SkillBatchSoA {
    /// Pre-allocates all SoA columns for `cap` skill instances.
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            kind: Vec::with_capacity(cap),
            sub_level: Vec::with_capacity(cap),
            start_ms: Vec::with_capacity(cap),
            life_ms: Vec::with_capacity(cap),
            start_x: Vec::with_capacity(cap),
            start_y: Vec::with_capacity(cap),
            start_z: Vec::with_capacity(cap),
            extrap_x: Vec::with_capacity(cap),
            extrap_y: Vec::with_capacity(cap),
            extrap_z: Vec::with_capacity(cap),
            base_yaw: Vec::with_capacity(cap),
            rgb_f32: Vec::with_capacity(cap),
            out_x: Vec::with_capacity(cap),
            out_y: Vec::with_capacity(cap),
            out_z: Vec::with_capacity(cap),
            out_angle: Vec::with_capacity(cap),
            out_diffuse: Vec::with_capacity(cap),
            out_lightmap_ok: Vec::with_capacity(cap),
            out_alive: Vec::with_capacity(cap),
        }
    }

    /// Resets length to `0` while keeping allocated capacity.
    pub fn clear(&mut self) {
        self.kind.clear();
        self.sub_level.clear();
        self.start_ms.clear();
        self.life_ms.clear();
        self.start_x.clear();
        self.start_y.clear();
        self.start_z.clear();
        self.extrap_x.clear();
        self.extrap_y.clear();
        self.extrap_z.clear();
        self.base_yaw.clear();
        self.rgb_f32.clear();
        self.out_x.clear();
        self.out_y.clear();
        self.out_z.clear();
        self.out_angle.clear();
        self.out_diffuse.clear();
        self.out_lightmap_ok.clear();
        self.out_alive.clear();
    }

    /// Appends one Wave 13 skill instance, precomputing `atan2` yaw and extrapolated endpoints once.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        kind: i32,
        sub_level: i32,
        start_ms: u32,
        life_ms: u32,
        start: [f32; 3],
        target: [f32; 3],
        color: u32,
    ) {
        let (dx, dy, dz) = (target[0] - start[0], target[1] - start[1], target[2] - start[2]);
        let mult = if sub_level == 4 { 2.0 } else { 3.0 };
        let yaw = if kind == 1 { dx.atan2(dz) - FRAC_PI_2 } else { 0.0 };
        self.kind.push(kind);
        self.sub_level.push(sub_level);
        self.start_ms.push(start_ms);
        self.life_ms.push(life_ms.max(1));
        self.start_x.push(start[0]);
        self.start_y.push(start[1]);
        self.start_z.push(start[2]);
        self.extrap_x.push(target[0] + dx * mult);
        self.extrap_y.push(target[1] + dy * mult);
        self.extrap_z.push(target[2] + dz * mult);
        self.base_yaw.push(yaw);
        self.rgb_f32.push([
            ((color >> 16) & 0xFF) as f32,
            ((color >> 8) & 0xFF) as f32,
            (color & 0xFF) as f32,
        ]);
        self.out_x.push(start[0]);
        self.out_y.push(start[1]);
        self.out_z.push(start[2]);
        self.out_angle.push(0.0);
        self.out_diffuse.push(color);
        let lm_ok = if kind == 5 {
            (0..=2).contains(&sub_level)
        } else {
            (0..=4).contains(&sub_level)
        };
        self.out_lightmap_ok.push(u8::from(lm_ok));
        self.out_alive.push(1);
    }

    /// Steps all Wave 13 skills in-place at `server_time` with zero `atan2` or heap allocations.
    pub fn step_batch(&mut self, server_time: u32) {
        for (
            ((((&kd, &sl), (&sm, &lf)), (((&sx, &sy), &sz), ((&ex, &ey), &ez))), (&yaw, &rgb)),
            (((ox, oy), oz), ((oa, od), oal)),
        ) in self
            .kind
            .iter()
            .zip(&self.sub_level)
            .zip(self.start_ms.iter().zip(&self.life_ms))
            .zip(
                self.start_x
                    .iter()
                    .zip(&self.start_y)
                    .zip(&self.start_z)
                    .zip(self.extrap_x.iter().zip(&self.extrap_y).zip(&self.extrap_z)),
            )
            .zip(self.base_yaw.iter().zip(&self.rgb_f32))
            .zip(
                self.out_x.iter_mut().zip(&mut self.out_y).zip(&mut self.out_z).zip(
                    self.out_angle
                        .iter_mut()
                        .zip(&mut self.out_diffuse)
                        .zip(&mut self.out_alive),
                ),
            )
        {
            let prog = (server_time.saturating_sub(sm) as f32) / (lf as f32);
            if prog > 1.0 || (kd == 1 && sl == 4 && prog > 0.5) {
                *oal = 0;
                continue;
            }
            *oal = 1;
            match kd {
                0 => {
                    let dif = (prog * LEGACY_PI).sin().abs();
                    *ox = sx;
                    *oy = sy + if sl == 3 { dif } else { 0.0 };
                    *oz = sz;
                    *oa = prog * LEGACY_PI * 2.0;
                    let a = if sl == 4 { 255.0 * dif * 0.5 } else { 0.0 };
                    let w = if sl == 4 { dif * 0.5 } else { dif };
                    *od = pack_argb_f32(a, rgb[0] * w, rgb[1] * w, rgb[2] * w);
                }
                1 => {
                    let inv = 1.0 - prog;
                    *ox = sx * inv + ex * prog;
                    *oy = sy * inv + ey * prog;
                    *oz = sz * inv + ez * prog;
                    *oa = yaw;
                }
                2 => {
                    let dif = (prog * LEGACY_PI).sin().abs();
                    *ox = sx;
                    *oy = sy + prog * 2.0;
                    *oz = sz;
                    *oa = prog * LEGACY_PI;
                    *od = pack_argb_f32(0.0, rgb[0] * dif, rgb[1] * dif, rgb[2] * dif);
                }
                3 => {
                    let fade = if prog > 0.7 {
                        (1.0 - (prog - 0.7) / 0.3).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    *od = pack_argb_f32(255.0 * fade, 255.0 * prog * fade, 0.0, 255.0 * (1.0 - prog) * fade);
                    *oa = prog * 14.0;
                }
                4 => {
                    let w = if prog >= 0.6 {
                        (((prog - 0.6) * 1.25) * LEGACY_PI).cos().max(0.0)
                    } else {
                        1.0
                    };
                    *od = pack_argb_f32(85.0 * w, 17.0 * w, 51.0 * w, 102.0 * w);
                    *oa = prog * 5.0 + FRAC_PI_2;
                }
                _ => {
                    *ox = sx + prog * 6.0;
                    *oz = sz + prog * 6.0;
                }
            }
        }
    }
}
