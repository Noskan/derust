//! Mob/item occupancy grids (`pMobGrid`, `pItemGrid`) and walkable ring searches.

use crate::tables::{MAX_GRIDX, MAX_GRIDY};
use crate::world::terrain::HeightMap;

pub use super::item_grid::{ItemGrid, get_attribute, in_half, in_view};

/// Windowed or full `u16` mob occupancy grid backed by a contiguous buffer.
#[derive(Debug, Clone)]
pub struct MobGrid {
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    cells: Vec<u16>,
}

impl MobGrid {
    /// Creates an empty mob occupancy grid covering `[pos_x..pos_x+width, pos_y..pos_y+height]`.
    #[must_use]
    pub fn new(pos_x: i32, pos_y: i32, width: i32, height: i32) -> Self {
        let len = (width.max(0) as usize) * (height.max(0) as usize);
        Self {
            pos_x,
            pos_y,
            width,
            height,
            cells: vec![0u16; len],
        }
    }

    /// Grid origin X.
    #[must_use]
    #[inline]
    pub const fn pos_x(&self) -> i32 {
        self.pos_x
    }

    /// Grid origin Y.
    #[must_use]
    #[inline]
    pub const fn pos_y(&self) -> i32 {
        self.pos_y
    }

    /// Grid width in cells.
    #[must_use]
    #[inline]
    pub const fn width(&self) -> i32 {
        self.width
    }

    /// Grid height in cells.
    #[must_use]
    #[inline]
    pub const fn height(&self) -> i32 {
        self.height
    }

    /// Clears all cells to zero without reallocating.
    #[inline]
    pub fn clear(&mut self) {
        self.cells.fill(0);
    }

    /// Clears a bounded world rectangle `[x0..x1, y0..y1]` to zero.
    #[inline]
    pub fn clear_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32) {
        let sx = x0.max(self.pos_x);
        let ex = x1.min(self.pos_x + self.width);
        let sy = y0.max(self.pos_y);
        let ey = y1.min(self.pos_y + self.height);
        if sx >= ex || sy >= ey {
            return;
        }
        let lx0 = (sx - self.pos_x) as usize;
        let lx1 = (ex - self.pos_x) as usize;
        let w = self.width as usize;
        for y in sy..ey {
            let row = ((y - self.pos_y) as usize) * w;
            self.cells[row + lx0..row + lx1].fill(0);
        }
    }

    /// Returns a contiguous horizontal slice `[x0..x1]` at world row `y` if completely in bounds.
    #[must_use]
    #[inline]
    pub fn row_slice(&self, y: i32, x0: i32, x1: i32) -> Option<&[u16]> {
        if x1 < x0 || y < self.pos_y || y >= self.pos_y + self.height {
            return None;
        }
        let lx0 = x0 - self.pos_x;
        let lx1 = x1 - self.pos_x;
        if lx0 < 0 || lx1 > self.width {
            return None;
        }
        let ly = (y - self.pos_y) as usize;
        let base = ly * (self.width as usize);
        Some(&self.cells[base + (lx0 as usize)..base + (lx1 as usize)])
    }

    /// Immutable access to contiguous occupancy cells.
    #[must_use]
    #[inline]
    pub fn cells(&self) -> &[u16] {
        &self.cells
    }
    /// Mutable access to contiguous occupancy cells.
    #[inline]
    pub fn cells_mut(&mut self) -> &mut [u16] {
        &mut self.cells
    }

    #[inline]
    fn box_in_windows(&self, heights: &HeightMap, min_x: i32, max_x: i32, min_y: i32, max_y: i32) -> bool {
        min_x >= self.pos_x
            && max_x < self.pos_x + self.width
            && min_y >= self.pos_y
            && max_y < self.pos_y + self.height
            && min_x >= heights.pos_x
            && max_x < heights.pos_x + heights.width
            && min_y >= heights.pos_y
            && max_y < heights.pos_y + heights.height
    }

    /// Reads occupant mob ID at world `(x, y)` (`0` when empty or outside local window).
    #[must_use]
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> u16 {
        let lx = x - self.pos_x;
        let ly = y - self.pos_y;
        if lx < 0 || ly < 0 || lx >= self.width || ly >= self.height {
            return 0;
        }
        self.cells[(ly as usize) * (self.width as usize) + (lx as usize)]
    }

    /// Sets occupant mob ID at world `(x, y)`.
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, mob_id: u16) {
        let lx = x - self.pos_x;
        let ly = y - self.pos_y;
        if lx >= 0 && ly >= 0 && lx < self.width && ly < self.height {
            self.cells[(ly as usize) * (self.width as usize) + (lx as usize)] = mob_id;
        }
    }

    /// Finds the nearest free walkable tile to `(*tx, *ty)` within rings `1..=4`,
    /// preserving the candidate-tile height guard (`height(x, y) != 127`) from `GetFunc.cpp:1920`.
    ///
    /// ```rust
    /// use tmsrv_core::world::grid::MobGrid;
    /// use tmsrv_core::world::terrain::HeightMap;
    /// let mut grid = MobGrid::new(2090, 2090, 32, 32);
    /// let hm = HeightMap::new(2090, 2090, 32, 32);
    /// grid.set(2100, 2100, 5);
    /// let (mut tx, mut ty) = (2100, 2100);
    /// assert!(grid.find_empty(1, &mut tx, &mut ty, &hm));
    /// assert_eq!((tx, ty), (2099, 2099));
    /// ```
    pub fn find_empty(&self, mob: u16, tx: &mut i32, ty: &mut i32, heights: &HeightMap) -> bool {
        if *tx < 0 || *ty < 0 || *tx >= MAX_GRIDX as i32 || *ty >= MAX_GRIDY as i32 {
            return false;
        }
        if self.get(*tx, *ty) == mob {
            return true;
        }
        if self.get(*tx, *ty) == 0 && heights.get(*tx, *ty).is_some_and(|h| h != 127) {
            return true;
        }
        let cx = *tx;
        let cy = *ty;
        for radius in 1..=4 {
            for y in (cy - radius)..=(cy + radius) {
                if y < 0 || y >= MAX_GRIDY as i32 {
                    continue;
                }
                for x in (cx - radius)..=(cx + radius) {
                    if x < 0 || x >= MAX_GRIDX as i32 {
                        continue;
                    }
                    if self.get(x, y) == 0 && heights.get(x, y).is_some_and(|h| h != 127) {
                        *tx = x;
                        *ty = y;
                        return true;
                    }
                }
            }
        }
        false
    }

    #[inline]
    fn is_free_walkable(&self, x: i32, y: i32, heights: &HeightMap) -> bool {
        x >= 0
            && y >= 0
            && x < MAX_GRIDX as i32
            && y < MAX_GRIDY as i32
            && self.get(x, y) == 0
            && heights.get(x, y).is_some_and(|h| h != 127)
    }

    #[inline]
    fn scan_row_chunks(m_slice: &[u16], h_slice: &[i8], min_x: i32, y: i32) -> Option<(i32, i32)> {
        let (h_chunks, h_rem) = h_slice.as_chunks::<8>();
        let (m_chunks, _) = m_slice.as_chunks::<8>();
        let mut step = 0usize;
        for (hc, mc) in h_chunks.iter().zip(m_chunks) {
            if *hc != [127; 8] {
                for lane in 0..8 {
                    if mc[lane] == 0 && hc[lane] != 127 {
                        return Some((min_x + (step + lane) as i32, y));
                    }
                }
            }
            step += 8;
        }
        for (&h, &m) in h_rem.iter().zip(&m_slice[step..]) {
            if m == 0 && h != 127 {
                return Some((min_x + step as i32, y));
            }
            step += 1;
        }
        None
    }

    #[inline]
    fn check_ring(&self, cx: i32, cy: i32, k: i32, heights: &HeightMap) -> Option<(i32, i32)> {
        if k == 0 {
            return self.is_free_walkable(cx, cy, heights).then_some((cx, cy));
        }
        // Contiguous fast path when the entire `[cx-k..=cx+k, cy-k..=cy+k]` square sits inside both grids.
        let min_x = cx - k;
        let max_x = cx + k;
        let min_y = cy - k;
        let max_y = cy + k;
        if self.box_in_windows(heights, min_x, max_x, min_y, max_y) {
            let mw = self.width as usize;
            let hw = heights.width as usize;
            let mx0 = (min_x - self.pos_x) as usize;
            let mx1 = (max_x - self.pos_x) as usize;
            let hx0 = (min_x - heights.pos_x) as usize;
            let hx1 = (max_x - heights.pos_x) as usize;
            let hcells = heights.cells();

            // Top row (min_y).
            let mtop =
                &self.cells[((min_y - self.pos_y) as usize) * mw + mx0..=((min_y - self.pos_y) as usize) * mw + mx1];
            let htop =
                &hcells[((min_y - heights.pos_y) as usize) * hw + hx0..=((min_y - heights.pos_y) as usize) * hw + hx1];
            if let Some(hit) = Self::scan_row_chunks(mtop, htop, min_x, min_y) {
                return Some(hit);
            }
            // Middle left and right perimeter columns in row-major order.
            for y in (min_y + 1)..max_y {
                let moff = ((y - self.pos_y) as usize) * mw;
                let hoff = ((y - heights.pos_y) as usize) * hw;
                if self.cells[moff + mx0] == 0 && hcells[hoff + hx0] != 127 {
                    return Some((min_x, y));
                }
                if self.cells[moff + mx1] == 0 && hcells[hoff + hx1] != 127 {
                    return Some((max_x, y));
                }
            }
            // Bottom row (max_y).
            let mbot =
                &self.cells[((max_y - self.pos_y) as usize) * mw + mx0..=((max_y - self.pos_y) as usize) * mw + mx1];
            let hbot =
                &hcells[((max_y - heights.pos_y) as usize) * hw + hx0..=((max_y - heights.pos_y) as usize) * hw + hx1];
            return Self::scan_row_chunks(mbot, hbot, min_x, max_y);
        }

        // General bounds-clipped fallback matching exact row-major perimeter order.
        if min_y >= 0 && min_y < MAX_GRIDY as i32 {
            for x in min_x..=max_x {
                if self.is_free_walkable(x, min_y, heights) {
                    return Some((x, min_y));
                }
            }
        }
        for y in (min_y + 1)..max_y {
            if y < 0 || y >= MAX_GRIDY as i32 {
                continue;
            }
            if self.is_free_walkable(min_x, y, heights) {
                return Some((min_x, y));
            }
            if self.is_free_walkable(max_x, y, heights) {
                return Some((max_x, y));
            }
        }
        if max_y >= 0 && max_y < MAX_GRIDY as i32 {
            for x in min_x..=max_x {
                if self.is_free_walkable(x, max_y, heights) {
                    return Some((x, max_y));
                }
            }
        }
        None
    }

    /// Perimeter-ring `GetEmptyMobGrid` (rings `1..=4`), matching [`Self::find_empty`] identically.
    pub fn find_empty_soa(&self, mob: u16, tx: &mut i32, ty: &mut i32, heights: &HeightMap) -> bool {
        if *tx < 0 || *ty < 0 || *tx >= MAX_GRIDX as i32 || *ty >= MAX_GRIDY as i32 {
            return false;
        }
        if self.get(*tx, *ty) == mob {
            return true;
        }
        if self.get(*tx, *ty) == 0 && heights.get(*tx, *ty).is_some_and(|h| h != 127) {
            return true;
        }
        let cx = *tx;
        let cy = *ty;
        for radius in 1..=4 {
            if let Some((nx, ny)) = self.check_ring(cx, cy, radius, heights) {
                *tx = nx;
                *ty = ny;
                return true;
            }
        }
        false
    }

    /// Wide-radius free-tile search matching `GetFunc.cpp::GetEmptyMobGridGreat` (`k = 0..30`).
    pub fn find_empty_great_scalar(&self, mob: u16, tx: &mut i32, ty: &mut i32, heights: &HeightMap) -> bool {
        if *tx < 0 || *ty < 0 || *tx >= MAX_GRIDX as i32 || *ty >= MAX_GRIDY as i32 {
            return false;
        }
        if self.get(*tx, *ty) == mob {
            return true;
        }
        if self.get(*tx, *ty) == 0 && heights.get(*tx, *ty).is_some_and(|h| h != 127) {
            return true;
        }
        let (cx, cy) = (*tx, *ty);
        for k in 1..30 {
            let (min_x, max_x) = (cx - k, cx + k);
            let (min_y, max_y) = (cy - k, cy + k);
            if self.box_in_windows(heights, min_x, max_x, min_y, max_y) {
                let mw = self.width as usize;
                let hw = heights.width as usize;
                let mx0 = (min_x - self.pos_x) as usize;
                let mx1 = (max_x - self.pos_x) as usize;
                let hx0 = (min_x - heights.pos_x) as usize;
                let hx1 = (max_x - heights.pos_x) as usize;
                let hcells = heights.cells();
                for y in min_y..=max_y {
                    let moff = ((y - self.pos_y) as usize) * mw;
                    let hoff = ((y - heights.pos_y) as usize) * hw;
                    let mrow = &self.cells[moff + mx0..=moff + mx1];
                    let hrow = &hcells[hoff + hx0..=hoff + hx1];
                    for (dx, (&m, &h)) in mrow.iter().zip(hrow).enumerate() {
                        if m == 0 && h != 127 {
                            *tx = min_x + dx as i32;
                            *ty = y;
                            return true;
                        }
                    }
                }
                continue;
            }
            for y in min_y..=max_y {
                if y < 0 || y >= MAX_GRIDY as i32 {
                    continue;
                }
                for x in min_x..=max_x {
                    if self.is_free_walkable(x, y, heights) {
                        *tx = x;
                        *ty = y;
                        return true;
                    }
                }
            }
        }
        false
    }

    /// `O(R^2)` perimeter-ring fast path matching [`Self::find_empty_great_scalar`] tile-for-tile.
    pub fn find_empty_great_soa(&self, mob: u16, tx: &mut i32, ty: &mut i32, heights: &HeightMap) -> bool {
        if *tx < 0 || *ty < 0 || *tx >= MAX_GRIDX as i32 || *ty >= MAX_GRIDY as i32 {
            return false;
        }
        if self.get(*tx, *ty) == mob {
            return true;
        }
        if self.get(*tx, *ty) == 0 && heights.get(*tx, *ty).is_some_and(|h| h != 127) {
            return true;
        }
        let (cx, cy) = (*tx, *ty);
        for k in 1..30 {
            if let Some((nx, ny)) = self.check_ring(cx, cy, k, heights) {
                *tx = nx;
                *ty = ny;
                return true;
            }
        }
        false
    }
}
