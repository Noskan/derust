//! Safe Rust bitset accelerator (`TradeSlotSoA`) & `Cargo[126]/Cargo[127]` overflow compaction for Slice 16.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::send_item;
use crate::items::ability::get_item_ability;
use crate::items::clear_item;
use crate::items::inventory::{can_cargo, sort_trade_item};
use crate::tables::effects::EF_GRID;
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::ITEM_PLACE_CARGO;
use crate::tables::item_tables::ITEM_GRID;
use crate::tables::{CARGOGRIDX, CARGOGRIDY, MAX_CARGO, MAX_CARRY, MAX_ITEMLIST, MAX_TRADE, MAX_USER};

/// Bitset accelerator for carry free slots (`64`-bit per user) & `14`-row `[u16; 14]` cargo occupancy.
#[derive(Debug, Clone)]
pub struct TradeSlotSoA {
    /// Bit `i == 1` iff `mobs[conn].mob.carry[i].index == 0`.
    pub carry_free_mask: Vec<u64>,
    /// Reusable `14`-row `9`-bit occupancy grid eliminating nested `O(126*128)` scans.
    pub cargo_rows: [u16; CARGOGRIDY],
    /// L1 static row-mask LUT (`26 KB`) for base item grids without instance `EF_GRID` override.
    pub grid_mask_lut: Option<Box<[[u8; 4]; MAX_ITEMLIST]>>,
}

impl TradeSlotSoA {
    /// Allocates SoA slot bitsets for `user_cap` users (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(user_cap: usize) -> Self {
        Self {
            carry_free_mask: vec![!0u64; user_cap.min(MAX_USER)],
            cargo_rows: [0u16; CARGOGRIDY],
            grid_mask_lut: None,
        }
    }

    /// Precomputes the static `[[u8; 4]; MAX_ITEMLIST]` item grid row-mask table.
    pub fn init_grid_lut(&mut self, list: &ItemList) {
        let mut lut = vec![[0u8; 4]; MAX_ITEMLIST].into_boxed_slice();
        for (id, dst) in lut.iter_mut().enumerate() {
            let base = Item {
                index: id as i16,
                effects: Item::empty().effects,
            };
            *dst = Self::item_row_masks(&base, list);
        }
        let arr: Box<[[u8; 4]; MAX_ITEMLIST]> = lut.try_into().expect("MAX_ITEMLIST length");
        self.grid_mask_lut = Some(arr);
    }

    /// Returns 4 row bitmasks via L1 LUT when no instance `EF_GRID` override is present.
    #[must_use]
    #[inline]
    pub fn row_masks_fast(&self, item: &Item, list: &ItemList) -> [u8; 4] {
        if let Some(lut) = &self.grid_mask_lut
            && !item.effects.iter().any(|ef| ef.effect == EF_GRID)
        {
            let idx = item.index;
            if idx > 0 && (idx as usize) < MAX_ITEMLIST {
                return lut[idx as usize];
            }
        }
        Self::item_row_masks(item, list)
    }

    /// Recomputes `carry_free_mask[conn]` from `mobs[conn].mob.carry`.
    #[inline]
    pub fn sync_carry_slot(&mut self, conn: usize, carry: &[Item; MAX_CARRY]) {
        if conn >= self.carry_free_mask.len() {
            return;
        }
        let mut mask = 0u64;
        for (i, item) in carry.iter().enumerate() {
            if item.index == 0 {
                mask |= 1u64 << i;
            }
        }
        self.carry_free_mask[conn] = mask;
    }

    /// Marks `carry[slot]` occupied/free in `O(1)`.
    #[inline]
    pub fn set_carry_occupied(&mut self, conn: usize, slot: usize, occupied: bool) {
        if conn < self.carry_free_mask.len() && slot < MAX_CARRY {
            if occupied {
                self.carry_free_mask[conn] &= !(1u64 << slot);
            } else {
                self.carry_free_mask[conn] |= 1u64 << slot;
            }
        }
    }

    /// Returns first free slot in `0..60`, or `60` if all 60 are full (preserving C++ sentinel).
    #[must_use]
    #[inline]
    pub fn first_free_carry_60(&self, conn: usize) -> usize {
        let usable_mask = self.carry_free_mask.get(conn).copied().unwrap_or(0) & ((1u64 << 60) - 1);
        if usable_mask == 0 {
            60
        } else {
            usable_mask.trailing_zeros() as usize
        }
    }

    /// Packs `ITEM_GRID` 2x4 footprint for `item` into 4 row bitmasks (`2` bits per row).
    #[must_use]
    #[inline]
    pub fn item_row_masks(item: &Item, list: &ItemList) -> [u8; 4] {
        let g = get_item_ability(item, EF_GRID, list);
        let idx = if (0..8).contains(&g) { g as usize } else { 0 };
        let grid = ITEM_GRID[idx];
        [
            u8::from(grid[0][0] == 1) | (u8::from(grid[0][1] == 1) << 1),
            u8::from(grid[1][0] == 1) | (u8::from(grid[1][1] == 1) << 1),
            u8::from(grid[2][0] == 1) | (u8::from(grid[2][1] == 1) << 1),
            u8::from(grid[3][0] == 1) | (u8::from(grid[3][1] == 1) << 1),
        ]
    }

    /// Builds 14-row occupancy bitmask from `cargo[..MAX_CARGO]` in one `O(N)` pass.
    pub fn build_cargo_rows(&mut self, cargo: &[Item; MAX_CARGO], list: &ItemList) {
        self.cargo_rows.fill(0);
        for (i, slot) in cargo.iter().enumerate() {
            if slot.index == 0 {
                continue;
            }
            let masks = self.row_masks_fast(slot, list);
            let tx = i % CARGOGRIDX;
            let ty = i / CARGOGRIDX;
            for (yy, &rm) in masks.iter().enumerate() {
                if rm != 0 {
                    let cy = ty + yy;
                    if cy < CARGOGRIDY {
                        self.cargo_rows[cy] |= (u16::from(rm) << tx) & 0x01FF;
                    }
                }
            }
        }
    }

    /// Checks in `O(1)` bit ops whether `masks` fits at `(dest_x, dest_y)` inside `self.cargo_rows`.
    #[must_use]
    #[inline]
    pub fn can_place_in_rows(&self, masks: [u8; 4], dest_x: usize, dest_y: usize) -> bool {
        if dest_x >= CARGOGRIDX {
            return false;
        }
        for (yy, &rm) in masks.iter().enumerate() {
            if rm == 0 {
                continue;
            }
            let cy = dest_y + yy;
            if cy >= CARGOGRIDY {
                return false;
            }
            let shifted = u16::from(rm) << dest_x;
            if (shifted >> CARGOGRIDX) != 0 || (self.cargo_rows[cy] & shifted) != 0 {
                return false;
            }
        }
        true
    }

    /// Marks placed item bits into `self.cargo_rows` in `O(1)` without re-scanning `cargo`.
    #[inline]
    pub fn mark_placed_in_rows(&mut self, masks: [u8; 4], dest_x: usize, dest_y: usize) {
        for (yy, &rm) in masks.iter().enumerate() {
            if rm != 0 {
                let cy = dest_y + yy;
                if cy < CARGOGRIDY {
                    self.cargo_rows[cy] |= (u16::from(rm) << dest_x) & 0x01FF;
                }
            }
        }
    }

    /// Validates whether `opponent_trade` fits after freeing `my_trade`, using a 60-bit mask (`O(1)`/item).
    pub fn can_trade_fast(
        dest: &mut [Item; MAX_CARRY],
        carry: &[Item; MAX_CARRY],
        my_trade: &[u8; MAX_TRADE],
        opponent_trade: &[Item; MAX_TRADE],
        list: &ItemList,
    ) -> bool {
        *dest = *carry;
        for &raw_pos in my_trade {
            let pos = usize::from(raw_pos);
            if pos < MAX_CARRY {
                clear_item(&mut dest[pos]);
            }
        }

        let mut allowed = (1u64 << 30) - 1;
        if dest[60].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 30;
        }
        if dest[61].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 45;
        }
        let mut free = 0u64;
        for (slot, item) in dest.iter().take(MAX_CARRY - 4).enumerate() {
            if item.index == 0 {
                free |= 1u64 << slot;
            }
        }
        free &= allowed;

        let mut non_empty = 0usize;
        let mut single = Item::empty();
        for &opp in opponent_trade {
            if opp.index != 0 {
                single = opp;
                non_empty += 1;
            }
        }
        if non_empty == 0 {
            return true;
        }
        if non_empty == 1 {
            if free == 0 {
                return false;
            }
            dest[free.trailing_zeros() as usize] = single;
            return true;
        }

        let mut opp_temp = *opponent_trade;
        sort_trade_item(&mut opp_temp, EF_GRID, list);
        for &opp in &opp_temp {
            if opp.index == 0 {
                continue;
            }
            if free == 0 {
                return false;
            }
            let slot = free.trailing_zeros() as usize;
            dest[slot] = opp;
            free &= free - 1;
        }
        true
    }
}

/// Compacts overflow slots `Cargo[126]` and `Cargo[127]` into `Cargo[0..126]`, using `TradeSlotSoA` when active.
pub(crate) fn compact_overflow_cargo(
    ctx: &mut crate::systems::trade_state::TradeContext<'_, '_, '_>,
    sink: &mut dyn crate::systems::trade_state::TradeHandlerSink,
    conn: usize,
) {
    let s2 = ctx.sess.world.users[conn].cargo[MAX_CARGO - 2];
    let s3 = ctx.sess.world.users[conn].cargo[MAX_CARGO - 1];
    if s2.index == 0 && s3.index == 0 {
        return;
    }
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.slot_soa.as_deref_mut()
    {
        let m2 = soa.row_masks_fast(&s2, ctx.sess.world.item_list);
        let m3 = soa.row_masks_fast(&s3, ctx.sess.world.item_list);
        soa.build_cargo_rows(&ctx.sess.world.users[conn].cargo, ctx.sess.world.item_list);
        for cy in 0..CARGOGRIDY {
            let mut active2 = ctx.sess.world.users[conn].cargo[MAX_CARGO - 2];
            let mut active3 = ctx.sess.world.users[conn].cargo[MAX_CARGO - 1];
            if active2.index == 0 && active3.index == 0 {
                break;
            }
            let row_full = (soa.cargo_rows[cy] & 0x01FF) == 0x01FF;
            if row_full && ((active2.index != 0 && m2[0] != 0) || (active2.index == 0 && m3[0] != 0)) {
                continue;
            }
            for cx in 0..CARGOGRIDX {
                if active2.index != 0 {
                    if soa.can_place_in_rows(m2, cx, cy) {
                        let i = cy * CARGOGRIDX + cx;
                        ctx.sess.world.users[conn].cargo[i] = active2;
                        ctx.sess.world.users[conn].cargo[MAX_CARGO - 2] = Item::empty();
                        soa.mark_placed_in_rows(m2, cx, cy);
                        ctx.sess
                            .world
                            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, i as i32, &active2));
                        active2 = Item::empty();
                    }
                } else if active3.index != 0 {
                    if soa.can_place_in_rows(m3, cx, cy) {
                        let i = cy * CARGOGRIDX + cx;
                        ctx.sess.world.users[conn].cargo[i] = active3;
                        ctx.sess.world.users[conn].cargo[MAX_CARGO - 1] = Item::empty();
                        soa.mark_placed_in_rows(m3, cx, cy);
                        ctx.sess
                            .world
                            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, i as i32, &active3));
                        active3 = Item::empty();
                    }
                } else {
                    break;
                }
            }
        }
        return;
    }

    for i in 0..126 {
        let (cx, cy) = ((i % 9) as i32, (i / 9) as i32);
        let st2 = ctx.sess.world.users[conn].cargo[MAX_CARGO - 2];
        if st2.index != 0 {
            if can_cargo(
                &st2,
                &ctx.sess.world.users[conn].cargo,
                cx,
                cy,
                ctx.sess.world.item_list,
            ) {
                ctx.sess.world.users[conn].cargo[i] = st2;
                ctx.sess.world.users[conn].cargo[MAX_CARGO - 2] = Item::empty();
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, i as i32, &st2));
            }
        } else {
            let last = ctx.sess.world.users[conn].cargo[MAX_CARGO - 1];
            if last.index != 0
                && can_cargo(
                    &last,
                    &ctx.sess.world.users[conn].cargo,
                    cx,
                    cy,
                    ctx.sess.world.item_list,
                )
            {
                ctx.sess.world.users[conn].cargo[i] = last;
                ctx.sess.world.users[conn].cargo[MAX_CARGO - 1] = Item::empty();
                ctx.sess
                    .world
                    .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARGO, i as i32, &last));
            }
        }
    }
}
