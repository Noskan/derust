//! Carry inventory model ([`InventoryGrid`]) and automatic ingredient scanning (`CheckInv`).
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING};
//! use tmclient_gameplay::mix_inventory::InventoryGrid;
//! use tmclient_gameplay::mix_session::MixSession;
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{COLOR_INV_SELECTED, MixNeedRule, MixResultRecipe, NeedItemRef};
//!
//! let mut recipes = vec![MixResultRecipe::default(); MAX_MIX_RESULT];
//! recipes[1].npc_head = 68;
//! recipes[1].npc_x = 19;
//! recipes[1].npc_y = 15;
//! recipes[1].need_list[0] = NeedItemRef { access: 0, d_index: 413 };
//! let needs = vec![MixNeedRule::default(); MAX_MIX_NEED];
//! let soa = MixTableSoA::from_aos(&recipes, &needs);
//! let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! let msgs = vec![[0u8; 128]; MAX_STRING];
//!
//! let mut inv = InventoryGrid::new();
//! let mut ori = Item::empty();
//! ori.index = 413;
//! inv.set_cell(0, 0, 2, Some(ori));
//!
//! let mut mix = MixSession::new(1001);
//! mix.set_need_item_recipe_soa(1, false, &soa);
//! mix.check_inv_soa(&mut inv, &soa, &items, &msgs);
//! assert_eq!(mix.need_refer[0].have_volume, 1);
//! assert_eq!(mix.combine_pkt.carry_pos[0], 2);
//! assert_eq!(inv.cell_color(0, 0, 2), COLOR_INV_SELECTED);
//! ```

use tmclient_common::effects::EF_AMOUNT;
use tmclient_common::types::{Item, ItemListEntry, MAX_MIX_NEED};

use crate::mix_predicates::{is_same_item, is_same_item_precomputed};
use crate::mix_session::MixSession;
use crate::mix_soa::MixTableSoA;
use crate::mix_types::{
    COLOR_INV_NORMAL, COLOR_INV_SELECTED, CombinePacket, INV_COLS, INV_PAGES, INV_ROWS, INV_TOTAL_CELLS,
    MIX_NEED_SLOTS, MixNeedRule, MixResultRecipe,
};

/// Single cell inside the 4-page (`4 x 3 x 5 = 60`) carry inventory grid.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InvCell {
    /// Item stored at this cell (`None` if empty).
    pub item: Option<Item>,
    /// Visual ARGB highlight color (`0xFFFF_FFFF` unselected, `0xFFFF_0000` bound).
    pub color: u32,
}

/// Safe 60-cell (`4` pages x `3` rows x `5` cols) carry inventory grid with a 64-bit
/// occupied-and-unselected bitmask (`avail_mask`) for hardware `tzcnt` bitscan iteration.
#[derive(Clone, Debug)]
pub struct InventoryGrid {
    /// Flat array of `60` cells indexed by `15 * page + 5 * y + x`.
    pub cells: [InvCell; INV_TOTAL_CELLS],
    /// Bit `f` (`0..60`) is `1` iff `cells[f]` holds an unselected (`COLOR_INV_NORMAL`) item.
    pub avail_mask: u64,
    /// Bit `f` (`0..60`) is `1` iff `cells[f]` holds any item (selected or unselected).
    pub occupied_mask: u64,
}

impl Default for InventoryGrid {
    fn default() -> Self {
        Self::new()
    }
}

impl InventoryGrid {
    /// Creates an empty 60-cell inventory grid.
    #[inline]
    pub const fn new() -> Self {
        Self {
            cells: [InvCell { item: None, color: 0 }; INV_TOTAL_CELLS],
            avail_mask: 0,
            occupied_mask: 0,
        }
    }

    /// Clears all 60 cells and bitmasks in O(1) bitmask reset.
    pub fn clear(&mut self) {
        let mut m = self.occupied_mask;
        while m != 0 {
            let f = m.trailing_zeros() as usize;
            m &= m - 1;
            self.cells[f] = InvCell { item: None, color: 0 };
        }
        self.avail_mask = 0;
        self.occupied_mask = 0;
    }

    /// Computes flat carry slot index `0..59` from `(page, y, x)`.
    #[inline]
    pub const fn flat_index(page: usize, y: usize, x: usize) -> Option<usize> {
        if page < INV_PAGES && y < INV_ROWS && x < INV_COLS {
            Some(page * 15 + y * 5 + x)
        } else {
            None
        }
    }

    /// Places or removes an item at `(page, y, x)`.
    #[inline]
    pub fn set_cell(&mut self, page: usize, y: usize, x: usize, item: Option<Item>) {
        if let Some(flat) = Self::flat_index(page, y, x) {
            let bit = 1u64 << flat;
            if item.is_some() {
                self.occupied_mask |= bit;
                self.avail_mask |= bit;
                self.cells[flat] = InvCell {
                    item,
                    color: COLOR_INV_NORMAL,
                };
            } else {
                self.occupied_mask &= !bit;
                self.avail_mask &= !bit;
                self.cells[flat] = InvCell { item: None, color: 0 };
            }
        }
    }

    /// Returns the item at flat carry position `pos` (`0..59`), returning `None` on negative/OOB `pos`.
    #[inline]
    pub fn item_at_carry_pos(&self, pos: i8) -> Option<Item> {
        if pos >= 0 && (pos as usize) < INV_TOTAL_CELLS {
            self.cells[pos as usize].item
        } else {
            None
        }
    }

    /// Returns `dwColor` (`0` when empty) at `(page, y, x)`.
    #[inline]
    pub fn cell_color(&self, page: usize, y: usize, x: usize) -> u32 {
        Self::flat_index(page, y, x)
            .and_then(|f| self.cells[f].item.map(|_| self.cells[f].color))
            .unwrap_or(0)
    }
}

impl MixSession {
    /// Resets `combine_pkt` and restores all occupied inventory cells to `0xFFFF_FFFF` (`CItemMix::InvClear`).
    pub fn inv_clear(&mut self, inv: &mut InventoryGrid) {
        self.combine_pkt = CombinePacket::new(0);
        let mut m = inv.occupied_mask;
        while m != 0 {
            let f = m.trailing_zeros() as usize;
            m &= m - 1;
            inv.cells[f].color = COLOR_INV_NORMAL;
        }
        inv.avail_mask = inv.occupied_mask;
    }

    #[inline]
    pub(crate) fn bind_combine_slot(&mut self, start_slot: usize, item: Item, carry_pos: i8) -> bool {
        for k in start_slot..MIX_NEED_SLOTS {
            if self.combine_pkt.items[k].index == 0 {
                self.combine_pkt.items[k] = item;
                self.combine_pkt.carry_pos[k] = carry_pos;
                return true;
            }
        }
        false
    }

    /// Scans all 60 carry slots and binds exact ingredients (`AoS` scalar path).
    pub fn check_inv_aos(
        &mut self,
        inv: &mut InventoryGrid,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) {
        self.inv_clear(inv);
        let empty_need = MixNeedRule::default();

        for i in 0..MIX_NEED_SLOTS {
            let index = self.need_refer[i].d_index as i32;
            if index <= 0 {
                continue;
            }
            let is_direct = self.need_refer[i].item_list_refer != 0;
            let nd = if index >= 0 && (index as usize) < needs.len().min(MAX_MIX_NEED) {
                &needs[index as usize]
            } else {
                &empty_need
            };

            for (flat, cell) in inv.cells.iter_mut().enumerate() {
                let Some(it) = cell.item else { continue };
                if cell.color != COLOR_INV_NORMAL {
                    continue;
                }
                let carry_pos = flat as i8;
                if is_direct {
                    if ((it.index != 413 && it.index != 412)
                        || it.effects[0].effect != EF_AMOUNT as u8
                        || it.effects[0].value == 1)
                        && self.need_refer[i].d_index == (it.index as u32)
                        && self.need_refer[i].have_volume < 1
                    {
                        cell.color = COLOR_INV_SELECTED;
                        self.need_refer[i].have_volume += 1;
                        let _ = self.bind_combine_slot(i, it, carry_pos);
                    }
                } else if is_same_item(&nd.grid_item, &it, 4) != 0 {
                    if (it.index == 413 || it.index == 412)
                        && nd.grid_item.effects[0].effect == EF_AMOUNT as u8
                        && it.effects[0].effect == EF_AMOUNT as u8
                        && nd.grid_item.effects[0].value == it.effects[0].value
                        && self.need_refer[i].have_volume < nd.volume
                    {
                        cell.color = COLOR_INV_SELECTED;
                        self.need_refer[i].have_volume += 1;
                        let _ = self.bind_combine_slot(i, it, carry_pos);
                    }
                    if self.need_refer[i].have_volume < nd.volume
                        && (it.effects[0].effect != EF_AMOUNT as u8 || it.effects[0].value == 1)
                    {
                        cell.color = COLOR_INV_SELECTED;
                        self.need_refer[i].have_volume += 1;
                        let _ = self.bind_combine_slot(i, it, carry_pos);
                    }
                }
            }
        }
        self.set_text_list_aos(recipes, needs, item_list, messages);
    }

    /// Scans carry slots using `u64` `tzcnt` bitscans and [`MixTableSoA`] (`SoA` path).
    pub fn check_inv_soa(
        &mut self,
        inv: &mut InventoryGrid,
        soa: &MixTableSoA,
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) {
        self.inv_clear(inv);

        for i in 0..MIX_NEED_SLOTS {
            let index = self.need_refer[i].d_index as i32;
            if index <= 0 {
                continue;
            }
            let is_direct = self.need_refer[i].item_list_refer != 0;
            if is_direct {
                let target_idx = self.need_refer[i].d_index;
                let mut m = inv.avail_mask;
                while m != 0 {
                    let flat = m.trailing_zeros() as usize;
                    m &= m - 1;
                    let Some(it) = inv.cells[flat].item else { continue };
                    if (it.index as u32) == target_idx
                        && ((it.index != 413 && it.index != 412)
                            || it.effects[0].effect != EF_AMOUNT as u8
                            || it.effects[0].value == 1)
                    {
                        inv.cells[flat].color = COLOR_INV_SELECTED;
                        inv.avail_mask &= !(1u64 << flat);
                        self.need_refer[i].have_volume = 1;
                        let _ = self.bind_combine_slot(i, it, flat as i8);
                        break;
                    }
                }
            } else {
                let nd = soa.need_at(index);
                if nd.volume == 0 {
                    continue;
                }
                let mut m = inv.avail_mask;
                while m != 0 {
                    let flat = m.trailing_zeros() as usize;
                    m &= m - 1;
                    let Some(it) = inv.cells[flat].item else { continue };
                    if is_same_item_precomputed(&nd.grid_item, nd.grid_item_sanc, &it, 4) != 0 {
                        let mut matched_cell = false;
                        if (it.index == 413 || it.index == 412)
                            && nd.grid_item.effects[0].effect == EF_AMOUNT as u8
                            && it.effects[0].effect == EF_AMOUNT as u8
                            && nd.grid_item.effects[0].value == it.effects[0].value
                            && self.need_refer[i].have_volume < nd.volume
                        {
                            matched_cell = true;
                            self.need_refer[i].have_volume += 1;
                            let _ = self.bind_combine_slot(i, it, flat as i8);
                        }
                        if self.need_refer[i].have_volume < nd.volume
                            && (it.effects[0].effect != EF_AMOUNT as u8 || it.effects[0].value == 1)
                        {
                            matched_cell = true;
                            self.need_refer[i].have_volume += 1;
                            let _ = self.bind_combine_slot(i, it, flat as i8);
                        }
                        if matched_cell {
                            inv.cells[flat].color = COLOR_INV_SELECTED;
                            inv.avail_mask &= !(1u64 << flat);
                            if self.need_refer[i].have_volume >= nd.volume {
                                break;
                            }
                        }
                    }
                }
            }
        }
        self.set_text_list_soa(soa, item_list, messages);
    }
}
