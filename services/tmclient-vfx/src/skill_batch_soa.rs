//! Contiguous Struct-of-Arrays (SoA) batch stepper for visual skill projectiles
//! (`TMSkillMagicArrow` & `TMSkillMeteorStorm` staggered/parabolic/spiral flights).

use core::f32::consts::{FRAC_PI_2, PI};

/// Contiguous Struct-of-Arrays batch arena for visual skill projectiles (arrows & meteors).
///
/// # Examples
///
/// ```
/// use tmclient_vfx::skill_kinematics::SkillProjectileBatchSoA;
///
/// let mut batch = SkillProjectileBatchSoA::with_capacity(2);
/// batch.push([0.0, 2.0, 0.0], [10.0, 2.0, 0.0], 1000, 1000, 10.0, 0);
/// batch.step_batch(1500);
/// assert_eq!(batch.out_state[0], 1);
/// assert!((batch.out_x[0] - 5.0).abs() < 1e-5);
/// ```
#[derive(Clone, Debug, Default)]
pub struct SkillProjectileBatchSoA {
    /// Start X lane.
    pub start_x: Vec<f32>,
    /// Start Y lane.
    pub start_y: Vec<f32>,
    /// Start Z lane.
    pub start_z: Vec<f32>,
    /// Target X lane.
    pub target_x: Vec<f32>,
    /// Target Y lane.
    pub target_y: Vec<f32>,
    /// Target Z lane.
    pub target_z: Vec<f32>,
    /// Staggered start time lane (ms).
    pub start_time: Vec<u32>,
    /// Clamped flight duration lane (ms).
    pub life_time: Vec<u32>,
    /// Travel distance lane.
    pub length: Vec<f32>,
    /// Precomputed horizontal heading `(target_x - start_x).atan2(target_z - start_z) - FRAC_PI_2`.
    pub base_angle: Vec<f32>,
    /// Mode lane (`0..=5`: MagicArrow types, `100 + level`: MeteorStorm levels).
    pub mode: Vec<i32>,
    /// Output X coordinate lane.
    pub out_x: Vec<f32>,
    /// Output Y coordinate lane.
    pub out_y: Vec<f32>,
    /// Output Z coordinate lane.
    pub out_z: Vec<f32>,
    /// Output yaw/spin angle lane.
    pub out_angle: Vec<f32>,
    /// Output state lane (`0`: waiting delay, `1`: active, `2`: impact/expired).
    pub out_state: Vec<u8>,
}

impl SkillProjectileBatchSoA {
    /// Pre-allocates all SoA projectile lanes for `capacity` active skill effects.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            start_x: Vec::with_capacity(capacity),
            start_y: Vec::with_capacity(capacity),
            start_z: Vec::with_capacity(capacity),
            target_x: Vec::with_capacity(capacity),
            target_y: Vec::with_capacity(capacity),
            target_z: Vec::with_capacity(capacity),
            start_time: Vec::with_capacity(capacity),
            life_time: Vec::with_capacity(capacity),
            length: Vec::with_capacity(capacity),
            base_angle: Vec::with_capacity(capacity),
            mode: Vec::with_capacity(capacity),
            out_x: Vec::with_capacity(capacity),
            out_y: Vec::with_capacity(capacity),
            out_z: Vec::with_capacity(capacity),
            out_angle: Vec::with_capacity(capacity),
            out_state: Vec::with_capacity(capacity),
        }
    }

    /// Clears all projectile lanes without releasing capacity.
    pub fn clear(&mut self) {
        self.start_x.clear();
        self.start_y.clear();
        self.start_z.clear();
        self.target_x.clear();
        self.target_y.clear();
        self.target_z.clear();
        self.start_time.clear();
        self.life_time.clear();
        self.length.clear();
        self.base_angle.clear();
        self.mode.clear();
        self.out_x.clear();
        self.out_y.clear();
        self.out_z.clear();
        self.out_angle.clear();
        self.out_state.clear();
    }

    /// Appends one projectile to the SoA batch, computing `base_angle` from `start` and `target`.
    pub fn push(&mut self, start: [f32; 3], target: [f32; 3], start_ms: u32, life_ms: u32, len: f32, mode: i32) {
        let ang = (target[0] - start[0]).atan2(target[2] - start[2]) - FRAC_PI_2;
        self.push_with_angle(start, target, start_ms, life_ms, len, ang, mode);
    }

    /// Appends one projectile using a precomputed horizontal heading `base_angle`.
    #[allow(clippy::too_many_arguments)]
    pub fn push_with_angle(
        &mut self,
        start: [f32; 3],
        target: [f32; 3],
        start_ms: u32,
        life_ms: u32,
        len: f32,
        base_angle: f32,
        mode: i32,
    ) {
        self.start_x.push(start[0]);
        self.start_y.push(start[1]);
        self.start_z.push(start[2]);
        self.target_x.push(target[0]);
        self.target_y.push(target[1]);
        self.target_z.push(target[2]);
        self.start_time.push(start_ms);
        self.life_time.push(life_ms.max(1));
        self.length.push(len);
        self.base_angle.push(base_angle);
        self.mode.push(mode);
        self.out_x.push(start[0]);
        self.out_y.push(start[1]);
        self.out_z.push(start[2]);
        self.out_angle.push(0.0);
        self.out_state.push(0);
    }

    /// Steps all active projectiles at `server_time` in contiguous SIMD-friendly SoA order.
    pub fn step_batch(&mut self, server_time: u32) {
        let spin_num = (server_time % 250) as f32 * PI;
        let ang_103 = spin_num / 125.0;
        let ang_106 = spin_num / 85.0;
        for (
            ((((&sx, &sy), &sz), ((&tx, &ty), &tz)), ((&st, &lt), ((&len, &b_ang), &m))),
            (((ox, oy), oz), (oa, os)),
        ) in self
            .start_x
            .iter()
            .zip(&self.start_y)
            .zip(&self.start_z)
            .zip(self.target_x.iter().zip(&self.target_y).zip(&self.target_z))
            .zip(
                self.start_time
                    .iter()
                    .zip(&self.life_time)
                    .zip(self.length.iter().zip(&self.base_angle).zip(&self.mode)),
            )
            .zip(
                self.out_x
                    .iter_mut()
                    .zip(&mut self.out_y)
                    .zip(&mut self.out_z)
                    .zip(self.out_angle.iter_mut().zip(&mut self.out_state)),
            )
        {
            let elapsed = server_time.wrapping_sub(st) as i32;
            if m >= 100 && elapsed < 0 {
                *os = 0;
                continue;
            }
            let p = (elapsed as f32) / (lt.max(1) as f32);
            let mut ang = b_ang;
            if p >= 1.0 {
                *ox = tx;
                *oy = ty;
                *oz = tz;
                *oa = ang;
                *os = 2;
                continue;
            }
            let inv = 1.0 - p;
            let (mut px, mut py, mut pz) = (sx * inv + tx * p, sy * inv + ty * p, sz * inv + tz * p);
            if m == 3 {
                px += (p * 4.0 * PI).sin();
            } else if m == 102 {
                py += (p * PI).sin() * len * 0.2;
            } else if m == 103 {
                ang = ang_103;
            } else if m == 106 {
                ang = ang_106;
                let w = (p * PI * 16.0).sin();
                px += w;
                pz += w;
            }
            *ox = px;
            *oy = py;
            *oz = pz;
            *oa = ang;
            *os = 1;
        }
    }
}
