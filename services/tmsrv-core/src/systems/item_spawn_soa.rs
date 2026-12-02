//! Contiguous `u64` free/decay ground-item bitmasks and context types for Slice 9 (`ItemSpawnSystem.cpp`).

use dbsrv_core::prng::W2Rng;

use crate::dispatch::{DispatchSink, DispatchWorld};
use crate::entities::GroundItem;
use crate::systems::item_bonus::BonusLevelDiag;
use crate::tables::MAX_ITEM;
use crate::tables::item_spawn_tables::LevelItemTable;

/// Simulation boundary sink extending [`DispatchSink`] for Slice 9 `ItemSpawnSystem` side effects.
pub trait ItemSpawnSink: DispatchSink {
    fn on_save_user(&mut self, conn: usize, export: i32);
    fn on_db_send_packet(&mut self, pkt: &[u8]);
    fn on_user_log(&mut self, msg: &str, user_tag: &str, ip: u32);
}

/// Mutable global item-decay & drop-diagnostic state (`ItemCount`, `g_dwInitItem`, `g_dLevel*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemSpawnState {
    pub item_count: i32,
    pub dw_init_item: i32,
    pub bonus_diag: BonusLevelDiag,
}

impl Default for ItemSpawnState {
    fn default() -> Self {
        Self {
            item_count: 100,
            dw_init_item: 0,
            bonus_diag: BonusLevelDiag::default(),
        }
    }
}

/// Borrowed mutable world context for Slice 9 `ItemSpawnSystem` routines.
pub struct ItemSpawnContext<'a, 'w> {
    pub world: &'a mut DispatchWorld<'w>,
    pub level_items: &'a LevelItemTable,
    pub state: &'a mut ItemSpawnState,
    pub item_soa: Option<&'a mut GroundItemSoA>,
    pub rng: &'a mut W2Rng,
    pub use_soa: bool,
}

/// Word-packed `u64` bitsets accelerating `GetEmptyItem()` (`1..MAX_ITEM`) and `ProcessDecayItem()`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroundItemSoA {
    /// Set bit `i` means `ground_items[i].mode == 0` (`1 <= i < MAX_ITEM`).
    pub free_item_mask: Vec<u64>,
    /// Set bit `i` means `ground_items[i].mode != 0 && mode != 2 && item.index != 1727`.
    pub decay_active_mask: Vec<u64>,
    limit: usize,
}

impl GroundItemSoA {
    /// Allocates empty bitsets sized for `limit.min(MAX_ITEM)` slots (with slot `0` reserved).
    #[must_use]
    pub fn with_capacity(limit: usize) -> Self {
        let cap = limit.min(MAX_ITEM);
        let words = cap.div_ceil(64).max(1);
        let mut out = Self {
            free_item_mask: vec![0u64; words],
            decay_active_mask: vec![0u64; words],
            limit: cap,
        };
        out.reset_empty(cap);
        out
    }

    /// Re-initializes bitsets for all-empty `1..cap` in `O(words)`.
    pub fn reset_empty(&mut self, cap: usize) {
        let cap = cap.min(MAX_ITEM);
        self.limit = cap;
        let words = cap.div_ceil(64).max(1);
        if self.free_item_mask.len() < words {
            self.free_item_mask.resize(words, 0);
        }
        if self.decay_active_mask.len() < words {
            self.decay_active_mask.resize(words, 0);
        }
        self.decay_active_mask.fill(0);
        self.free_item_mask.fill(0);
        for (w, slot) in self.free_item_mask.iter_mut().enumerate().take(cap.div_ceil(64)) {
            let base = w << 6;
            let mut m = !0u64;
            if w == 0 {
                m &= !1u64; // slot 0 is invalid/sentinel
            }
            if base + 64 > cap {
                m &= (1u64 << (cap - base)) - 1;
            }
            *slot = m;
        }
    }

    /// Rebuilds `free_item_mask` and `decay_active_mask` from `ground_items`.
    pub fn sync_from_world(&mut self, ground_items: &[GroundItem]) {
        let cap = ground_items.len().min(MAX_ITEM);
        self.limit = cap;
        let words = cap.div_ceil(64).max(1);
        self.free_item_mask.clear();
        self.free_item_mask.resize(words, 0);
        self.decay_active_mask.clear();
        self.decay_active_mask.resize(words, 0);
        for (i, g) in ground_items.iter().enumerate().take(cap).skip(1) {
            if g.mode == 0 {
                self.free_item_mask[i >> 6] |= 1u64 << (i & 63);
            } else if g.mode != 2 && g.item.index != 1727 {
                self.decay_active_mask[i >> 6] |= 1u64 << (i & 63);
            }
        }
    }

    /// Marks `slot` occupied (`free=0`) and tracks decay eligibility.
    #[inline]
    pub fn sync_slot(&mut self, slot: usize, g: &GroundItem) {
        if slot == 0 || slot >= self.limit {
            return;
        }
        let w = slot >> 6;
        let bit = 1u64 << (slot & 63);
        if g.mode == 0 {
            self.free_item_mask[w] |= bit;
            self.decay_active_mask[w] &= !bit;
        } else {
            self.free_item_mask[w] &= !bit;
            if g.mode != 2 && g.item.index != 1727 {
                self.decay_active_mask[w] |= bit;
            } else {
                self.decay_active_mask[w] &= !bit;
            }
        }
    }

    /// Finds the lowest free ground-item slot in `1..limit` (`GetEmptyItem`) in O(words) trailing-zeros.
    #[must_use]
    #[inline]
    pub fn find_empty_item(&self, ground_len: usize) -> usize {
        let cap = self.limit.min(ground_len).min(MAX_ITEM);
        if cap <= 1 {
            return 0;
        }
        let max_w = (cap - 1) >> 6;
        for (w, &word_raw) in self.free_item_mask.iter().enumerate().take(max_w + 1) {
            let mut word = word_raw;
            if w == 0 {
                word &= !1u64;
            }
            if w == max_w && (cap & 63) != 0 {
                word &= (1u64 << (cap - (w << 6))) - 1;
            }
            if word != 0 {
                let idx = (w << 6) + word.trailing_zeros() as usize;
                return if idx < cap { idx } else { 0 };
            }
        }
        0
    }

    /// Returns the active capacity tracked by this bitset (`<= MAX_ITEM`).
    #[must_use]
    #[inline]
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Returns masked `decay_active_mask[w]` clipped to bit indices `[lo..=hi]`.
    #[must_use]
    #[inline]
    pub fn masked_decay_word(&self, w: usize, lo: usize, hi: usize) -> u64 {
        let mut word = *self.decay_active_mask.get(w).unwrap_or(&0);
        if w == (lo >> 6) {
            word &= !0u64 << (lo & 63);
        }
        if w == (hi >> 6) && (hi & 63) != 63 {
            word &= (1u64 << ((hi & 63) + 1)) - 1;
        }
        word
    }

    /// Iterates set decay-eligible bits in `[lo..hi]` (`1 <= lo <= hi < limit`) in ascending index order.
    #[inline]
    pub fn for_each_decay_in_range<F: FnMut(usize)>(&self, lo: usize, hi: usize, mut f: F) {
        if self.limit == 0 || hi < lo {
            return;
        }
        let lo = lo.max(1);
        let hi = hi.min(self.limit - 1);
        if lo > hi {
            return;
        }
        for w in (lo >> 6)..=(hi >> 6) {
            let mut word = self.masked_decay_word(w, lo, hi);
            while word != 0 {
                let idx = (w << 6) + word.trailing_zeros() as usize;
                word &= word - 1;
                f(idx);
            }
        }
    }
}

/// Iterates exact ordered `(lo, hi)` inclusive slot segments visited by C++ `ProcessDecayItem`
/// and returns the updated `ItemCount` cursor after the pass (O(wraps) instead of O(`MAX_ITEM`)).
#[inline]
pub fn for_each_decay_segment<F: FnMut(usize, usize)>(
    mut item_count: i32,
    dw_init_item: i32,
    max_item: usize,
    mut on_seg: F,
) -> i32 {
    let limit = max_item as i32;
    let mut i = 0i32;
    while i < item_count {
        let next = item_count + 1;
        if next >= limit {
            let reset = dw_init_item + 1;
            item_count = reset;
            if reset >= 0 && (reset as usize) < max_item {
                on_seg(reset as usize, reset as usize);
            }
            i += 1;
        } else {
            let steps = (limit - 1 - item_count).max(1);
            let hi = item_count + steps;
            if next >= 0 && (hi as usize) < max_item {
                on_seg(next as usize, hi as usize);
            }
            item_count = hi;
            i += steps;
        }
    }
    item_count
}
