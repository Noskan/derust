//! Contiguous Struct-of-Arrays (SoA) batch arena for SIMD-friendly camera-facing
//! billboard lifetime, velocity/gravity, and saturating ARGB stepping.

use crate::billboard_trajectory::{LEGACY_PI, clamp_u8_from_f32, pack_argb, pack_argb_f32};

/// Contiguous Struct-of-Arrays batch arena for SIMD-friendly billboard stepping.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::billboard_soa::BillboardBatchSoA;
///
/// let mut batch = BillboardBatchSoA::with_capacity(2);
/// batch.push([0.0, 1.0, 0.0], [0.0, 2.0, 0.0], -1.0, 1000, 1000, 1, 0.7, 0xFFFF_8040);
/// batch.step_batch(1500, 0.016);
/// assert_eq!(batch.alive_out[0], 1);
/// assert!(batch.diffuse_out[0] > 0);
/// ```
#[derive(Clone, Debug, Default)]
pub struct BillboardBatchSoA {
    /// World X coordinate lane.
    pub pos_x: Vec<f32>,
    /// World Y coordinate lane.
    pub pos_y: Vec<f32>,
    /// World Z coordinate lane.
    pub pos_z: Vec<f32>,
    /// Velocity X lane (units/sec).
    pub vel_x: Vec<f32>,
    /// Velocity Y lane (units/sec).
    pub vel_y: Vec<f32>,
    /// Velocity Z lane (units/sec).
    pub vel_z: Vec<f32>,
    /// Vertical gravity acceleration lane (units/sec^2).
    pub gravity: Vec<f32>,
    /// Creation timestamps (ms).
    pub create_time: Vec<u32>,
    /// Total lifetimes (ms).
    pub life_time: Vec<u32>,
    /// Fade curve selector lane (`0..=4`).
    pub fade_mode: Vec<i32>,
    /// Pulse baseline alpha lane.
    pub base_alpha: Vec<f32>,
    /// Packed `0xAARRGGBB` base color lane.
    pub base_color: Vec<u32>,
    /// Output normalized progress lane.
    pub progress_out: Vec<f32>,
    /// Output saturating `0xAARRGGBB` diffuse lane.
    pub diffuse_out: Vec<u32>,
    /// Output alive flag lane (`1` alive, `0` expired).
    pub alive_out: Vec<u8>,
}

impl BillboardBatchSoA {
    /// Pre-allocates all SoA lanes for `capacity` billboards.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            pos_x: Vec::with_capacity(capacity),
            pos_y: Vec::with_capacity(capacity),
            pos_z: Vec::with_capacity(capacity),
            vel_x: Vec::with_capacity(capacity),
            vel_y: Vec::with_capacity(capacity),
            vel_z: Vec::with_capacity(capacity),
            gravity: Vec::with_capacity(capacity),
            create_time: Vec::with_capacity(capacity),
            life_time: Vec::with_capacity(capacity),
            fade_mode: Vec::with_capacity(capacity),
            base_alpha: Vec::with_capacity(capacity),
            base_color: Vec::with_capacity(capacity),
            progress_out: Vec::with_capacity(capacity),
            diffuse_out: Vec::with_capacity(capacity),
            alive_out: Vec::with_capacity(capacity),
        }
    }

    /// Clears all lanes while retaining allocated heap capacity.
    pub fn clear(&mut self) {
        self.pos_x.clear();
        self.pos_y.clear();
        self.pos_z.clear();
        self.vel_x.clear();
        self.vel_y.clear();
        self.vel_z.clear();
        self.gravity.clear();
        self.create_time.clear();
        self.life_time.clear();
        self.fade_mode.clear();
        self.base_alpha.clear();
        self.base_color.clear();
        self.progress_out.clear();
        self.diffuse_out.clear();
        self.alive_out.clear();
    }

    /// Appends one billboard particle into all SoA lanes.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        pos: [f32; 3],
        vel: [f32; 3],
        grav: f32,
        create_ms: u32,
        life_ms: u32,
        fade: i32,
        base_alpha: f32,
        color: u32,
    ) {
        self.pos_x.push(pos[0]);
        self.pos_y.push(pos[1]);
        self.pos_z.push(pos[2]);
        self.vel_x.push(vel[0]);
        self.vel_y.push(vel[1]);
        self.vel_z.push(vel[2]);
        self.gravity.push(grav);
        self.create_time.push(create_ms);
        self.life_time.push(life_ms);
        self.fade_mode.push(fade);
        self.base_alpha.push(base_alpha);
        self.base_color.push(color);
        self.progress_out.push(0.0);
        self.diffuse_out.push(color);
        self.alive_out.push(1);
    }

    /// Integrates velocity/gravity, lifetime progress, and saturating ARGB fade across all lanes.
    pub fn step_batch(&mut self, server_time: u32, dt_sec: f32) {
        let fade2_sin_lut: [f32; 15] = core::array::from_fn(|slot| {
            let f_vel = (server_time.wrapping_add(200 * (slot as u32)) % 3000) as f32 / 3000.0;
            ((f_vel * LEGACY_PI) * 2.0).sin().abs()
        });
        for (((px, py), pz), (((vx, vy), vz), &g)) in
            self.pos_x.iter_mut().zip(&mut self.pos_y).zip(&mut self.pos_z).zip(
                self.vel_x
                    .iter_mut()
                    .zip(&mut self.vel_y)
                    .zip(&mut self.vel_z)
                    .zip(&self.gravity),
            )
        {
            *vy += g * dt_sec;
            *px += *vx * dt_sec;
            *py += *vy * dt_sec;
            *pz += *vz * dt_sec;
        }
        for (idx, (((((&ct, &lt), &fade), &b_alpha), &b_col), ((prog, diff), alive))) in self
            .create_time
            .iter()
            .zip(&self.life_time)
            .zip(&self.fade_mode)
            .zip(&self.base_alpha)
            .zip(&self.base_color)
            .zip(
                self.progress_out
                    .iter_mut()
                    .zip(&mut self.diffuse_out)
                    .zip(&mut self.alive_out),
            )
            .enumerate()
        {
            let eff_ct = if ct == 0 { server_time } else { ct };
            let spent = if server_time < eff_ct {
                lt as i32
            } else {
                server_time.wrapping_sub(eff_ct) as i32
            };
            if lt != 0 && (lt as i32) <= spent {
                *alive = 0;
                *prog = 1.0;
                *diff = 0;
                continue;
            }
            *alive = 1;
            let p = if lt != 0 {
                ((spent as f32) / (lt as f32)).clamp(0.0, 1.0)
            } else {
                *prog
            };
            *prog = p;
            let (ba, br, bg, bb) = (
                ((b_col >> 24) & 0xFF) as u8,
                ((b_col >> 16) & 0xFF) as u8,
                ((b_col >> 8) & 0xFF) as u8,
                (b_col & 0xFF) as u8,
            );
            let a_f = f32::from(ba);
            *diff = match fade {
                1 => {
                    let f = (p * LEGACY_PI).sin().max(0.0);
                    pack_argb_f32(a_f * f, f32::from(br) * f, f32::from(bg) * f, f32::from(bb) * f)
                }
                2 => {
                    let f = (1.0 - b_alpha) * fade2_sin_lut[(idx % 100) % 15] + b_alpha;
                    pack_argb_f32(a_f * f, f32::from(br) * f, f32::from(bg) * f, f32::from(bb) * f)
                }
                3 => pack_argb(clamp_u8_from_f32(a_f * (p * LEGACY_PI).sin()), br, bg, bb),
                4 => {
                    let f = if p >= 0.3 { 1.0 - ((p - 0.3) * 1.428) } else { p * 3.33 };
                    pack_argb(clamp_u8_from_f32(a_f * f), br, bg, bb)
                }
                _ => b_col,
            };
        }
    }
}
