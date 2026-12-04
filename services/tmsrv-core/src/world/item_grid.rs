//! Ground-item occupancy grid (`pItemGrid`), view bounds (`GetInView`/`GetInHalf`), and `GetAttribute`.

use crate::tables::{HALFGRIDX, HALFGRIDY, MAX_GRIDX, MAX_GRIDY, VIEWGRIDX, VIEWGRIDY};
use crate::world::terrain::{AttributeMap, HeightMap};

/// Windowed `u16` ground-item occupancy grid (`pItemGrid`).
#[derive(Debug, Clone)]
pub struct ItemGrid {
    pos_x: i32,
    pos_y: i32,
    width: i32,
    height: i32,
    cells: Vec<u16>,
}

impl ItemGrid {
    /// Creates an empty item occupancy grid covering `[pos_x..pos_x+width, pos_y..pos_y+height]`.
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

    /// Immutable access to contiguous occupancy cells.
    #[must_use]
    #[inline]
    pub fn cells(&self) -> &[u16] {
        &self.cells
    }

    /// Contiguous horizontal slice `[x0..x1]` at world row `y` if inside window bounds.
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

    /// Clears all cells to zero without reallocating.
    #[inline]
    pub fn clear(&mut self) {
        self.cells.fill(0);
    }

    /// Reads occupant ground-item slot ID at world `(x, y)`.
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

    /// Sets occupant ground-item slot ID at world `(x, y)`.
    #[inline]
    pub fn set(&mut self, x: i32, y: i32, item_id: u16) {
        let lx = x - self.pos_x;
        let ly = y - self.pos_y;
        if lx >= 0 && ly >= 0 && lx < self.width && ly < self.height {
            self.cells[(ly as usize) * (self.width as usize) + (lx as usize)] = item_id;
        }
    }

    /// Finds the first free walkable tile in the 3×3 neighborhood (`GetFunc.cpp::GetEmptyItemGrid`).
    pub fn find_empty(&self, grid_x: &mut i32, grid_y: &mut i32, heights: &HeightMap) -> bool {
        if *grid_x < 0 || *grid_y < 0 || *grid_x >= MAX_GRIDX as i32 || *grid_y >= MAX_GRIDY as i32 {
            return false;
        }
        if self.get(*grid_x, *grid_y) == 0 && heights.get(*grid_x, *grid_y).is_some_and(|h| h != 127) {
            return true;
        }
        let cx = *grid_x;
        let cy = *grid_y;
        for y in (cy - 1)..=(cy + 1) {
            if y < 0 || y >= MAX_GRIDY as i32 {
                continue;
            }
            for x in (cx - 1)..=(cx + 1) {
                if x < 0 || x >= MAX_GRIDX as i32 {
                    continue;
                }
                if self.get(x, y) == 0 && heights.get(x, y).is_some_and(|h| h != 127) {
                    *grid_x = x;
                    *grid_y = y;
                    return true;
                }
            }
        }
        false
    }
}

/// Returns `true` when `(ax, ay)` and `(bx, by)` lie within `VIEWGRIDX x VIEWGRIDY` (`GetInView`).
#[must_use]
#[inline]
pub const fn in_view(ax: i32, ay: i32, bx: i32, by: i32) -> bool {
    ax >= bx - VIEWGRIDX && ax <= bx + VIEWGRIDX && ay >= by - VIEWGRIDY && ay <= by + VIEWGRIDY
}

/// Returns `true` when `(ax, ay)` and `(bx, by)` lie within `HALFGRIDX x HALFGRIDY` (`GetInHalf`).
#[must_use]
#[inline]
pub const fn in_half(ax: i32, ay: i32, bx: i32, by: i32) -> bool {
    ax >= bx - HALFGRIDX && ax <= bx + HALFGRIDX && ay >= by - HALFGRIDY && ay <= by + HALFGRIDY
}

/// Reads the 4×4 tile attribute byte safely (`GetFunc.cpp::GetAttribute`).
#[must_use]
#[inline]
pub fn get_attribute(attr: &AttributeMap, x: i32, y: i32) -> u8 {
    if x < 0 || x > MAX_GRIDX as i32 || y < 0 || y > MAX_GRIDY as i32 {
        return 0;
    }
    attr.get_world(x, y)
}
