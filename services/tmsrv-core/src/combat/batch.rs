//! Cache-friendly Struct-of-Arrays (SoA) batch evaluation workspace (`soa_simd` stage).
//!
//! Provides both fixed-lane register-friendly [`CombatLaneBatch`] (`N`-wide SoA arrays without
//! bounds checks or dynamic pushes) and growable [`CombatBatch`] buffers.

/// Fixed-width Structure-of-Arrays (SoA) combat batch enabling register tiling & auto-vectorization.
#[derive(Debug, Clone, Copy)]
pub struct CombatLaneBatch<const N: usize> {
    pub dam: [i32; N],
    pub ac: [i32; N],
    pub rnd_phys: [i32; N],
    pub rnd_skill: [i32; N],
    pub att_dex: [i16; N],
    pub def_dex: [i16; N],
    pub att_lvl: [i16; N],
    pub def_lvl: [i16; N],
    pub out_phys: [i32; N],
    pub out_skill: [i32; N],
    pub out_hit_rate: [i32; N],
    pub out_accuracy: [i32; N],
}

impl<const N: usize> Default for CombatLaneBatch<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> CombatLaneBatch<N> {
    /// Creates a zero-initialized fixed-width SoA batch.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            dam: [0; N],
            ac: [0; N],
            rnd_phys: [0; N],
            rnd_skill: [0; N],
            att_dex: [0; N],
            def_dex: [0; N],
            att_lvl: [0; N],
            def_lvl: [0; N],
            out_phys: [0; N],
            out_skill: [0; N],
            out_hit_rate: [0; N],
            out_accuracy: [0; N],
        }
    }

    /// Evaluates physical damage, raw skill damage, hit-rate, and accuracy across all `N` lanes.
    #[inline]
    pub fn evaluate_all(&mut self) {
        for i in 0..N {
            let base = self.dam[i] - (self.ac[i] / 2);
            let mut tdam = (i64::from(self.rnd_phys[i]) * i64::from(base)) / 100;
            if tdam < -50 {
                tdam = 0;
            } else if (-50..0).contains(&tdam) {
                tdam = (tdam + 50) / 7;
            } else if (0..=50).contains(&tdam) {
                tdam = (5 * tdam) / 4 + 7;
            }
            self.out_phys[i] = tdam.max(1) as i32;
        }
        for i in 0..N {
            let base = self.dam[i] - (self.ac[i] / 2);
            let mut sdam = base.wrapping_mul(self.rnd_skill[i]) / 100;
            if sdam < -50 {
                sdam = 0;
            } else if sdam > -50 && sdam < 0 {
                sdam = (sdam + 50) / 10;
            } else if (0..=45).contains(&sdam) {
                sdam = (5 * sdam) / 4 + 5;
            }
            self.out_skill[i] = sdam.max(1);
        }
        for i in 0..N {
            let adx = i32::from(self.att_dex[i]);
            self.out_accuracy[i] = (adx / 2 + 50).min(100);
        }
        for i in 0..N {
            let adx = i32::from(self.att_dex[i]);
            let ddx = i32::from(self.def_dex[i]);
            let alv = i32::from(self.att_lvl[i]);
            let dlv = i32::from(self.def_lvl[i]);
            self.out_hit_rate[i] = if ddx == 0 || dlv == 0 {
                95
            } else if adx < 0 || ddx < 0 || alv < 0 || dlv < 0 {
                0
            } else {
                let denom = ddx / 2 + adx;
                if denom <= 0 {
                    95
                } else {
                    (((100 * (dlv + alv)) / dlv) * ((60 * adx) / denom) / 100).clamp(40, 95)
                }
            };
        }
    }
}

/// Growable Structure-of-Arrays (SoA) batch buffer for variable-size combat evaluation.
#[derive(Debug, Clone, Default)]
pub struct CombatBatch {
    pub dam: Vec<i32>,
    pub ac: Vec<i32>,
    pub rnd_phys: Vec<i32>,
    pub rnd_skill: Vec<i32>,
    pub att_dex: Vec<i16>,
    pub def_dex: Vec<i16>,
    pub att_lvl: Vec<i16>,
    pub def_lvl: Vec<i16>,
    pub out_phys: Vec<i32>,
    pub out_skill: Vec<i32>,
    pub out_hit_rate: Vec<i32>,
    pub out_accuracy: Vec<i32>,
}

impl CombatBatch {
    /// Allocates SoA buffers with `capacity` elements per array.
    #[must_use]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            dam: Vec::with_capacity(capacity),
            ac: Vec::with_capacity(capacity),
            rnd_phys: Vec::with_capacity(capacity),
            rnd_skill: Vec::with_capacity(capacity),
            att_dex: Vec::with_capacity(capacity),
            def_dex: Vec::with_capacity(capacity),
            att_lvl: Vec::with_capacity(capacity),
            def_lvl: Vec::with_capacity(capacity),
            out_phys: Vec::with_capacity(capacity),
            out_skill: Vec::with_capacity(capacity),
            out_hit_rate: Vec::with_capacity(capacity),
            out_accuracy: Vec::with_capacity(capacity),
        }
    }

    /// Evaluates physical damage, raw skill damage, hit-rate, and accuracy over populated elements.
    pub fn evaluate_batch(&mut self) {
        let n = self.dam.len();
        self.out_phys.resize(n, 0);
        self.out_skill.resize(n, 0);
        self.out_hit_rate.resize(n, 0);
        self.out_accuracy.resize(n, 0);
        let mut lane = CombatLaneBatch::<1>::new();
        for i in 0..n {
            lane.dam[0] = self.dam[i];
            lane.ac[0] = self.ac[i];
            lane.rnd_phys[0] = self.rnd_phys[i];
            lane.rnd_skill[0] = self.rnd_skill[i];
            lane.att_dex[0] = self.att_dex[i];
            lane.def_dex[0] = self.def_dex[i];
            lane.att_lvl[0] = self.att_lvl[i];
            lane.def_lvl[0] = self.def_lvl[i];
            lane.evaluate_all();
            self.out_phys[i] = lane.out_phys[0];
            self.out_skill[i] = lane.out_skill[0];
            self.out_hit_rate[i] = lane.out_hit_rate[0];
            self.out_accuracy[i] = lane.out_accuracy[0];
        }
    }
}
