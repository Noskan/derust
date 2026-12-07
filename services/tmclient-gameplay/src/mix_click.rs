//! Manual inventory click-to-ingredient slot binding (`CItemMix::ClickInvItem`).
//!
//! Collapses the 5 copy-pasted C++ blocks (`MrItemMix.cpp:582-899`) into a single
//! composable slot matcher with both scalar `AoS` and `SoA` entry points.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::EF_SANC;
//! use tmclient_common::item_soa::ItemTableSoA;
//! use tmclient_common::types::{BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING};
//! use tmclient_gameplay::mix_inventory::InventoryGrid;
//! use tmclient_gameplay::mix_session::MixSession;
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{MixNeedRule, MixResultRecipe, NeedItemRef};
//!
//! let mut recipes = vec![MixResultRecipe::default(); MAX_MIX_RESULT];
//! recipes[1].need_list[0] = NeedItemRef { access: 1, d_index: 2 };
//! let mut needs = vec![MixNeedRule::default(); MAX_MIX_NEED];
//! needs[2].volume = 1;
//! needs[2].list_index_arr = [800, 900, 0, 0, 0, 0];
//! needs[2].grid_item.effects[2] = BonusEffect { effect: EF_SANC as u8, value: 9 };
//!
//! let mix_soa = MixTableSoA::from_aos(&recipes, &needs);
//! let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! let item_soa = ItemTableSoA::from_aos(&items);
//! let msgs = vec![[0u8; 128]; MAX_STRING];
//!
//! let mut inv = InventoryGrid::new();
//! let mut sword = Item::empty();
//! sword.index = 850;
//! sword.effects[2] = BonusEffect { effect: EF_SANC as u8, value: 9 };
//! inv.set_cell(1, 2, 3, Some(sword));
//!
//! let mut mix = MixSession::new(1001);
//! mix.set_need_item_recipe_soa(1, false, &mix_soa);
//! mix.click_inv_item_soa(&mut inv, 1, 2, 3, &mix_soa, &item_soa, &items, &msgs);
//! assert_eq!(mix.need_refer[0].have_volume, 1);
//! assert_eq!(mix.combine_pkt.carry_pos[0], 15 + 10 + 3);
//! ```

use tmclient_common::effects::EF_AMOUNT;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry, MAX_MIX_NEED};

use crate::mix_inventory::InventoryGrid;
use crate::mix_predicates::{
    is_item_option_satisfaction_aos, is_item_option_satisfaction_soa, is_same_item, is_same_item_precomputed,
};
use crate::mix_session::MixSession;
use crate::mix_soa::MixTableSoA;
use crate::mix_types::{COLOR_INV_SELECTED, MIX_NEED_SLOTS, MixNeedRule, MixResultRecipe};

enum ClickMatch {
    Bind,
    AbortAll,
    Continue,
}

impl MixSession {
    /// Manually binds a clicked carry item `(page, y, x)` (`AoS` scalar path).
    #[allow(clippy::too_many_arguments)]
    pub fn click_inv_item_aos(
        &mut self,
        inv: &mut InventoryGrid,
        page: usize,
        y: usize,
        x: usize,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) {
        let Some(flat) = InventoryGrid::flat_index(page, y, x) else {
            return;
        };
        let Some(it) = inv.cells[flat].item else {
            return;
        };
        if self.result_index == -1 || inv.cells[flat].color == COLOR_INV_SELECTED {
            return;
        }
        let empty_need = MixNeedRule::default();

        for i in 0..MIX_NEED_SLOTS {
            let index = self.need_refer[i].d_index as i32;
            let nd = if index >= 0 && (index as usize) < needs.len().min(MAX_MIX_NEED) {
                &needs[index as usize]
            } else {
                &empty_need
            };
            let matched = self.eval_click_slot(i, index, &it, &nd.grid_item, None, &nd.list_index_arr, |idx, cand| {
                is_item_option_satisfaction_aos(idx, cand, needs, item_list) != 0
            });
            match matched {
                ClickMatch::Bind => {
                    self.commit_click_bind(inv, flat, i, it);
                    self.set_text_list_aos(recipes, needs, item_list, messages);
                    return;
                }
                ClickMatch::AbortAll => return,
                ClickMatch::Continue => {}
            }
        }
    }

    /// Manually binds a clicked carry item `(page, y, x)` (`SoA` accelerated path).
    #[allow(clippy::too_many_arguments)]
    pub fn click_inv_item_soa(
        &mut self,
        inv: &mut InventoryGrid,
        page: usize,
        y: usize,
        x: usize,
        soa: &MixTableSoA,
        item_soa: &ItemTableSoA,
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) {
        let Some(flat) = InventoryGrid::flat_index(page, y, x) else {
            return;
        };
        let Some(it) = inv.cells[flat].item else {
            return;
        };
        if self.result_index == -1 || inv.cells[flat].color == COLOR_INV_SELECTED {
            return;
        }

        for i in 0..MIX_NEED_SLOTS {
            let index = self.need_refer[i].d_index as i32;
            let nd = soa.need_at(index);
            let matched = self.eval_click_slot(
                i,
                index,
                &it,
                &nd.grid_item,
                Some(nd.grid_item_sanc),
                &nd.list_index_arr,
                |idx, cand| is_item_option_satisfaction_soa(idx, cand, soa, item_soa) != 0,
            );
            match matched {
                ClickMatch::Bind => {
                    self.commit_click_bind(inv, flat, i, it);
                    self.set_text_list_soa(soa, item_list, messages);
                    return;
                }
                ClickMatch::AbortAll => return,
                ClickMatch::Continue => {}
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn eval_click_slot<F>(
        &self,
        slot: usize,
        index: i32,
        it: &Item,
        grid_item: &Item,
        pre_sanc: Option<i32>,
        arr: &[u32; 6],
        satisfies_opt: F,
    ) -> ClickMatch
    where
        F: Fn(i32, &Item) -> bool,
    {
        let same = |deep: i16| match pre_sanc {
            Some(s) => is_same_item_precomputed(grid_item, s, it, deep) != 0,
            None => is_same_item(grid_item, it, deep) != 0,
        };
        let slot_empty = self.need_slot_items[slot].is_none();

        if self.need_refer[slot].item_list_refer != 0 {
            if grid_item.index > 0 && same(1) && slot_empty {
                return ClickMatch::Bind;
            }
        } else if grid_item.index != 0 {
            if grid_item.index > 0 && grid_item.index == it.index && same(4) && slot_empty {
                return ClickMatch::Bind;
            }
        } else if arr[0] != 0 {
            let u = (it.index as i32) as u32;
            let in_ranges =
                (u >= arr[0] && u <= arr[1]) || (u >= arr[2] && u <= arr[3]) || (u >= arr[4] && u <= arr[5]);
            if in_ranges {
                if same(1) && satisfies_opt(index, it) {
                    if index == 27
                        && it.index == 413
                        && ((it.effects[0].effect == EF_AMOUNT as u8 && it.effects[0].value != 10)
                            || it.effects[0].effect != EF_AMOUNT as u8)
                    {
                        return ClickMatch::AbortAll;
                    }
                    if slot_empty {
                        return ClickMatch::Bind;
                    }
                }
            } else if arr[1] == 0 && arr[0] == u && slot_empty && satisfies_opt(index, it) {
                return ClickMatch::Bind;
            }
        } else if same(1) && satisfies_opt(index, it) && slot_empty {
            return ClickMatch::Bind;
        }
        ClickMatch::Continue
    }

    fn commit_click_bind(&mut self, inv: &mut InventoryGrid, flat: usize, slot: usize, it: Item) {
        self.need_slot_items[slot] = Some(it);
        for ki in slot..MIX_NEED_SLOTS {
            if self.combine_pkt.items[ki].index == 0 {
                inv.cells[flat].color = COLOR_INV_SELECTED;
                inv.avail_mask &= !(1u64 << flat);
                self.combine_pkt.items[ki] = it;
                self.combine_pkt.carry_pos[ki] = flat as i8;
                break;
            }
        }
        self.need_refer[slot].have_volume = 1;
    }
}
