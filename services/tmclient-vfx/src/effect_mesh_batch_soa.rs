//! Contiguous Struct-of-Arrays (SoA) batch stepper for Wave 13 mesh, charge, rotate, and
//! start-aura effects (`TMEffectMesh`, `TMEffectCharge`, `TMEffectMeshRotate`, `TMEffectStart`).

use crate::billboard_soa::{LEGACY_PI, pack_argb_f32};

/// Pre-allocated Struct-of-Arrays arena stepping Wave 13 mesh/charge/rotate/start effects
/// with pre-unpacked floating-point color channels and zero hot-loop heap allocations.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::effect_mesh_soa::EffectMeshBatchSoA;
///
/// let mut batch = EffectMeshBatchSoA::with_capacity(4);
/// batch.push(1000, 800, 1000, 2, 1.0, 1.0, 0.0, 0xC864_3219);
/// batch.step_batch(1500);
/// assert_eq!(batch.out_alive[0], 1);
/// assert_eq!((batch.out_diffuse[0] >> 24) & 0xFF, 0xC8);
/// ```
#[derive(Clone, Debug, Default)]
pub struct EffectMeshBatchSoA {
    pub create_ms: Vec<u32>,
    pub cycle_ms: Vec<u32>,
    pub life_ms: Vec<u32>,
    pub kind: Vec<i32>,
    pub scale_h: Vec<f32>,
    pub scale_v: Vec<f32>,
    pub base_angle: Vec<f32>,
    pub phase_offset: Vec<f32>,
    pub rgba_f32: Vec<[f32; 4]>,
    pub out_progress: Vec<f32>,
    pub out_scale_h: Vec<f32>,
    pub out_scale_v: Vec<f32>,
    pub out_angle: Vec<f32>,
    pub out_diffuse: Vec<u32>,
    pub out_alive: Vec<u8>,
}

impl EffectMeshBatchSoA {
    /// Pre-allocates all SoA columns for `cap` mesh effect instances.
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            create_ms: Vec::with_capacity(cap),
            cycle_ms: Vec::with_capacity(cap),
            life_ms: Vec::with_capacity(cap),
            kind: Vec::with_capacity(cap),
            scale_h: Vec::with_capacity(cap),
            scale_v: Vec::with_capacity(cap),
            base_angle: Vec::with_capacity(cap),
            phase_offset: Vec::with_capacity(cap),
            rgba_f32: Vec::with_capacity(cap),
            out_progress: Vec::with_capacity(cap),
            out_scale_h: Vec::with_capacity(cap),
            out_scale_v: Vec::with_capacity(cap),
            out_angle: Vec::with_capacity(cap),
            out_diffuse: Vec::with_capacity(cap),
            out_alive: Vec::with_capacity(cap),
        }
    }

    /// Resets length to `0` while retaining allocated capacity.
    pub fn clear(&mut self) {
        self.create_ms.clear();
        self.cycle_ms.clear();
        self.life_ms.clear();
        self.kind.clear();
        self.scale_h.clear();
        self.scale_v.clear();
        self.base_angle.clear();
        self.phase_offset.clear();
        self.rgba_f32.clear();
        self.out_progress.clear();
        self.out_scale_h.clear();
        self.out_scale_v.clear();
        self.out_angle.clear();
        self.out_diffuse.clear();
        self.out_alive.clear();
    }

    /// Appends one mesh effect instance, pre-unpacking `0xAARRGGBB` to `[f32; 4]`.
    #[allow(clippy::too_many_arguments)]
    pub fn push(&mut self, create: u32, cycle: u32, life: u32, kind: i32, sh: f32, sv: f32, ang: f32, color: u32) {
        self.create_ms.push(create);
        self.cycle_ms.push(cycle.max(1));
        self.life_ms.push(life);
        self.kind.push(kind);
        self.scale_h.push(sh);
        self.scale_v.push(sv);
        self.base_angle.push(ang);
        self.phase_offset.push(((create % 10) as f32) * 0.1);
        self.rgba_f32.push([
            ((color >> 24) & 0xFF) as f32,
            ((color >> 16) & 0xFF) as f32,
            ((color >> 8) & 0xFF) as f32,
            (color & 0xFF) as f32,
        ]);
        self.out_progress.push(0.0);
        self.out_scale_h.push(sh);
        self.out_scale_v.push(sv);
        self.out_angle.push(ang);
        self.out_diffuse.push(color);
        self.out_alive.push(1);
    }

    /// Steps all mesh effects in-place at `server_time` with zero heap allocations.
    pub fn step_batch(&mut self, server_time: u32) {
        for ((((&cr, &cy), (&lf, &kd)), (((&sh, &sv), (&ba, &ph)), &rgba)), (((op, osh), (osv, oa)), (od, oal))) in self
            .create_ms
            .iter()
            .zip(&self.cycle_ms)
            .zip(self.life_ms.iter().zip(&self.kind))
            .zip(
                self.scale_h
                    .iter()
                    .zip(&self.scale_v)
                    .zip(self.base_angle.iter().zip(&self.phase_offset))
                    .zip(&self.rgba_f32),
            )
            .zip(
                self.out_progress
                    .iter_mut()
                    .zip(&mut self.out_scale_h)
                    .zip(self.out_scale_v.iter_mut().zip(&mut self.out_angle))
                    .zip(self.out_diffuse.iter_mut().zip(&mut self.out_alive)),
            )
        {
            let dt = server_time.wrapping_sub(cr);
            if lf != 0 && dt > lf {
                *oal = 0;
                *op = 1.0;
                *od = 0;
                continue;
            }
            *oal = 1;
            let prog = if kd >= 2 {
                (dt as f32) / (lf.max(1) as f32)
            } else {
                ((dt % cy) as f32) / (cy as f32)
            };
            *op = prog;
            let f_alpha = match kd {
                0 => {
                    *osh = sh;
                    *osv = sv;
                    *oa = ba;
                    (prog * LEGACY_PI * 2.0).sin() * 0.2 + 0.8
                }
                1 => {
                    let mult = if prog >= 0.2 {
                        (((prog - 0.2) * LEGACY_PI) * 0.5).sin() + 1.5
                    } else {
                        prog * 5.0 + 0.5
                    };
                    *osh = mult * sh;
                    *osv = mult * sv;
                    *oa = prog * LEGACY_PI;
                    (prog * LEGACY_PI).sin()
                }
                2 => {
                    let dif = (prog * LEGACY_PI).sin().abs();
                    let half = (prog * LEGACY_PI * 0.5).sin().abs();
                    *osh = 0.8 * sh;
                    *osv = sv;
                    *oa = half * LEGACY_PI * 6.0 + ph;
                    dif
                }
                3 => {
                    let orb = prog * LEGACY_PI * 2.0;
                    let sc = orb.sin() * 0.1 + 0.7;
                    *osh = sc;
                    *osv = sc;
                    *oa = orb * 2.0;
                    (sc * LEGACY_PI).sin()
                }
                _ => {
                    let dif = (prog * LEGACY_PI).sin().abs();
                    let sc = dif * 0.5 + 0.5;
                    *osh = sc;
                    *osv = sc;
                    *oa = prog * LEGACY_PI;
                    dif
                }
            };
            *od = pack_argb_f32(
                rgba[0] * f_alpha,
                rgba[1] * f_alpha,
                rgba[2] * f_alpha,
                rgba[3] * f_alpha,
            );
        }
    }
}
