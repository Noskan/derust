//! Zero-allocation Struct-of-Arrays (`SoA`) batch arenas for `TMShade` shadow quad UV/fade
//! projection and `TMButterFly` / `TMFish` ambient fauna kinematics (**Wave 12 / Frente 2**).
//!
//! Replaces scattered per-entity AoS heap allocations (and `TMShade`'s `24x` `RDLVERTEX`
//! over-allocation) with pre-allocated, cache-contiguous `f32`/`u32`/`u8` column vectors.

use core::f32::consts::PI;

use crate::fauna_soa::{ButterflyStepInput, ButterflyStepOutput, FishStepInput, FishStepOutput, MAX_SHADE_GRID};

/// Compact summary of one projected `TMShade` quad grid (corner UVs and vertex diffuse).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ShadeProjSummary {
    /// First vertex `(0, 0)` rotated U coordinate.
    pub first_tu: f32,
    /// Last vertex `(g, g)` rotated V coordinate.
    pub last_tv: f32,
    /// Faded ARGB diffuse color shared across active grid vertices.
    pub diffuse_argb: u32,
}

/// Pre-allocated Struct-of-Arrays arena for batching `TMShade`, `TMButterFly`, and `TMFish`.
#[derive(Debug, Clone, Default)]
pub struct FaunaBatchSoA {
    // --- TMShade SoA columns ---
    shade_grid: Vec<i32>,
    shade_pos_x: Vec<f32>,
    shade_pos_y: Vec<f32>,
    shade_cos_a: Vec<f32>,
    shade_sin_a: Vec<f32>,
    shade_denom: Vec<f32>,
    shade_nx: Vec<i32>,
    shade_ny: Vec<i32>,
    shade_lifetime_ms: Vec<u32>,
    /// Output summaries for batched `TMShade` instances.
    pub shade_outputs: Vec<ShadeProjSummary>,

    // --- TMButterFly SoA columns ---
    fly_start_ms: Vec<u32>,
    fly_motion: Vec<i32>,
    fly_has_owner: Vec<u8>,
    fly_speed: Vec<f32>,
    fly_half_h: Vec<f32>,
    fly_part_v: Vec<f32>,
    fly_ax: Vec<f32>,
    fly_ay: Vec<f32>,
    fly_az: Vec<f32>,
    fly_anim_off: Vec<u32>,
    /// Output poses for batched `TMButterFly` instances.
    pub fly_outputs: Vec<ButterflyStepOutput>,

    // --- TMFish SoA columns ---
    fish_start_ms: Vec<u32>,
    fish_offset_ms: Vec<u32>,
    fish_phase_rad: Vec<f32>,
    fish_motion: Vec<i32>,
    fish_speed: Vec<f32>,
    fish_part_h: Vec<f32>,
    fish_sx: Vec<f32>,
    fish_sz: Vec<f32>,
    /// Output poses for batched `TMFish` instances.
    pub fish_outputs: Vec<FishStepOutput>,
}

macro_rules! batch_cols {
    ($obj:ident, $method:ident $(, $arg:expr)*) => {
        $obj.shade_grid.$method($($arg),*);
        $obj.shade_pos_x.$method($($arg),*);
        $obj.shade_pos_y.$method($($arg),*);
        $obj.shade_cos_a.$method($($arg),*);
        $obj.shade_sin_a.$method($($arg),*);
        $obj.shade_denom.$method($($arg),*);
        $obj.shade_nx.$method($($arg),*);
        $obj.shade_ny.$method($($arg),*);
        $obj.shade_lifetime_ms.$method($($arg),*);
        $obj.shade_outputs.$method($($arg),*);
        $obj.fly_start_ms.$method($($arg),*);
        $obj.fly_motion.$method($($arg),*);
        $obj.fly_has_owner.$method($($arg),*);
        $obj.fly_speed.$method($($arg),*);
        $obj.fly_half_h.$method($($arg),*);
        $obj.fly_part_v.$method($($arg),*);
        $obj.fly_ax.$method($($arg),*);
        $obj.fly_ay.$method($($arg),*);
        $obj.fly_az.$method($($arg),*);
        $obj.fly_anim_off.$method($($arg),*);
        $obj.fly_outputs.$method($($arg),*);
        $obj.fish_start_ms.$method($($arg),*);
        $obj.fish_offset_ms.$method($($arg),*);
        $obj.fish_phase_rad.$method($($arg),*);
        $obj.fish_motion.$method($($arg),*);
        $obj.fish_speed.$method($($arg),*);
        $obj.fish_part_h.$method($($arg),*);
        $obj.fish_sx.$method($($arg),*);
        $obj.fish_sz.$method($($arg),*);
        $obj.fish_outputs.$method($($arg),*);
    };
}

impl FaunaBatchSoA {
    /// Allocates a reusable SoA workspace arena sized for `cap` shades, butterflies, and fish.
    ///
    /// # Examples
    ///
    /// ```
    /// use tmclient_entities::fauna_batch::FaunaBatchSoA;
    /// use tmclient_entities::fauna_soa::{ButterflyStepInput, step_butterfly};
    ///
    /// let mut soa = FaunaBatchSoA::with_capacity(8);
    /// let inp = ButterflyStepInput {
    ///     server_time_ms: 1500,
    ///     start_time_ms: 1000,
    ///     motion_type: 1,
    ///     circle_speed: 2.0,
    ///     particle_h: 6.0,
    ///     particle_v: 0.5,
    ///     anchor_xyz: [100.0, 2.0, 200.0],
    ///     has_owner: 1,
    ///     ..ButterflyStepInput::default()
    /// };
    /// soa.push_butterfly(&inp);
    /// soa.step_butterflies(1500);
    /// assert_eq!(soa.fly_outputs[0], step_butterfly(&inp));
    /// ```
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        let mut s = Self::default();
        batch_cols!(s, reserve, cap);
        s
    }

    /// Clears all columns while retaining allocated heap capacity (`0` allocations on reuse).
    pub fn clear(&mut self) {
        batch_cols!(self, clear);
    }

    /// Appends a `TMShade` shadow descriptor, precomputing `(sin_a, cos_a, denom, nx, ny)`.
    pub fn push_shade(&mut self, grid_num: i32, pos_x: f32, pos_y: f32, angle_rad: f32, lifetime_ms: u32) {
        let g = grid_num.clamp(2, MAX_SHADE_GRID);
        let half = g / 2;
        let snap = |c: f32| -> i32 {
            let mut n = (c / 2.0) as i32 - half;
            if c < 0.0 && (((n + 1) as f32) * 2.0 - c) > (c - (n as f32) * 2.0) {
                n -= 1;
            } else if c > 0.0 && (c - ((n + 1) as f32) * 2.0) > (((n + 2) as f32) * 2.0 - c) {
                n += 1;
            }
            n
        };
        let (sin_a, cos_a) = angle_rad.sin_cos();
        self.shade_grid.push(g);
        self.shade_pos_x.push(pos_x);
        self.shade_pos_y.push(pos_y);
        self.shade_cos_a.push(cos_a);
        self.shade_sin_a.push(sin_a);
        self.shade_denom.push((g as f32) * 2.0);
        self.shade_nx.push(snap(pos_x));
        self.shade_ny.push(snap(pos_y));
        self.shade_lifetime_ms.push(lifetime_ms.max(1));
        self.shade_outputs.push(ShadeProjSummary::default());
    }

    /// Steps all queued `TMShade` projections at `elapsed_ms` in a tight SoA pass.
    pub fn step_shades(&mut self, elapsed_ms: u32) {
        for (idx, out) in self.shade_outputs.iter_mut().enumerate() {
            let g = self.shade_grid[idx];
            let px = self.shade_pos_x[idx];
            let py = self.shade_pos_y[idx];
            let cos_a = self.shade_cos_a[idx];
            let sin_a = self.shade_sin_a[idx];
            let denom = self.shade_denom[idx];
            let nx = self.shade_nx[idx];
            let ny = self.shade_ny[idx];
            let life = self.shade_lifetime_ms[idx];

            let alpha = (((elapsed_ms as f32) / (life as f32)) * PI).sin().abs();
            let ch = (255.0 * alpha) as u32;
            let diff = ch | (ch << 8) | (ch << 16) | (ch << 24);

            let vx0 = (nx as f32) * 2.0;
            let vz0 = (ny as f32) * 2.0;
            let fu0 = (px - vx0) / denom;
            let fv0 = -(py - vz0) / denom;

            let vxn = ((nx + g) as f32) * 2.0;
            let vzn = ((ny + g) as f32) * 2.0;
            let fun = (px - vxn) / denom;
            let fvn = -(py - vzn) / denom;

            *out = ShadeProjSummary {
                first_tu: (-cos_a * fu0 - sin_a * fv0) - 0.5,
                last_tv: (sin_a * fun - cos_a * fvn) - 0.5,
                diffuse_argb: diff,
            };
        }
    }

    /// Appends a `TMButterFly` instance into contiguous SoA columns.
    pub fn push_butterfly(&mut self, inp: &ButterflyStepInput) {
        let anim_off =
            ((inp.particle_h * 10.0 + inp.particle_v * 100.0 + (5 * inp.motion_type) as f32).max(0.0)) as u32;
        self.fly_start_ms.push(inp.start_time_ms);
        self.fly_motion.push(inp.motion_type);
        self.fly_has_owner.push(inp.has_owner);
        self.fly_speed.push(inp.circle_speed);
        self.fly_half_h.push(inp.particle_h * 0.5);
        self.fly_part_v.push(inp.particle_v);
        self.fly_ax.push(inp.anchor_xyz[0]);
        self.fly_ay.push(inp.anchor_xyz[1]);
        self.fly_az.push(inp.anchor_xyz[2]);
        self.fly_anim_off.push(anim_off);
        self.fly_outputs.push(ButterflyStepOutput::default());
    }

    /// Steps all `TMButterFly` instances at `server_time_ms` across contiguous SoA slices.
    pub fn step_butterflies(&mut self, server_time_ms: u32) {
        for (idx, out) in self.fly_outputs.iter_mut().enumerate() {
            let dt = server_time_ms.wrapping_sub(self.fly_start_ms[idx]);
            let prog = (((dt % 20_000) as f32 / 20_000.0) * PI).sin().abs();
            let has_owner = self.fly_has_owner[idx] != 0;
            let spd = self.fly_speed[idx];
            let half_h = self.fly_half_h[idx];
            let pv = self.fly_part_v[idx];
            let ax = self.fly_ax[idx];
            let ay = self.fly_ay[idx];
            let az = self.fly_az[idx];

            let (pos_x, height, pos_y) = match self.fly_motion[idx] {
                1 => {
                    let c1 = ((prog * PI) * spd).cos();
                    let c2 = (((prog * 6.0) * PI) * spd).cos();
                    (
                        c1 * half_h + ax,
                        c2 * pv + ay + if has_owner { 1.5 } else { 0.0 },
                        prog * half_h + az,
                    )
                }
                2 => {
                    let (s1, c2) = ((prog * 2.0) * PI).sin_cos();
                    let c3 = (((prog * 6.0) * PI) * spd).cos();
                    (
                        prog * c2 * half_h + ax,
                        c3 * pv + ay + if has_owner { 2.0 } else { 0.0 },
                        prog * s1 * half_h + az,
                    )
                }
                3 => {
                    let cyc = (dt % 7_000) as f32 / 7_000.0;
                    let (s1, c1) = ((cyc * 2.0) * PI).sin_cos();
                    if has_owner {
                        (cyc * c1 * half_h + ax, c1 * pv + ay + 2.0, cyc * s1 * half_h + az)
                    } else {
                        (c1 * half_h + ax, c1 * pv * 0.5 + ay, s1 * half_h + az)
                    }
                }
                _ => {
                    let s1 = ((prog * PI) * spd).sin();
                    let s2 = (((prog * 6.0) * PI) * spd).sin();
                    (
                        prog * half_h + ax,
                        s2 * pv + ay + if has_owner { 1.5 } else { 0.0 },
                        s1 * half_h + az,
                    )
                }
            };
            *out = ButterflyStepOutput {
                pos_x,
                height,
                pos_y,
                skin_anim_time_ms: server_time_ms.wrapping_add(self.fly_anim_off[idx]),
            };
        }
    }

    /// Appends a `TMFish` instance, precomputing its invariant phase offset (`dwOffset`).
    pub fn push_fish(&mut self, inp: &FishStepInput) {
        let offset = ((inp.particle_h * 12.0
            + inp.circle_speed * 12.0
            + (20 * (inp.phase_seed % 100)) as f32
            + (10 * i32::from(inp.mesh0)) as f32
            + inp.scale * 10.0
            + (5 * inp.motion_type) as f32)
            .max(0.0)) as u32;
        self.fish_start_ms.push(inp.start_time_ms);
        self.fish_offset_ms.push(offset);
        self.fish_phase_rad.push((offset as f32) * 0.05);
        self.fish_motion.push(inp.motion_type);
        self.fish_speed.push(inp.circle_speed);
        self.fish_part_h.push(inp.particle_h);
        self.fish_sx.push(inp.start_xyz[0]);
        self.fish_sz.push(inp.start_xyz[2]);
        self.fish_outputs.push(FishStepOutput::default());
    }

    /// Steps all `TMFish` instances at `server_time_ms` across contiguous SoA slices.
    pub fn step_fishes(&mut self, server_time_ms: u32) {
        for (idx, out) in self.fish_outputs.iter_mut().enumerate() {
            let offset = self.fish_offset_ms[idx];
            let t_mod = offset
                .wrapping_add(server_time_ms)
                .wrapping_sub(self.fish_start_ms[idx])
                % 40_000;
            let prog = (((t_mod as f32 / 40_000.0) * PI) * 2.0).sin();
            let phase = self.fish_phase_rad[idx];
            let spd = self.fish_speed[idx];
            let ph = self.fish_part_h[idx];
            let sx = self.fish_sx[idx];
            let sz = self.fish_sz[idx];
            let (pos_x, pos_y) = match self.fish_motion[idx] {
                0 => (
                    (prog * ph) * 0.4 + sx,
                    (((prog * PI) * spd + phase).sin() * ph) * 0.3 + sz,
                ),
                1 => (
                    ((((prog * PI) * spd + phase).cos()) * ph) * 0.4 + sx,
                    (prog * ph) * 0.3 + sz,
                ),
                _ => {
                    let (s, c) = ((prog * 2.0) * PI + phase).sin_cos();
                    ((c * ph) * 0.1 + sx, (s * ph) * 0.1 + sz)
                }
            };
            *out = FishStepOutput {
                pos_x,
                pos_y,
                angle_rad: pos_x.atan2(pos_y),
                skin_anim_time_ms: offset.wrapping_add(server_time_ms),
            };
        }
    }
}
