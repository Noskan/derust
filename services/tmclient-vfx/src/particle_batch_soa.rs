//! Contiguous Struct-of-Arrays (SoA) particle emitter batch arena for Wave 13 ballistic
//! velocity, gravity, radial growth, and 100-phase LUT-accelerated ARGB fade kernels.

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

/// Pre-allocated Struct-of-Arrays particle emitter arena for Wave 13 ballistic & fade workloads.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::particle_emitters_soa::ParticleEmitterBatchSoA;
///
/// let mut batch = ParticleEmitterBatchSoA::with_capacity(4);
/// batch.push([0.0, 5.0, 0.0], [1.0, 2.0, 0.0], -4.9, 1000, 1000, 1, 0xFF80_4020, 0.5, 0.001);
/// batch.step_batch(1500, 0.016);
/// assert_eq!(batch.out_alive[0], 1);
/// assert!((batch.out_scale[0] - 1.0).abs() < 1e-6);
/// ```
#[derive(Clone, Debug, Default)]
pub struct ParticleEmitterBatchSoA {
    pub pos_x: Vec<f32>,
    pub pos_y: Vec<f32>,
    pub pos_z: Vec<f32>,
    pub vel_x: Vec<f32>,
    pub vel_y: Vec<f32>,
    pub vel_z: Vec<f32>,
    pub acc_y: Vec<f32>,
    pub create_ms: Vec<u32>,
    pub life_ms: Vec<u32>,
    pub fade_mode: Vec<i32>,
    pub rgba_f32: Vec<[f32; 4]>,
    pub base_scale: Vec<f32>,
    pub scale_vel: Vec<f32>,
    pub out_scale: Vec<f32>,
    pub out_diffuse: Vec<u32>,
    pub out_alive: Vec<u8>,
}

impl ParticleEmitterBatchSoA {
    /// Pre-allocates all SoA columns for `cap` emitter particles.
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            pos_x: Vec::with_capacity(cap),
            pos_y: Vec::with_capacity(cap),
            pos_z: Vec::with_capacity(cap),
            vel_x: Vec::with_capacity(cap),
            vel_y: Vec::with_capacity(cap),
            vel_z: Vec::with_capacity(cap),
            acc_y: Vec::with_capacity(cap),
            create_ms: Vec::with_capacity(cap),
            life_ms: Vec::with_capacity(cap),
            fade_mode: Vec::with_capacity(cap),
            rgba_f32: Vec::with_capacity(cap),
            base_scale: Vec::with_capacity(cap),
            scale_vel: Vec::with_capacity(cap),
            out_scale: Vec::with_capacity(cap),
            out_diffuse: Vec::with_capacity(cap),
            out_alive: Vec::with_capacity(cap),
        }
    }

    /// Resets length to `0` while keeping allocated capacity.
    pub fn clear(&mut self) {
        self.pos_x.clear();
        self.pos_y.clear();
        self.pos_z.clear();
        self.vel_x.clear();
        self.vel_y.clear();
        self.vel_z.clear();
        self.acc_y.clear();
        self.create_ms.clear();
        self.life_ms.clear();
        self.fade_mode.clear();
        self.rgba_f32.clear();
        self.base_scale.clear();
        self.scale_vel.clear();
        self.out_scale.clear();
        self.out_diffuse.clear();
        self.out_alive.clear();
    }

    /// Appends one particle emitter slot, pre-unpacking `0xAARRGGBB` into `[f32; 4]`.
    #[allow(clippy::too_many_arguments)]
    pub fn push(
        &mut self,
        pos: [f32; 3],
        vel: [f32; 3],
        acc_y: f32,
        create_ms: u32,
        life_ms: u32,
        fade_mode: i32,
        color: u32,
        base_scale: f32,
        scale_vel: f32,
    ) {
        self.pos_x.push(pos[0]);
        self.pos_y.push(pos[1]);
        self.pos_z.push(pos[2]);
        self.vel_x.push(vel[0]);
        self.vel_y.push(vel[1]);
        self.vel_z.push(vel[2]);
        self.acc_y.push(acc_y);
        self.create_ms.push(create_ms);
        self.life_ms.push(life_ms);
        self.fade_mode.push(fade_mode);
        self.rgba_f32.push([
            ((color >> 24) & 0xFF) as f32,
            ((color >> 16) & 0xFF) as f32,
            ((color >> 8) & 0xFF) as f32,
            (color & 0xFF) as f32,
        ]);
        self.base_scale.push(base_scale);
        self.scale_vel.push(scale_vel);
        self.out_scale.push(base_scale);
        self.out_diffuse.push(color);
        self.out_alive.push(1);
    }

    /// Steps all particles in-place at `server_time` using a 100-entry pulse LUT for `fade_mode == 2`.
    pub fn step_batch(&mut self, server_time: u32, dt_s: f32) {
        let fade2_lut: [f32; 100] = core::array::from_fn(|ph| {
            let f_vel = ((server_time.wrapping_add(200 * (ph as u32))) % 5000) as f32 / 5000.0;
            0.2 * (f_vel * LEGACY_PI * 2.0).sin().abs() + 0.8
        });

        for (
            idx,
            ((((px, py), pz), ((&vx, vy), (&vz, &ay))), (((&cr, &lf), (&fm, &rgba)), ((&bs, &sv), ((osc, od), oal)))),
        ) in self
            .pos_x
            .iter_mut()
            .zip(&mut self.pos_y)
            .zip(&mut self.pos_z)
            .zip(
                self.vel_x
                    .iter()
                    .zip(&mut self.vel_y)
                    .zip(self.vel_z.iter().zip(&self.acc_y)),
            )
            .zip(
                self.create_ms
                    .iter()
                    .zip(&self.life_ms)
                    .zip(self.fade_mode.iter().zip(&self.rgba_f32))
                    .zip(
                        self.base_scale.iter().zip(&self.scale_vel).zip(
                            self.out_scale
                                .iter_mut()
                                .zip(&mut self.out_diffuse)
                                .zip(&mut self.out_alive),
                        ),
                    ),
            )
            .enumerate()
        {
            let dt = if server_time >= cr { server_time - cr } else { lf };
            if lf != 0 && dt >= lf {
                *oal = 0;
                *od = 0;
                continue;
            }
            *oal = 1;
            *vy += ay * dt_s;
            *px += vx * dt_s;
            *py += *vy * dt_s;
            *pz += vz * dt_s;
            let prog = ((dt as f32) / (lf.max(1) as f32)).clamp(0.0, 1.0);
            *osc = bs + (dt as f32) * sv;
            *od = if fm == 1 {
                let w = (prog * LEGACY_PI).sin().abs();
                pack_argb_f32(rgba[0] * w, rgba[1] * w, rgba[2] * w, rgba[3] * w)
            } else if fm == 2 {
                let w = fade2_lut[idx % 100];
                pack_argb_f32(rgba[0] * w, rgba[1] * w, rgba[2] * w, rgba[3] * w)
            } else {
                let w = (prog * LEGACY_PI).sin();
                pack_argb_f32(rgba[0] * w, rgba[1], rgba[2], rgba[3])
            };
        }
    }
}
