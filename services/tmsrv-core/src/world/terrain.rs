//! Terrain heightmap, attribute map walls, and client-matched `BASE_GetRoute` pathfinding.

use crate::tables::{ATTRIBUTE_MAP_DIM, MAX_ROUTE};

/// Signed-byte terrain height window (`pHeight`) with origin `(pos_x, pos_y)`.
#[derive(Debug, Clone)]
pub struct HeightMap {
    pub pos_x: i32,
    pub pos_y: i32,
    pub width: i32,
    pub height: i32,
    cells: Vec<i8>,
}

/// 4×4 coarse tile attribute grid (`g_pAttribute[1024][1024]`).
#[derive(Debug, Clone)]
pub struct AttributeMap {
    cells: Vec<u8>,
}

impl Default for AttributeMap {
    fn default() -> Self {
        Self::new()
    }
}

impl AttributeMap {
    /// Allocates a zero-initialized `1024 x 1024` attribute map (`1 MiB`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            cells: vec![0u8; ATTRIBUTE_MAP_DIM * ATTRIBUTE_MAP_DIM],
        }
    }

    /// Reads attribute byte at world coordinates `(x, y)` (4×4 tile shift wrapped modulo 1024).
    #[must_use]
    #[inline]
    pub fn get_world(&self, x: i32, y: i32) -> u8 {
        let xx = ((x >> 2) & 0x3FF) as usize;
        let yy = ((y >> 2) & 0x3FF) as usize;
        self.cells[(yy << 10) | xx]
    }

    /// Sets raw cell byte at attribute coordinates `(cx, cy)` inside `0..1024`.
    #[inline]
    pub fn set_cell(&mut self, cx: usize, cy: usize, val: u8) {
        if cx < ATTRIBUTE_MAP_DIM && cy < ATTRIBUTE_MAP_DIM {
            self.cells[(cy << 10) | cx] = val;
        }
    }

    /// Read-only view of the `1024 x 1024` attribute tile buffer.
    #[must_use]
    #[inline]
    pub fn as_slice(&self) -> &[u8] {
        &self.cells
    }

    /// Mutable view of the `1024 x 1024` attribute tile buffer.
    #[inline]
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.cells
    }
}

#[inline]
const fn step_ok(cand: i32, cur: i32, max_height: i32) -> bool {
    cand < max_height + cur && cand > cur - max_height
}

impl HeightMap {
    /// Creates a flat heightmap window (`width * height` cells).
    #[must_use]
    pub fn new(pos_x: i32, pos_y: i32, width: i32, height: i32) -> Self {
        let len = (width.max(0) as usize) * (height.max(0) as usize);
        Self {
            pos_x,
            pos_y,
            width,
            height,
            cells: vec![0i8; len],
        }
    }

    /// Mutable access to row-major signed height cells.
    pub fn cells_mut(&mut self) -> &mut [i8] {
        &mut self.cells
    }

    /// Immutable access to row-major signed height cells.
    #[must_use]
    pub fn cells(&self) -> &[i8] {
        &self.cells
    }

    /// Reads height at world `(x, y)` if inside bounds, or `None`.
    #[must_use]
    #[inline]
    pub fn get(&self, x: i32, y: i32) -> Option<i8> {
        let lx = x - self.pos_x;
        let ly = y - self.pos_y;
        if lx < 0 || ly < 0 || lx >= self.width || ly >= self.height {
            return None;
        }
        self.cells
            .get((ly as usize) * (self.width as usize) + (lx as usize))
            .copied()
    }

    /// Marks unwalkable attribute tiles (`att & 2`) as height `127` (`Basedef.cpp::BASE_ApplyAttribute`).
    pub fn apply_attribute(&mut self, attr: &AttributeMap, size: i32) {
        let w = self.width as usize;
        let end_y = size.min(self.height);
        let end_x = size.min(self.width);
        for ly in 0..end_y {
            let y = self.pos_y + ly;
            let yy = ((y >> 2) & 0x3FF) as usize;
            let row_off = (ly as usize) * w;
            for lx in 0..end_x {
                let x = self.pos_x + lx;
                let xx = ((x >> 2) & 0x3FF) as usize;
                if (attr.cells[(yy << 10) | xx] & 2) != 0 {
                    self.cells[row_off + (lx as usize)] = 127;
                }
            }
        }
    }

    /// Computes step route matching `BaseCombat.cpp::BASE_GetRoute` bitwise.
    ///
    /// Updates `*target_x` and `*target_y` to the reached coordinates and returns `(moved, route_bytes)`.
    ///
    /// ```rust
    /// use tmsrv_core::world::terrain::HeightMap;
    /// let h = HeightMap::new(2048, 2048, 64, 64);
    /// let (mut tx, mut ty) = (2063, 2060);
    /// let (moved, route) = h.compute_route(2060, 2060, &mut tx, &mut ty, 20, 6);
    /// assert!(moved);
    /// assert_eq!((tx, ty), (2063, 2060));
    /// assert_eq!(&route[..4], b"666\0");
    /// ```
    #[must_use]
    pub fn compute_route(
        &self,
        mut x: i32,
        mut y: i32,
        target_x: &mut i32,
        target_y: &mut i32,
        distance: i32,
        max_height: i32,
    ) -> (bool, [u8; MAX_ROUTE]) {
        let last_x = x;
        let last_y = y;
        let tx = *target_x;
        let ty = *target_y;
        let mut route = [0u8; MAX_ROUTE];
        let w = self.width;
        let limit = distance.min((MAX_ROUTE - 1) as i32);

        for i in 0..limit {
            let lx = x - self.pos_x;
            let ly = y - self.pos_y;
            if lx < 1 || ly < 1 || lx > self.width - 2 || ly > self.height - 2 {
                route[i as usize] = 0;
                break;
            }
            if tx == x && ty == y {
                route[i as usize] = 0;
                break;
            }

            let idx = (ly * w + lx) as usize;
            let wu = w as usize;
            let win = &self.cells[idx - wu - 1..=idx + wu + 1];
            let nw = win[0] as i32;
            let n = win[1] as i32;
            let ne = win[2] as i32;
            let w_h = win[wu] as i32;
            let cur = win[wu + 1] as i32;
            let e = win[wu + 2] as i32;
            let sw = win[2 * wu] as i32;
            let s = win[2 * wu + 1] as i32;
            let se = win[2 * wu + 2] as i32;

            let ok_n = step_ok(n, cur, max_height);
            let ok_ne = step_ok(ne, cur, max_height);
            let ok_e = step_ok(e, cur, max_height);
            let ok_se = step_ok(se, cur, max_height);
            let ok_s = step_ok(s, cur, max_height);
            let ok_sw = step_ok(sw, cur, max_height);
            let ok_w = step_ok(w_h, cur, max_height);
            let ok_nw = step_ok(nw, cur, max_height);

            let slot = &mut route[i as usize];
            if tx == x && ty > y && ok_s {
                *slot = 56;
                y += 1;
            } else if tx == x && ty < y && ok_n {
                *slot = 50;
                y -= 1;
            } else if tx > x && ty < y && ok_ne && (ok_n || ok_e) {
                *slot = 51;
                x += 1;
                y -= 1;
            } else if tx > x && ty == y && ok_e {
                *slot = 54;
                x += 1;
            } else if tx > x && ty > y && ok_se && (ok_s || ok_e) {
                *slot = 57;
                x += 1;
                y += 1;
            } else if tx < x && ty > y && ok_sw && (ok_s || ok_w) {
                *slot = 55;
                x -= 1;
                y += 1;
            } else if tx < x && ty == y && ok_w {
                *slot = 52;
                x -= 1;
            } else if tx < x && ty < y && ok_nw && (ok_n || ok_w) {
                *slot = 49;
                x -= 1;
                y -= 1;
            } else if tx > x && ty < y && ok_e {
                *slot = 54;
                x += 1;
            } else if tx > x && ty < y && ok_n {
                *slot = 50;
                y -= 1;
            } else if tx > x && ty > y && ok_e {
                *slot = 54;
                x += 1;
            } else if tx > x && ty > y && ok_s {
                *slot = 56;
                y += 1;
            } else if tx < x && ty > y && ok_w {
                *slot = 52;
                x -= 1;
            } else if tx < x && ty > y && ok_s {
                *slot = 56;
                y += 1;
            } else if tx < x && ty < y && ok_w {
                *slot = 52;
                x -= 1;
            } else if tx < x && ty < y && ok_n {
                *slot = 50;
                y -= 1;
            } else if tx == x + 1 || ty == y + 1 || tx == x - 1 || ty == y - 1 {
                *slot = 0;
                break;
            } else if tx == x && ty > y && ok_se && (ok_s || ok_e) {
                *slot = 57;
                x += 1;
                y += 1;
            } else if tx == x && ty > y && ok_sw && (ok_s || ok_w) {
                *slot = 55;
                x -= 1;
                y += 1;
            } else if tx == x && ty < y && ok_ne && (ok_n || ok_e) {
                *slot = 51;
                x += 1;
                y -= 1;
            } else if tx == x && ty < y && ok_nw && (ok_n || ok_w) {
                *slot = 49;
                x -= 1;
                y -= 1;
            } else if tx < x && ty == y && ok_sw && (ok_s || ok_w) {
                *slot = 55;
                x -= 1;
                y += 1;
            } else if tx < x && ty == y && ok_nw && (ok_n || ok_w) {
                *slot = 49;
                x -= 1;
                y -= 1;
            } else if tx > x && ty == y && ok_se && (ok_s || ok_e) {
                *slot = 57;
                x += 1;
                y += 1;
            } else if tx > x && ty == y && ok_ne && (ok_n || ok_e) {
                *slot = 51;
                x += 1;
                y -= 1;
            } else {
                *slot = 0;
                break;
            }
        }

        if last_x == x && last_y == y {
            return (false, route);
        }
        *target_x = x;
        *target_y = y;
        (true, route)
    }
}
