//! Pure Struct-of-Arrays (SoA) 48-frame circular weapon base/tip bone history ring and
//! uniform Catmull-Rom `32`-vertex `FVF-322` triangle-strip builder.

use crate::d3d_math::{Fvf322Vertex, catmull_rom_1d};
use crate::sw_swing_soa::{SW_SWING_HISTORY_LEN, SW_SWING_PAIR_COUNT, SW_SWING_VERTEX_COUNT, tint_ribbon_lum};

/// Pure Struct-of-Arrays weapon tip/base history ring with Catmull-Rom spline strip generation.
///
/// # Examples
///
/// ```
/// use tmclient_vfx::sw_swing_soa::{Fvf322Vertex, SW_SWING_VERTEX_COUNT, SwSwingTrailSoA};
///
/// let mut ring = SwSwingTrailSoA::new();
/// ring.push_sample([0.0, 1.0, 0.0], [0.0, 2.5, 0.0]);
/// ring.push_sample([1.0, 1.2, 0.0], [1.0, 2.7, 0.0]);
/// let mut strip = [Fvf322Vertex::default(); SW_SWING_VERTEX_COUNT];
/// assert!(ring.build_catmull_rom_strip([255, 200, 120], &mut strip));
/// assert!((strip[0].tv - 1.0).abs() < 1e-6);
/// assert!((strip[1].tv - 0.20).abs() < 1e-6);
/// ```
#[derive(Clone, Debug)]
pub struct SwSwingTrailSoA {
    /// Ring of weapon-base world X coordinates (`48` slots).
    pub base_x: [f32; SW_SWING_HISTORY_LEN],
    /// Ring of weapon-base world Y coordinates (`48` slots).
    pub base_y: [f32; SW_SWING_HISTORY_LEN],
    /// Ring of weapon-base world Z coordinates (`48` slots).
    pub base_z: [f32; SW_SWING_HISTORY_LEN],
    /// Ring of weapon-tip world X coordinates (`48` slots).
    pub tip_x: [f32; SW_SWING_HISTORY_LEN],
    /// Ring of weapon-tip world Y coordinates (`48` slots).
    pub tip_y: [f32; SW_SWING_HISTORY_LEN],
    /// Ring of weapon-tip world Z coordinates (`48` slots).
    pub tip_z: [f32; SW_SWING_HISTORY_LEN],
    /// Next write cursor (`0..48`).
    pub head: usize,
    /// Number of valid samples stored (`0..=48`).
    pub len: usize,
}

impl Default for SwSwingTrailSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl SwSwingTrailSoA {
    /// Creates an empty 48-frame SoA sword-swing history ring.
    #[inline]
    pub const fn new() -> Self {
        Self {
            base_x: [0.0; SW_SWING_HISTORY_LEN],
            base_y: [0.0; SW_SWING_HISTORY_LEN],
            base_z: [0.0; SW_SWING_HISTORY_LEN],
            tip_x: [0.0; SW_SWING_HISTORY_LEN],
            tip_y: [0.0; SW_SWING_HISTORY_LEN],
            tip_z: [0.0; SW_SWING_HISTORY_LEN],
            head: 0,
            len: 0,
        }
    }

    /// Resets the circular trail ring without reallocation.
    #[inline]
    pub fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    /// Appends one `(base, tip)` bone sample into the circular SoA ring.
    #[inline]
    pub fn push_sample(&mut self, base: [f32; 3], tip: [f32; 3]) {
        let slot = self.head % SW_SWING_HISTORY_LEN;
        (self.base_x[slot], self.base_y[slot], self.base_z[slot]) = (base[0], base[1], base[2]);
        (self.tip_x[slot], self.tip_y[slot], self.tip_z[slot]) = (tip[0], tip[1], tip[2]);
        self.head = (slot + 1) % SW_SWING_HISTORY_LEN;
        self.len = (self.len + 1).min(SW_SWING_HISTORY_LEN);
    }

    /// Reads sample `age` ticks behind the newest entry (`0 == newest`), clamping out-of-bounds ages.
    #[inline]
    pub fn sample_clamped(&self, age: usize) -> ([f32; 3], [f32; 3]) {
        if self.len == 0 {
            return ([0.0; 3], [0.0; 3]);
        }
        let slot = (self.head + SW_SWING_HISTORY_LEN - 1 - age.min(self.len - 1)) % SW_SWING_HISTORY_LEN;
        (
            [self.base_x[slot], self.base_y[slot], self.base_z[slot]],
            [self.tip_x[slot], self.tip_y[slot], self.tip_z[slot]],
        )
    }

    /// Evaluates a smooth Catmull-Rom `32`-vertex `FVF-322` triangle strip across the history ring.
    pub fn build_catmull_rom_strip(
        &self,
        rgb_tint: [u8; 3],
        out_vertices: &mut [Fvf322Vertex; SW_SWING_VERTEX_COUNT],
    ) -> bool {
        if self.len < 2 {
            return false;
        }
        let max_span = (self.len - 1) as f32;
        for (pair_idx, pair) in out_vertices.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let cursor = (1.0 - (pair_idx as f32) / ((SW_SWING_PAIR_COUNT - 1) as f32)) * max_span;
            let i1 = cursor.floor() as usize;
            let frac = cursor - (i1 as f32);
            let ((b0, t0), (b1, t1)) = (self.sample_clamped(i1.saturating_sub(1)), self.sample_clamped(i1));
            let ((b2, t2), (b3, t3)) = (self.sample_clamped(i1 + 1), self.sample_clamped(i1 + 2));
            let uv_t = (((pair_idx * 2) as f32) / 30.0).clamp(0.0, 1.0);
            let diffuse = tint_ribbon_lum(
                uv_t * 180.0,
                u32::from(rgb_tint[0]),
                u32::from(rgb_tint[1]),
                u32::from(rgb_tint[2]),
            );
            let tu = 1.0 - uv_t;
            pair[0] = Fvf322Vertex {
                x: catmull_rom_1d(b0[0], b1[0], b2[0], b3[0], frac),
                y: catmull_rom_1d(b0[1], b1[1], b2[1], b3[1], frac),
                z: catmull_rom_1d(b0[2], b1[2], b2[2], b3[2], frac),
                diffuse,
                tu,
                tv: 1.0,
            };
            pair[1] = Fvf322Vertex {
                x: catmull_rom_1d(t0[0], t1[0], t2[0], t3[0], frac),
                y: catmull_rom_1d(t0[1], t1[1], t2[1], t3[1], frac),
                z: catmull_rom_1d(t0[2], t1[2], t2[2], t3[2], frac),
                diffuse,
                tu,
                tv: 0.20,
            };
        }
        true
    }
}
