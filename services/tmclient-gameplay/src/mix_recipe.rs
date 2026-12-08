//! Recipe discovery (`ResultItemListSet`) and ingredient slot population (`SelectResult`,
//! `Set_NeedItemList`, `Set_NeedItemRecipe`) on [`MixSession`].
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING};
//! use tmclient_gameplay::mix_session::MixSession;
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{MixNeedRule, MixResultRecipe, NeedItemRef};
//!
//! let mut recipes = vec![MixResultRecipe::default(); MAX_MIX_RESULT];
//! recipes[5].npc_head = 68;
//! recipes[5].npc_x = 19;
//! recipes[5].npc_y = 15;
//! recipes[5].item_info.index = 697;
//! recipes[5].need_list[0] = NeedItemRef { access: 0, d_index: 413 };
//! let needs = vec![MixNeedRule::default(); MAX_MIX_NEED];
//! let mix_soa = MixTableSoA::from_aos(&recipes, &needs);
//! let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! let msgs = vec![[0u8; 128]; MAX_STRING];
//!
//! let mut session = MixSession::new(1001);
//! session.result_item_list_set_soa(68, 19, 15, false, &mix_soa);
//! assert_eq!(session.result_slot_recipe[0], 5);
//! session.select_result_soa(Some(0), 0, false, &mix_soa);
//! assert_eq!(session.result_index, 5);
//! session.set_text_list_soa(&mix_soa, &items, &msgs);
//! assert_eq!(session.vol_slice(0), b" 0 / 1");
//! ```

use tmclient_common::types::{Item, MAX_MIX_NEED, MAX_MIX_RESULT};

pub use crate::mix_session::{MixSession, MixTextRow};
use crate::mix_soa::MixTableSoA;
use crate::mix_types::{CombinePacket, MIX_RESULT_SLOTS, MixNeedRule, MixResultRecipe};

impl MixSession {
    /// Populates result slots using scalar AoS `MixResultRecipe` scan (`safe_rust`).
    pub fn result_item_list_set_aos(
        &mut self,
        head: u32,
        x: i32,
        y: i32,
        has_skill_87: bool,
        recipes: &[MixResultRecipe],
    ) {
        self.npc_head = head;
        self.npc_x = x as u32;
        self.npc_y = y as u32;
        self.clear_grid_list();
        self.result_index_list = [0; MIX_RESULT_SLOTS];
        self.result_slot_recipe = [0; MIX_RESULT_SLOTS];

        let mut count = 0usize;
        for (i, r) in recipes.iter().enumerate().take(MAX_MIX_RESULT) {
            if count >= MIX_RESULT_SLOTS {
                break;
            }
            if r.npc_head == head && r.npc_x == x && r.npc_y == y && (head != 0 || i < 39 || has_skill_87) {
                self.result_index_list[count] = i as u32;
                count += 1;
            }
        }

        let mut slot = 0usize;
        let indices = self.result_index_list;
        for rec_u32 in indices {
            let rec_idx = rec_u32 as usize;
            if rec_idx != 0 && rec_idx < recipes.len() {
                self.result_slot_recipe[slot] = rec_idx as u32;
                self.result_slot_items[slot] = Some(recipes[rec_idx].item_info.to_runtime_item());
                slot += 1;
            }
        }
        self.combine_pkt = CombinePacket::new(0);
    }

    /// Populates result slots using O(1) NPC span lookup in [`MixTableSoA`] (`soa_simd`).
    pub fn result_item_list_set_soa(&mut self, head: u32, x: i32, y: i32, has_skill_87: bool, soa: &MixTableSoA) {
        self.npc_head = head;
        self.npc_x = x as u32;
        self.npc_y = y as u32;
        self.clear_grid_list();
        self.result_index_list = [0; MIX_RESULT_SLOTS];
        self.result_slot_recipe = [0; MIX_RESULT_SLOTS];

        let mut count = 0usize;
        for &rec_u16 in soa.recipes_for_npc(head, x, y) {
            if count >= MIX_RESULT_SLOTS {
                break;
            }
            let i = rec_u16 as usize;
            if head != 0 || i < 39 || has_skill_87 {
                self.result_index_list[count] = i as u32;
                count += 1;
            }
        }

        let mut slot = 0usize;
        let indices = self.result_index_list;
        for rec_u32 in indices {
            let rec_idx = rec_u32 as usize;
            if rec_idx != 0 && rec_idx < MAX_MIX_RESULT {
                self.result_slot_recipe[slot] = rec_idx as u32;
                self.result_slot_items[slot] = Some(soa.result_item[rec_idx]);
                slot += 1;
            }
        }
        self.combine_pkt = CombinePacket::new(0);
    }

    /// Selects a recipe by result slot or falls back to item index (`AoS`).
    pub fn select_result_aos(
        &mut self,
        slot_index: Option<usize>,
        item_index: i32,
        has_skill_87: bool,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
    ) {
        if let Some(k) = slot_index
            && k < MIX_RESULT_SLOTS
            && self.result_slot_recipe[k] != 0
        {
            self.set_need_item_recipe_aos(self.result_slot_recipe[k] as i32, has_skill_87, recipes, needs);
            return;
        }
        self.set_need_item_list_aos(item_index, has_skill_87, recipes, needs);
    }

    /// Selects a recipe by result slot or falls back to item index (`SoA`).
    pub fn select_result_soa(
        &mut self,
        slot_index: Option<usize>,
        item_index: i32,
        has_skill_87: bool,
        soa: &MixTableSoA,
    ) {
        if let Some(k) = slot_index
            && k < MIX_RESULT_SLOTS
            && self.result_slot_recipe[k] != 0
        {
            self.set_need_item_recipe_soa(self.result_slot_recipe[k] as i32, has_skill_87, soa);
            return;
        }
        self.set_need_item_list_soa(item_index, has_skill_87, soa);
    }

    /// Finds the first recipe at the active NPC producing `item_index` (`AoS`).
    pub fn set_need_item_list_aos(
        &mut self,
        item_index: i32,
        has_skill_87: bool,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
    ) {
        if (0..=13000).contains(&item_index) {
            let nx = self.npc_x as i32;
            let ny = self.npc_y as i32;
            for (i, r) in recipes.iter().enumerate().take(MAX_MIX_RESULT) {
                if r.npc_head == self.npc_head
                    && r.npc_x == nx
                    && r.npc_y == ny
                    && (r.item_info.index as i32) == item_index
                {
                    self.set_need_item_recipe_aos(i as i32, has_skill_87, recipes, needs);
                    return;
                }
            }
        }
        self.clear_need_grid_list();
    }

    /// Finds the first recipe at the active NPC producing `item_index` (`SoA`).
    pub fn set_need_item_list_soa(&mut self, item_index: i32, has_skill_87: bool, soa: &MixTableSoA) {
        if (0..=13000).contains(&item_index) {
            for &rec_u16 in soa.recipes_for_npc(self.npc_head, self.npc_x as i32, self.npc_y as i32) {
                let i = rec_u16 as usize;
                if (soa.result_item[i].index as i32) == item_index {
                    self.set_need_item_recipe_soa(i as i32, has_skill_87, soa);
                    return;
                }
            }
        }
        self.clear_need_grid_list();
    }

    /// Populates ingredient slots for recipe `rec_idx` (`AoS`).
    pub fn set_need_item_recipe_aos(
        &mut self,
        rec_idx: i32,
        has_skill_87: bool,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
    ) {
        self.clear_need_grid_list();
        if rec_idx <= 0 || (rec_idx as usize) >= recipes.len().min(MAX_MIX_RESULT) {
            return;
        }
        self.result_index = rec_idx as i16;
        let need_list = recipes[rec_idx as usize].need_list;

        for (j, entry) in need_list.iter().enumerate() {
            let index = entry.d_index;
            if index <= 0 || index >= 13000 {
                return;
            }
            self.need_refer[j].d_index = index as u32;
            if entry.access != 0 {
                if entry.access == 2 {
                    self.result_item_list_set_aos(index as u32, 0, 0, has_skill_87, recipes);
                } else if index < MAX_MIX_NEED as i32 && needs[index as usize].grid_item.index > 0 {
                    self.need_refer[j].item_list_refer = 0;
                    self.need_slot_items[j] = Some(needs[index as usize].grid_item);
                }
            } else {
                self.need_refer[j].item_list_refer = 1;
                let mut it = Item::empty();
                it.index = index as i16;
                self.need_slot_items[j] = Some(it);
            }
        }
    }

    /// Populates ingredient slots for recipe `rec_idx` (`SoA`).
    pub fn set_need_item_recipe_soa(&mut self, rec_idx: i32, has_skill_87: bool, soa: &MixTableSoA) {
        self.clear_need_grid_list();
        if rec_idx <= 0 || (rec_idx as usize) >= MAX_MIX_RESULT {
            return;
        }
        self.result_index = rec_idx as i16;
        let need_list = soa.need_list[rec_idx as usize];

        for (j, entry) in need_list.iter().enumerate() {
            let index = entry.d_index;
            if index <= 0 || index >= 13000 {
                return;
            }
            self.need_refer[j].d_index = index as u32;
            if entry.access != 0 {
                if entry.access == 2 {
                    self.result_item_list_set_soa(index as u32, 0, 0, has_skill_87, soa);
                } else {
                    let nd = soa.need_at(index);
                    if nd.grid_item.index > 0 {
                        self.need_refer[j].item_list_refer = 0;
                        self.need_slot_items[j] = Some(nd.grid_item);
                    }
                }
            } else {
                self.need_refer[j].item_list_refer = 1;
                let mut it = Item::empty();
                it.index = index as i16;
                self.need_slot_items[j] = Some(it);
            }
        }
    }
}
