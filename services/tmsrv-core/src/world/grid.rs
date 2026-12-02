//! Mob occupancy grid (`pMobGrid`) and walkable ring search (`GetFunc.cpp::GetEmptyMobGrid`).

use crate::tables::{MAX_GRIDX, MAX_GRIDY};
use crate::world::terrain::HeightMap;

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
}
