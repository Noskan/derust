//! 2D inventory grid occupancy (`u64` bitboards & scalar buffers) and placed item CRUD.

use tmclient_common::types::Item;

pub use crate::grid_types::{GridItemType, GridKind, ITEM_GRID_XY, check_pos, check_type, item_grid_dimensions};
use crate::item_visual::GridItemVisual;

/// Single-register `u64` 2D bitboard for grids up to `64` cells (`5x3=15`, `5x8=40`, `10x1=10`).
///
/// Replaces `new int[cols * rows]` heap allocation and `O(W * H)` inner nested loops with a
/// branchless `u64` bitwise intersection (`(self.bits & mask) == 0`).
///
/// # Examples
/// ```
/// use tmclient_inventory::grid_bits::GridBitboard64;
///
/// let mut bb = GridBitboard64::new(3, 5);
/// assert_eq!(bb.find_empty_slot(2, 2), Some((0, 0)));
/// bb.bits |= bb.rect_mask(0, 0, 2, 2);
/// assert!(!bb.can_it_add(1, 1, 1, 1));
/// assert_eq!(bb.find_empty_slot(1, 3), Some((2, 0)));
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridBitboard64 {
    /// Bit `y * cols + x` is `1` iff cell `(x, y)` is occupied.
    pub bits: u64,
    /// Number of rows (`rows * cols <= 64`).
    pub rows: i32,
    /// Number of columns (`rows * cols <= 64`).
    pub cols: i32,
}

impl GridBitboard64 {
    /// Creates an empty `rows x cols` bitboard.
    #[must_use]
    pub const fn new(rows: i32, cols: i32) -> Self {
        Self { bits: 0, rows, cols }
    }

    /// Computes the `u64` bitmask covering `(x..x+w, y..y+h)` inside `cols x rows`.
    #[inline]
    #[must_use]
    pub const fn rect_mask(self, x: i32, y: i32, w: i32, h: i32) -> u64 {
        if w <= 0 || h <= 0 || x < 0 || y < 0 {
            return 0;
        }
        let cw = if x + w > self.cols { self.cols - x } else { w };
        let ch = if y + h > self.rows { self.rows - y } else { h };
        if cw <= 0 || ch <= 0 {
            return 0;
        }
        let row_bits: u64 = ((1u64 << (cw as u32)) - 1) << (x as u32);
        let mut mask = 0u64;
        let mut dy = 0;
        while dy < ch {
            let shift = ((y + dy) * self.cols) as u32;
            if shift < 64 {
                mask |= row_bits << shift;
            }
            dy += 1;
        }
        mask
    }

    /// Single-cycle occupancy check (`SGridControl::CanItAdd`).
    #[inline]
    #[must_use]
    pub const fn can_it_add(self, x: i32, y: i32, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 || x < 0 || y < 0 || x + w > self.cols || y + h > self.rows {
            return false;
        }
        (self.bits & self.rect_mask(x, y, w, h)) == 0
    }

    /// Scans column-major (`nX` outer, `nY` inner, matching `SGridControl::CanAddItemInEmpty`) in `O(cells)`.
    #[inline]
    #[must_use]
    pub const fn find_empty_slot(self, w: i32, h: i32) -> Option<(i32, i32)> {
        if w <= 0 || h <= 0 || w > self.cols || h > self.rows {
            return None;
        }
        let max_x = self.cols - w;
        let max_y = self.rows - h;
        let mut nx = 0;
        while nx <= max_x {
            let mut ny = 0;
            while ny <= max_y {
                if (self.bits & self.rect_mask(nx, ny, w, h)) == 0 {
                    return Some((nx, ny));
                }
                ny += 1;
            }
            nx += 1;
        }
        None
    }
}

/// Placed item entry inside an [`InventoryGrid`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GridPlacedItem {
    /// Underlying 8-byte `STRUCT_ITEM`.
    pub item: Item,
    /// Top-left cell X coordinate.
    pub cell_x: i32,
    /// Top-left cell Y coordinate.
    pub cell_y: i32,
    /// Width in cells (`1..=2`).
    pub cell_w: i32,
    /// Height in cells (`1..=4`).
    pub cell_h: i32,
    /// Resolved texture/sanc/legend visual metadata.
    pub visual: GridItemVisual,
    /// Tint color (`0xFFFFFFFF` normal, `0xFFFF0000` locked in trade/combine).
    pub dw_color: u32,
    /// Selection state (`m_bSelect`).
    pub selected: bool,
}

impl GridPlacedItem {
    /// Returns `true` if `(px, py)` falls inside `[cell_x..cell_x+cell_w, cell_y..cell_y+cell_h)`.
    #[inline]
    #[must_use]
    pub const fn contains_cell(&self, px: i32, py: i32) -> bool {
        px >= self.cell_x && py >= self.cell_y && px < self.cell_x + self.cell_w && py < self.cell_y + self.cell_h
    }
}

/// Safe Rust inventory/cargo/shop/belt grid container (`SGridControl` domain state).
#[derive(Clone, Debug)]
pub struct InventoryGrid {
    /// Control ID (`67072..=67075` inv pages, `67328..=67330` cargo pages, `65556` right-hand, etc.).
    pub control_id: u32,
    /// Equipment slot filter (`m_eItemType`).
    pub item_type: GridItemType,
    /// Container role (`m_eGridType`).
    pub grid_kind: GridKind,
    /// Row count (`m_nRowGridCount`).
    pub rows: i32,
    /// Column count (`m_nColumnGridCount`).
    pub cols: i32,
    /// Fast `u64` bitboard occupancy for Stage 3/4.
    pub bitboard: GridBitboard64,
    /// Scalar cell buffer retained for Stage 2 (`--scalar`) A/B benchmarking.
    pub filled_scalar: Vec<u8>,
    /// Placed items (`<= 128`).
    pub items: Vec<GridPlacedItem>,
    /// Bound NPC / merchant ID (`m_dwMerchantID`).
    pub merchant_id: u32,
    /// Auto-trade gold price (`m_nTradeMoney`).
    pub trade_money: i32,
    /// Drag-over highlight color (`m_dwEnableColor`).
    pub enable_color: u32,
}

impl InventoryGrid {
    /// Creates an empty `rows x cols` grid with `item_type` and `grid_kind`.
    #[must_use]
    pub fn new(control_id: u32, rows: i32, cols: i32, item_type: GridItemType, grid_kind: GridKind) -> Self {
        let cap = (rows.max(0) * cols.max(0)) as usize;
        Self {
            control_id,
            item_type,
            grid_kind,
            rows,
            cols,
            bitboard: GridBitboard64::new(rows, cols),
            filled_scalar: vec![0u8; cap],
            items: Vec::with_capacity(16),
            merchant_id: 0,
            trade_money: 0,
            enable_color: 0,
        }
    }

    /// Clears all placed items and occupancy bits (`SGridControl::Empty`).
    pub fn empty(&mut self) {
        self.bitboard.bits = 0;
        self.filled_scalar.fill(0);
        self.items.clear();
    }

    /// Scalar 2D nested-loop occupancy check (`SGridControl::CanItAdd`, Stage 2 baseline).
    #[must_use]
    pub fn can_it_add_scalar(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        if w <= 0 || h <= 0 || x < 0 || y < 0 || x + w > self.cols || y + h > self.rows {
            return false;
        }
        let cols = self.cols as usize;
        for ny in 0..(h as usize) {
            for nx in 0..(w as usize) {
                let idx = (x as usize + nx) + cols * (y as usize + ny);
                if self.filled_scalar.get(idx).copied().unwrap_or(1) == 1 {
                    return false;
                }
            }
        }
        true
    }

    /// Finds the first empty `(x, y)` slot using either the `u64` bitboard or scalar loop.
    #[must_use]
    pub fn can_add_item_in_empty(&self, w: i32, h: i32, scalar_mode: bool) -> (i32, i32) {
        if !scalar_mode && self.rows * self.cols <= 64 {
            return self.bitboard.find_empty_slot(w, h).unwrap_or((-1, -1));
        }
        for nx in 0..=(self.cols - w) {
            for ny in 0..=(self.rows - h) {
                if self.can_it_add_scalar(nx, ny, w, h) {
                    return (nx, ny);
                }
            }
        }
        (-1, -1)
    }

    /// Places an item at `(cell_x, cell_y)`, setting both bitboard and scalar occupancy masks.
    pub fn add_item(&mut self, item: Item, visual: GridItemVisual, cell_x: i32, cell_y: i32) {
        let w = visual.cell_w;
        let h = visual.cell_h;
        self.bitboard.bits |= self.bitboard.rect_mask(cell_x, cell_y, w, h);
        let cols = self.cols as usize;
        for ny in 0..h.max(0) {
            for nx in 0..w.max(0) {
                let cx = cell_x + nx;
                let cy = cell_y + ny;
                if cx >= 0 && cx < self.cols && cy >= 0 && cy < self.rows {
                    self.filled_scalar[(cx as usize) + cols * (cy as usize)] = 1;
                }
            }
        }
        self.items.push(GridPlacedItem {
            item,
            cell_x,
            cell_y,
            cell_w: w,
            cell_h: h,
            visual,
            dw_color: 0xFFFF_FFFF,
            selected: false,
        });
    }

    /// Safe `AddItemInEmpty` fixing the legacy bug where `AddItemInEmpty` ignored `m_pbFilled`.
    pub fn add_item_in_empty(&mut self, item: Item, visual: GridItemVisual, scalar_mode: bool) -> (i32, i32) {
        let (sx, sy) = self.can_add_item_in_empty(visual.cell_w, visual.cell_h, scalar_mode);
        if sx >= 0 && sy >= 0 {
            self.add_item(item, visual, sx, sy);
        }
        (sx, sy)
    }

    /// Looks up the placed item covering `(cell_x, cell_y)` (`SGridControl::GetItem`).
    #[must_use]
    pub fn get_item(&self, cell_x: i32, cell_y: i32) -> Option<&GridPlacedItem> {
        if self.grid_kind.is_single_slot_container(self.item_type) {
            return self.items.first();
        }
        let mut found = None;
        for it in &self.items {
            if it.contains_cell(cell_x, cell_y) {
                found = Some(it);
            }
        }
        found
    }

    /// Removes and returns the first placed item covering `(cell_x, cell_y)` (`SGridControl::PickupItem`).
    pub fn pickup_item(&mut self, cell_x: i32, cell_y: i32) -> Option<GridPlacedItem> {
        let pos = self.items.iter().position(|it| it.contains_cell(cell_x, cell_y))?;
        let removed = self.items.remove(pos);
        self.bitboard.bits &= !self
            .bitboard
            .rect_mask(removed.cell_x, removed.cell_y, removed.cell_w, removed.cell_h);
        let cols = self.cols as usize;
        for ny in removed.cell_y..(removed.cell_y + removed.cell_h) {
            for nx in removed.cell_x..(removed.cell_x + removed.cell_w) {
                if nx >= 0 && nx < self.cols && ny >= 0 && ny < self.rows {
                    self.filled_scalar[(nx as usize) + cols * (ny as usize)] = 0;
                }
            }
        }
        Some(removed)
    }
}
