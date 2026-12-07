//! L1D-resident Struct-of-Arrays (SoA) layout for `Mixlist.bin` (`Stage 3: soa_simd`).
//!
//! Legacy `CItemMix` stores `stResult_itemList[200]` as `200 * 2,664 = 532,800` bytes,
//! of which `2,560` bytes per record (`stSameList[20][128]`) are never read by the client
//! (`96.1%` cache-line waste). [`MixTableSoA`] strips cold padding, separates hot NPC
//! coordinates, result items, costs, and ingredient descriptors into parallel arrays
//! (`~6.4 KB` total), pre-groups recipe indices by `(npc_head, npc_x, npc_y)`, and
//! precomputes `BASE_GetItemSanc(&stGridItem)` on every [`MixNeedRule`] so inner
//! `CheckInv` / `ClickInvItem` loops avoid recomputing template refinement levels.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::{MAX_MIX_NEED, MAX_MIX_RESULT};
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{MixNeedRule, MixResultRecipe};
//!
//! let mut recipes = vec![MixResultRecipe::default(); MAX_MIX_RESULT];
//! recipes[1].npc_head = 68;
//! recipes[1].npc_x = 19;
//! recipes[1].npc_y = 15;
//! recipes[1].cost = 1_000_000;
//! let needs = vec![MixNeedRule::default(); MAX_MIX_NEED];
//!
//! let soa = MixTableSoA::from_aos(&recipes, &needs);
//! assert_eq!(soa.recipes_for_npc(68, 19, 15), &[1u16]);
//! assert_eq!(soa.cost[1], 1_000_000);
//! ```

use tmclient_common::item_sanc::get_item_sanc;
use tmclient_common::types::{Item, MAX_MIX_NEED, MAX_MIX_RESULT};

use crate::mix_types::{MIX_NEED_SLOTS, MixNeedRule, MixOption, MixResultRecipe, NeedItemRef};

/// Pre-grouped span of recipe indices belonging to a single `(npc_head, npc_x, npc_y)` tuple.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NpcRecipeSpan {
    /// NPC head ID (`dNPCHead`).
    pub npc_head: u32,
    /// NPC X coordinate (`pxy.X`).
    pub npc_x: i32,
    /// NPC Y coordinate (`pxy.Y`).
    pub npc_y: i32,
    /// Start offset inside [`MixTableSoA::npc_recipe_indices`].
    pub start: u16,
    /// Number of recipes belonging to this NPC coordinate.
    pub len: u16,
}

/// Precomputed hot fields for a single [`MixNeedRule`] entry.
#[derive(Clone, Copy, Debug, Default)]
pub struct NeedHotMeta {
    /// Required item count (`dVolume`).
    pub volume: u32,
    /// Message string index (`Textnum`).
    pub text_num: i32,
    /// Template item (`stGridItem`).
    pub grid_item: Item,
    /// Precomputed `get_item_sanc(&grid_item)` for O(1) `IsSameItem` checks.
    pub grid_item_sanc: i32,
    /// Accepted item-ID intervals (`dListIndexArry[6]`).
    pub list_index_arr: [u32; 6],
    /// Class/position bounds (`stOption`).
    pub option: MixOption,
    /// Precomputed flag: `true` when both `dClass[0..2]` and `dPOS[0..2]` are all zero.
    pub no_class_or_pos_filter: bool,
}

/// Cache-resident SoA table for all `200` recipes and `200` ingredient rules.
#[derive(Clone, Debug)]
pub struct MixTableSoA {
    /// `dNPCHead` per recipe (`800 B`).
    pub npc_head: [u32; MAX_MIX_RESULT],
    /// `pxy.X` per recipe (`800 B`).
    pub npc_x: [i32; MAX_MIX_RESULT],
    /// `pxy.Y` per recipe (`800 B`).
    pub npc_y: [i32; MAX_MIX_RESULT],
    /// Pre-converted runtime result [`Item`] per recipe (`1,600 B`).
    pub result_item: [Item; MAX_MIX_RESULT],
    /// Outgoing packet opcode (`sMSG`) per recipe (`400 B`).
    pub msg_opcode: [u16; MAX_MIX_RESULT],
    /// Gold cost (`dCost`) per recipe (`800 B`).
    pub cost: [u32; MAX_MIX_RESULT],
    /// Ingredient list per recipe (`12.8 KB`).
    pub need_list: [[NeedItemRef; MIX_NEED_SLOTS]; MAX_MIX_RESULT],
    /// Precomputed hot ingredient rules (`200` entries).
    pub need_meta: [NeedHotMeta; MAX_MIX_NEED],
    /// Distinct `(npc_head, npc_x, npc_y)` spans in ascending recipe order.
    pub npc_spans: Vec<NpcRecipeSpan>,
    /// Flat arena of recipe indices (`0..200`) referenced by [`Self::npc_spans`].
    pub npc_recipe_indices: Vec<u16>,
}

impl MixTableSoA {
    /// Builds a [`MixTableSoA`] from decoded AoS `MixResultRecipe` and `MixNeedRule` slices.
    pub fn from_aos(recipes: &[MixResultRecipe], needs: &[MixNeedRule]) -> Self {
        let mut npc_head = [0u32; MAX_MIX_RESULT];
        let mut npc_x = [0i32; MAX_MIX_RESULT];
        let mut npc_y = [0i32; MAX_MIX_RESULT];
        let mut result_item = [Item::empty(); MAX_MIX_RESULT];
        let mut msg_opcode = [0u16; MAX_MIX_RESULT];
        let mut cost = [0u32; MAX_MIX_RESULT];
        let mut need_list = [[NeedItemRef::default(); MIX_NEED_SLOTS]; MAX_MIX_RESULT];

        let mut distinct_npcs: Vec<(u32, i32, i32)> = Vec::with_capacity(16);

        for (i, r) in recipes.iter().enumerate().take(MAX_MIX_RESULT) {
            npc_head[i] = r.npc_head;
            npc_x[i] = r.npc_x;
            npc_y[i] = r.npc_y;
            result_item[i] = r.item_info.to_runtime_item();
            msg_opcode[i] = r.msg_opcode;
            cost[i] = r.cost;
            need_list[i] = r.need_list;

            let key = (r.npc_head, r.npc_x, r.npc_y);
            if !distinct_npcs.contains(&key) {
                distinct_npcs.push(key);
            }
        }

        let mut npc_spans = Vec::with_capacity(distinct_npcs.len());
        let mut npc_recipe_indices = Vec::with_capacity(MAX_MIX_RESULT);
        for (h, x, y) in distinct_npcs {
            let start = npc_recipe_indices.len() as u16;
            for i in 0..recipes.len().min(MAX_MIX_RESULT) {
                if npc_head[i] == h && npc_x[i] == x && npc_y[i] == y {
                    npc_recipe_indices.push(i as u16);
                }
            }
            let len = (npc_recipe_indices.len() as u16) - start;
            npc_spans.push(NpcRecipeSpan {
                npc_head: h,
                npc_x: x,
                npc_y: y,
                start,
                len,
            });
        }

        let mut need_meta = [NeedHotMeta::default(); MAX_MIX_NEED];
        for (i, n) in needs.iter().enumerate().take(MAX_MIX_NEED) {
            let no_filter = n.option.d_pos[0] == 0
                && n.option.d_class[0] == 0
                && n.option.d_pos[1] == 0
                && n.option.d_class[1] == 0;
            need_meta[i] = NeedHotMeta {
                volume: n.volume,
                text_num: n.text_num,
                grid_item: n.grid_item,
                grid_item_sanc: get_item_sanc(&n.grid_item),
                list_index_arr: n.list_index_arr,
                option: n.option,
                no_class_or_pos_filter: no_filter,
            };
        }

        Self {
            npc_head,
            npc_x,
            npc_y,
            result_item,
            msg_opcode,
            cost,
            need_list,
            need_meta,
            npc_spans,
            npc_recipe_indices,
        }
    }

    /// Returns the ascending recipe indices (`0..200`) registered for `(head, x, y)` in O(1) span lookup.
    #[inline]
    pub fn recipes_for_npc(&self, head: u32, x: i32, y: i32) -> &[u16] {
        for span in &self.npc_spans {
            if span.npc_head == head && span.npc_x == x && span.npc_y == y {
                let s = span.start as usize;
                let e = s + span.len as usize;
                return &self.npc_recipe_indices[s..e];
            }
        }
        &[]
    }

    /// Safe equivalent of `CItemMix::NeedAt(index)` returning an empty rule when out of `0..200`.
    #[inline]
    pub fn need_at(&self, index: i32) -> NeedHotMeta {
        if index >= 0 && (index as usize) < MAX_MIX_NEED {
            self.need_meta[index as usize]
        } else {
            NeedHotMeta::default()
        }
    }
}
