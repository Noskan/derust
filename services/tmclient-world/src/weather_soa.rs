//! Deterministic Struct-of-Arrays weather particle engines for rain (`TMRain`), snow (`TMSnow`),
//! and 1D-separable water wave oscillation (`TMSea`, re-exported from [`crate::sea_soa`]).
//!
//! ## Latent Bug Fixes
//! 1. **`TMRain::FrameMove` Out-of-Bounds `g_pAttribute` Read** (`client/src/world/TMRain.cpp:170-172`):
//!    `TMRain::Render` clamped `(nX4, nY4)` into `0..1024`, whereas `TMRain::FrameMove` indexed
//!    `g_pAttribute[nY4][nX4]` directly without bounds checks, reading out-of-bounds when the camera
//!    approached `(0, 0)` or `(4096, 4096)`. [`is_roof_blocked`] enforces `0..1024` bounds everywhere.
//! 2. **`TMSnow::Render` Signed-Char Overflow** (`client/src/world/TMSnow.cpp:129-135`):
//!    `(char)((y - cam_h) * 24.0f)` overflowed 8-bit signed `char` (`> 127`) for `dy in (5.33, 7.0]`.
//!    [`compute_snow_diffuse`] computes unsigned `0x00..=0xAA` fade bytes without signed overflow.

pub use crate::sea_soa::{
    SEA_OUTSIDE_HEIGHT, SEA_PI_F32, SeaVertexAoS, init_sea_grid_indices, init_sea_grid_vertices, is_fog_sea_zone,
    sea_wave_height_at, step_sea_vertices_scalar, step_sea_vertices_soa,
};

/// Active rain drop count (`TMRain::m_vecRainPosition[50]`).
pub const RAIN_PARTICLE_COUNT: usize = 50;
/// Active snowflake count (`TMSnow::m_vecSnowPosition[200]`).
pub const SNOW_PARTICLE_COUNT: usize = 200;
/// `AttributeMap.dat` grid dimension along each axis (`1024 x 1024` 4x4 cells).
pub const ATTR_MAP_DIM: usize = 1024;
/// Total byte length of `g_pAttribute[1024][1024]` (`1,048,576` bytes).
pub const ATTR_MAP_BYTES: usize = ATTR_MAP_DIM * ATTR_MAP_DIM;
/// Bitmask in `g_pAttribute` marking indoor/roofed cells (`bValue & 8`).
pub const ATTR_ROOF_MASK: u8 = 8;

/// Safely tests whether `(world_x, world_z)` is covered by an indoor roof (`g_pAttribute[y/4][x/4] & 8`).
///
/// Out-of-range coordinates (`< 0` or `>= 1024` after `/ 4`) fall back to `(0, 0)` matching `TMRain::Render`.
///
/// # Examples
/// ```
/// use tmclient_world::{ATTR_MAP_BYTES, ATTR_ROOF_MASK, is_roof_blocked};
///
/// let mut attr = vec![0u8; ATTR_MAP_BYTES];
/// attr[3 * 1024 + 2] = ATTR_ROOF_MASK;
/// assert!(is_roof_blocked(&attr, 9.5, 13.0));
/// assert!(!is_roof_blocked(&attr, -12.0, 5000.0));
/// ```
#[inline]
#[must_use]
pub fn is_roof_blocked(attr_1024x1024: &[u8], world_x: f32, world_z: f32) -> bool {
    if attr_1024x1024.len() < ATTR_MAP_BYTES {
        return false;
    }
    let raw_x = (world_x as i32) / 4;
    let raw_y = (world_z as i32) / 4;
    let nx = if (0..ATTR_MAP_DIM as i32).contains(&raw_x) {
        raw_x as usize
    } else {
        0
    };
    let ny = if (0..ATTR_MAP_DIM as i32).contains(&raw_y) {
        raw_y as usize
    } else {
        0
    };
    (attr_1024x1024[ny * ATTR_MAP_DIM + nx] & ATTR_ROOF_MASK) != 0
}

/// Computes `TMEffectBillBoard2` splash Y coordinate from `GroundGetMask` and optional water height.
#[inline]
#[must_use]
pub fn compute_rain_splash_y(ground_mask: i32, water_height: Option<f32>) -> f32 {
    let mut h = if ground_mask == 127 { 0.0 } else { ground_mask as f32 };
    if let Some(wh) = water_height {
        h = wh + 0.25;
    }
    (h * 0.1) + 0.25
}

/// Computes packed `0xAAAARRRR` grayscale diffuse fade for a snowflake at `flake_y` above `cam_height`.
///
/// # Examples
/// ```
/// use tmclient_world::compute_snow_diffuse;
///
/// assert_eq!(compute_snow_diffuse(1.0, 2.0), 0x0000_0000);
/// assert_eq!(compute_snow_diffuse(12.0, 2.0), 0xAAAA_AAAA);
/// assert_eq!(compute_snow_diffuse(8.0, 2.0), 0x9090_9090); // 6.0 * 24 = 144 (0x90), no char overflow!
/// ```
#[inline]
#[must_use]
pub fn compute_snow_diffuse(flake_y: f32, cam_height: f32) -> u32 {
    let col: u8 = if flake_y > cam_height + 7.0 {
        0xAA
    } else if cam_height > flake_y {
        0x00
    } else {
        ((flake_y - cam_height) * 24.0) as u8
    };
    u32::from_le_bytes([col, col, col, col])
}

/// World-space `[x, z]` coordinates where a rain drop impacted an outdoor tile and triggered a splash.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RainSplashSpawn {
    pub world_x: f32,
    pub world_z: f32,
}

/// Per-frame camera & timing inputs for [`RainSoA::step_batch`].
#[derive(Clone, Copy, Debug, Default)]
pub struct RainStepParams {
    pub server_time: u32,
    pub old_server_time: u32,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_height: f32,
    pub has_focused_obj: bool,
}

/// Struct-of-Arrays rain particle state (`50` drops).
#[derive(Clone, Debug)]
pub struct RainSoA {
    pub x: [f32; RAIN_PARTICLE_COUNT],
    pub y: [f32; RAIN_PARTICLE_COUNT],
    pub z: [f32; RAIN_PARTICLE_COUNT],
    pub speed: [f32; RAIN_PARTICLE_COUNT],
}

impl Default for RainSoA {
    fn default() -> Self {
        Self {
            x: [0.0; RAIN_PARTICLE_COUNT],
            y: [0.0; RAIN_PARTICLE_COUNT],
            z: [0.0; RAIN_PARTICLE_COUNT],
            speed: [0.24; RAIN_PARTICLE_COUNT],
        }
    }
}

impl RainSoA {
    /// Initializes all 50 drops from `50 * 4 = 200` `rand()` integers (`[rx, rz, ry, rspd]` per drop).
    pub fn init_from_rands(&mut self, rands: &[u32]) {
        for ((((px, pz), py), spd), chunk) in self
            .x
            .iter_mut()
            .zip(&mut self.z)
            .zip(&mut self.y)
            .zip(&mut self.speed)
            .zip(rands.as_chunks::<4>().0)
        {
            *px = 6.0 - ((chunk[0] % 24) as f32) / 2.0;
            *pz = 6.0 - ((chunk[1] % 24) as f32) / 2.0;
            *py = (chunk[2] % 10) as f32;
            let raw_s = ((chunk[3] % 3) as f32) * 0.08;
            *spd = if raw_s == 0.0 { 0.24 } else { raw_s };
        }
    }

    /// Advances all 50 rain drops (`TMRain::FrameMove`), returning `(splashes_written, rands_consumed)`.
    pub fn step_batch(
        &mut self,
        params: &RainStepParams,
        attr_map: Option<&[u8]>,
        rand_pool: &[u32],
        out_splashes: &mut [RainSplashSpawn],
    ) -> (usize, usize) {
        let elapsed = (params.server_time.wrapping_sub(params.old_server_time) as i32 as f32) * 0.1;
        let (mut splash_cnt, mut r_idx) = (0_usize, 0_usize);
        let next_r = |idx: &mut usize| -> u32 {
            let v = rand_pool.get(*idx).copied().unwrap_or(0);
            *idx += 1;
            v
        };

        for (((px, py), pz), &spd) in self.x.iter_mut().zip(&mut self.y).zip(&mut self.z).zip(&self.speed) {
            if *py > params.cam_height {
                *py -= spd * elapsed;
                continue;
            }
            if next_r(&mut r_idx).is_multiple_of(5) {
                let (wx, wz) = (*px + params.cam_x, *pz + params.cam_y);
                let blocked = attr_map.is_some_and(|a| is_roof_blocked(a, wx, wz));
                if !blocked && let Some(slot) = out_splashes.get_mut(splash_cnt) {
                    *slot = RainSplashSpawn {
                        world_x: wx,
                        world_z: wz,
                    };
                    splash_cnt += 1;
                }
            }
            if params.has_focused_obj {
                *py = params.cam_height + 10.0;
            }
            *px = 6.0 - ((next_r(&mut r_idx) % 24) as f32) / 2.0;
            *pz = 6.0 - ((next_r(&mut r_idx) % 24) as f32) / 2.0;
        }
        (splash_cnt, r_idx)
    }

    /// Evaluates outdoor visibility (`1` = draw, `0` = roof-blocked) for all 50 drops (`TMRain::Render`).
    pub fn eval_visibility(&self, cam_xy: [f32; 2], attr_map: Option<&[u8]>, out_vis: &mut [u8; RAIN_PARTICLE_COUNT]) {
        for ((&px, &pz), vis) in self.x.iter().zip(&self.z).zip(out_vis.iter_mut()) {
            let blocked = attr_map.is_some_and(|a| is_roof_blocked(a, px + cam_xy[0], pz + cam_xy[1]));
            *vis = u8::from(!blocked);
        }
    }
}

/// Per-frame camera & timing inputs for [`SnowSoA::step_batch`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SnowStepParams {
    pub server_time: u32,
    pub old_server_time: u32,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_height: f32,
    pub can_respawn: bool,
}

/// Struct-of-Arrays snowflake state (`200` particles) with precomputed `drift_dx` LUT.
#[derive(Clone, Debug)]
pub struct SnowSoA {
    pub x: [f32; SNOW_PARTICLE_COUNT],
    pub y: [f32; SNOW_PARTICLE_COUNT],
    pub z: [f32; SNOW_PARTICLE_COUNT],
    pub speed: [f32; SNOW_PARTICLE_COUNT],
    pub drift_dx: [f32; SNOW_PARTICLE_COUNT],
}

impl Default for SnowSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl SnowSoA {
    /// Constructs a [`SnowSoA`] with precomputed horizontal drift `sinf(...) * 0.01` per flake index.
    #[must_use]
    pub fn new() -> Self {
        let mut drift_dx = [0.0_f32; SNOW_PARTICLE_COUNT];
        for (i, slot) in drift_dx.iter_mut().enumerate() {
            let f_sin = (((((i as f32) * 2.0) / 200.0) * SEA_PI_F32) * 2.0).sin();
            *slot = f_sin * 0.01;
        }
        Self {
            x: [0.0; SNOW_PARTICLE_COUNT],
            y: [0.0; SNOW_PARTICLE_COUNT],
            z: [0.0; SNOW_PARTICLE_COUNT],
            speed: [0.24; SNOW_PARTICLE_COUNT],
            drift_dx,
        }
    }

    /// Initializes all 200 snowflakes from `200 * 4 = 800` `rand()` integers.
    pub fn init_from_rands(&mut self, rands: &[u32]) {
        for ((((px, pz), py), spd), chunk) in self
            .x
            .iter_mut()
            .zip(&mut self.z)
            .zip(&mut self.y)
            .zip(&mut self.speed)
            .zip(rands.as_chunks::<4>().0)
        {
            *px = 6.0 - ((chunk[0] % 24) as f32) / 2.0;
            *pz = 6.0 - ((chunk[1] % 24) as f32) / 2.0;
            *py = (chunk[2] % 10) as f32;
            let raw_s = ((chunk[3] % 3) as f32) * 0.04;
            *spd = if raw_s == 0.0 { 0.24 } else { raw_s };
        }
    }

    /// Advances all 200 snowflakes using the precomputed SoA `drift_dx` plane, returning rands consumed.
    pub fn step_batch(&mut self, params: &SnowStepParams, rand_pool: &[u32]) -> usize {
        let elapsed = (params.server_time.wrapping_sub(params.old_server_time) as i32 as f32) * 0.02;
        let mut r_idx = 0_usize;
        let next_r = |idx: &mut usize| -> u32 {
            let v = rand_pool.get(*idx).copied().unwrap_or(0);
            *idx += 1;
            v
        };
        for ((((px, py), pz), &spd), &dx) in self
            .x
            .iter_mut()
            .zip(&mut self.y)
            .zip(&mut self.z)
            .zip(&self.speed)
            .zip(&self.drift_dx)
        {
            if *py > params.cam_height {
                *py -= spd * elapsed;
                *px += dx;
            } else if params.can_respawn {
                *py = (params.cam_height + 7.0) + ((next_r(&mut r_idx) % 10) as f32) * 0.5;
                *px = (4.0 - ((next_r(&mut r_idx) % 32) as f32) / 3.0) + params.cam_x;
                *pz = (4.0 - ((next_r(&mut r_idx) % 32) as f32) / 3.0) + params.cam_y;
            }
        }
        r_idx
    }

    /// Computes outdoor visibility and packed grayscale `diffuse` for all 200 snowflakes (`TMSnow::Render`).
    pub fn prepare_render(
        &self,
        cam_height: f32,
        attr_map: Option<&[u8]>,
        out_vis: &mut [u8; SNOW_PARTICLE_COUNT],
        out_diffuse: &mut [u32; SNOW_PARTICLE_COUNT],
    ) {
        for (((&px, &py), &pz), (vis, diff)) in self
            .x
            .iter()
            .zip(&self.y)
            .zip(&self.z)
            .zip(out_vis.iter_mut().zip(out_diffuse.iter_mut()))
        {
            if attr_map.is_some_and(|a| is_roof_blocked(a, px, pz)) {
                *vis = 0;
                *diff = 0;
            } else {
                *vis = 1;
                *diff = compute_snow_diffuse(py, cam_height);
            }
        }
    }
}
