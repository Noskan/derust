//! Combination validation (`DoCombine`), NPC `HardCode` rules (`54, 55, 56, 67`),
//! and 84-byte `MSG_CombineItem` serialization (`MrItemMix.cpp:901-952, 1220-1524`).
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING};
//! use tmclient_common::item_soa::ItemTableSoA;
//! use tmclient_gameplay::mix_inventory::InventoryGrid;
//! use tmclient_gameplay::mix_recipe::MixSession;
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{MixNeedRule, MixResultRecipe, NeedItemRef};
//!
//! let mut recipes = vec![MixResultRecipe::default(); MAX_MIX_RESULT];
//! recipes[1].npc_head = 68;
//! recipes[1].npc_x = 19;
//! recipes[1].npc_y = 15;
//! recipes[1].msg_opcode = 723;
//! recipes[1].cost = 1000;
//! recipes[1].need_list[0] = NeedItemRef { access: 0, d_index: 413 };
//! let needs = vec![MixNeedRule::default(); MAX_MIX_NEED];
//! let mix_soa = MixTableSoA::from_aos(&recipes, &needs);
//! let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! let item_soa = ItemTableSoA::from_aos(&items);
//! let msgs = vec![[0u8; 128]; MAX_STRING];
//!
//! let mut inv = InventoryGrid::new();
//! let mut ori = Item::empty();
//! ori.index = 413;
//! inv.set_cell(0, 0, 0, Some(ori));
//!
//! let mut mix = MixSession::new(1001);
//! mix.set_need_item_recipe_soa(1, false, &mix_soa);
//! mix.check_inv_soa(&mut inv, &mix_soa, &items, &msgs);
//! let pkt = mix.do_combine_soa(&inv, 5000, &mix_soa, &item_soa, &items, &msgs);
//! assert!(pkt.is_some());
//! assert_eq!(mix.combine_pkt.msg_type, 723);
//! ```

use tmclient_common::effects::{EF_CLASS, EF_TRANS};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_sanc::get_item_sanc;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING};

use crate::mix_inventory::InventoryGrid;
use crate::mix_predicates::is_celestial_mix_stone;
use crate::mix_session::{MixSession, copy_cstr_bytes};
use crate::mix_soa::MixTableSoA;
use crate::mix_types::{MIX_NEED_SLOTS, MSG_COMBINE_ITEM_BYTES, MixNeedRule, MixResultRecipe};

#[inline]
fn cstr_slice(buf: &[u8]) -> &[u8] {
    let nul = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    &buf[..nul]
}

#[inline]
fn matches_npc67_armor_pair(s1: i16, s2: i16) -> bool {
    match s1 {
        1901 => (2491..=2494).contains(&s2),
        1902 => (2551..=2554).contains(&s2),
        1903 => (2611..=2614).contains(&s2),
        1904 => (2671..=2674).contains(&s2),
        1905 => (2731..=2734).contains(&s2),
        1906 => (2791..=2794).contains(&s2),
        1907 => (2859..=2862).contains(&s2),
        1908 => (2863..=2866).contains(&s2),
        1909 => (2895..=2898).contains(&s2),
        1910 => (2935..=2938).contains(&s2),
        1234 => s2 == 1221,
        1235 => s2 == 1222,
        1236 => s2 == 1223,
        1237 => s2 == 1224,
        1369 => s2 == 1356,
        1370 => s2 == 1357,
        1371 => s2 == 1358,
        1372 => s2 == 1359,
        1519 => s2 == 1506,
        1520 => s2 == 1507,
        1521 => s2 == 1508,
        1522 => s2 == 1509,
        1669 => s2 == 1656,
        1670 => s2 == 1657,
        1671 => s2 == 1658,
        1672 => s2 == 1659,
        1714 => s2 == 1711,
        _ => false,
    }
}

#[inline]
fn matches_npc67_catalyst(s1: i16, s3: i16) -> bool {
    if ((1901..=1910).contains(&s1) || s1 == 1714) && s3 == 772 {
        true
    } else {
        ((1234..=1237).contains(&s1)
            || (1369..=1372).contains(&s1)
            || (1519..=1522).contains(&s1)
            || (1669..=1672).contains(&s1))
            && s3 == 542
    }
}

impl MixSession {
    fn show_message(&mut self, msg_idx: usize, messages: &[[u8; 128]]) {
        if msg_idx < messages.len().min(MAX_STRING) {
            self.msg_len = copy_cstr_bytes(&messages[msg_idx], &mut self.msg_buf);
        } else {
            self.msg_len = 0;
        }
        self.msg_time = 2000;
        self.msg_visible = 1;
    }

    /// Validates ingredients, gold, and NPC rules (`AoS` path), returning the 84-byte
    /// `MSG_CombineItem` payload when ready to send.
    pub fn do_combine_aos(
        &mut self,
        inv: &InventoryGrid,
        coin: i32,
        recipes: &[MixResultRecipe],
        needs: &[MixNeedRule],
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) -> Option<[u8; MSG_COMBINE_ITEM_BYTES]> {
        let idx0 = self.need_refer[0].d_index as i32;
        let vol0 = if idx0 >= 0 && (idx0 as usize) < needs.len().min(MAX_MIX_NEED) {
            needs[idx0 as usize].volume
        } else {
            0
        };
        let (cost, msg_opcode) =
            if self.result_index >= 0 && (self.result_index as usize) < recipes.len().min(MAX_MIX_RESULT) {
                let r = &recipes[self.result_index as usize];
                (r.cost, r.msg_opcode)
            } else {
                (0, 0)
            };

        self.do_combine_common(
            inv,
            coin,
            vol0,
            cost,
            msg_opcode,
            item_list,
            messages,
            |it, ty| get_item_ability(item_list, it, ty),
            |idx| {
                if idx >= 0 && (idx as usize) < item_list.len().min(MAX_ITEMLIST) {
                    let e = &item_list[idx as usize];
                    (e.unique, e.pos)
                } else {
                    (0, 0)
                }
            },
        )
    }

    /// Validates ingredients, gold, and NPC rules (`SoA` path), returning the 84-byte
    /// `MSG_CombineItem` payload when ready to send.
    pub fn do_combine_soa(
        &mut self,
        inv: &InventoryGrid,
        coin: i32,
        mix_soa: &MixTableSoA,
        item_soa: &ItemTableSoA,
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
    ) -> Option<[u8; MSG_COMBINE_ITEM_BYTES]> {
        let vol0 = mix_soa.need_at(self.need_refer[0].d_index as i32).volume;
        let (cost, msg_opcode) = if self.result_index >= 0 && (self.result_index as usize) < MAX_MIX_RESULT {
            let r = self.result_index as usize;
            (mix_soa.cost[r], mix_soa.msg_opcode[r])
        } else {
            (0, 0)
        };

        self.do_combine_common(
            inv,
            coin,
            vol0,
            cost,
            msg_opcode,
            item_list,
            messages,
            |it, ty| item_soa.get_item_ability(it, ty),
            |idx| {
                if idx >= 0 && (idx as usize) < item_soa.meta.len().min(MAX_ITEMLIST) {
                    let m = &item_soa.meta[idx as usize];
                    (m.unique, m.pos)
                } else {
                    (0, 0)
                }
            },
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn do_combine_common<FAbil, FMeta>(
        &mut self,
        inv: &InventoryGrid,
        coin: i32,
        vol0: u32,
        cost: u32,
        msg_opcode: u16,
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
        abil_fn: FAbil,
        meta_fn: FMeta,
    ) -> Option<[u8; MSG_COMBINE_ITEM_BYTES]>
    where
        FAbil: Fn(&Item, i8) -> i32,
        FMeta: Fn(i16) -> (i16, i16),
    {
        let mut count = 0usize;
        for i in 0..MIX_NEED_SLOTS {
            if self.need_refer[i].d_index != 0 {
                count += 1;
            }
        }

        if count == 0 {
            self.show_message(412, messages);
            return None;
        }
        if count == 1 && self.need_refer[0].have_volume < vol0 {
            self.show_message(413, messages);
            return None;
        }
        for i in 0..count {
            if self.combine_pkt.carry_pos[i] < 0 && self.npc_head != 54 {
                self.show_message(412, messages);
                return None;
            }
        }
        if cost > (coin as u32) {
            self.show_message(414, messages);
            return None;
        }
        if !self.hard_code(inv, item_list, messages, abil_fn, meta_fn) {
            return None;
        }

        self.combine_pkt.msg_type = msg_opcode;
        Some(self.combine_pkt.to_le_bytes())
    }

    fn hard_code<FAbil, FMeta>(
        &mut self,
        inv: &InventoryGrid,
        item_list: &[ItemListEntry],
        messages: &[[u8; 128]],
        abil_fn: FAbil,
        meta_fn: FMeta,
    ) -> bool
    where
        FAbil: Fn(&Item, i8) -> i32,
        FMeta: Fn(i16) -> (i16, i16),
    {
        let pos = self.combine_pkt.carry_pos;
        if self.npc_head == 54 && self.npc_x == 19 && self.npc_y == 13 {
            if let Some(it1) = inv.item_at_carry_pos(pos[0])
                && is_celestial_mix_stone(it1.index)
            {
                self.show_message(274, messages);
                return false;
            }
            if inv.item_at_carry_pos(pos[1]).is_none() {
                self.show_message(274, messages);
                return false;
            }
        } else if self.npc_head == 55 {
            for i in 0..2 {
                let lookup_pos = if self.legacy_npc55_coord_bug && i == 1 && pos[1] >= 0 && pos[0] >= 0 {
                    (pos[1] / 15) * 15 + (pos[0] % 15)
                } else {
                    pos[i]
                };
                if let Some(it) = inv.item_at_carry_pos(lookup_pos) {
                    if is_celestial_mix_stone(it.index) {
                        self.show_message(274, messages);
                        return false;
                    }
                    if abil_fn(&it, EF_TRANS) == 3 {
                        self.show_message(359, messages);
                        return false;
                    }
                }
            }
            let (Some(it1), Some(it2)) = (inv.item_at_carry_pos(pos[0]), inv.item_at_carry_pos(pos[1])) else {
                self.show_message(274, messages);
                return false;
            };
            let n1 = item_list
                .get(it1.index.max(0) as usize)
                .map(|e| cstr_slice(&e.name))
                .unwrap_or(b"");
            let n2 = item_list
                .get(it2.index.max(0) as usize)
                .map(|e| cstr_slice(&e.name))
                .unwrap_or(b"");
            if n1 != n2 {
                self.show_message(262, messages);
                return false;
            }
        } else if self.npc_head == 56 {
            let (Some(it1), Some(it2)) = (inv.item_at_carry_pos(pos[0]), inv.item_at_carry_pos(pos[1])) else {
                self.show_message(274, messages);
                return false;
            };
            let (u1, p1) = meta_fn(it1.index);
            let grade1 = (u1 as i32) % 10;
            let look1 = abil_fn(&it1, EF_CLASS);
            if grade1 != 9 {
                self.show_message(273, messages);
                return false;
            }
            if (p1 & 63) == 0 {
                self.show_message(276, messages);
                return false;
            }
            let (u2, p2) = meta_fn(it2.index);
            let grade2 = (u2 as i32) % 10;
            let look2 = abil_fn(&it2, EF_CLASS);
            let mut ok = u2 != 0
                && !(look2 == 1 && grade2 <= 6 && grade2 != 0)
                && !(look2 != 1 && grade2 <= 5 && grade2 != 0)
                && grade2 != 9;
            if !ok {
                self.show_message(275, messages);
                return false;
            }
            if look1 != look2 || p1 != p2 {
                ok = false;
            }
            if !ok {
                self.show_message(276, messages);
                return false;
            }
        } else if self.npc_head == 67 && self.npc_x == 25 && self.npc_y == 13 {
            let Some(it1) = inv.item_at_carry_pos(pos[0]) else {
                self.show_message(274, messages);
                return false;
            };
            let sanc1 = get_item_sanc(&it1);
            let is_stone = is_celestial_mix_stone(it1.index);
            let allowed_non_stone = matches!(it1.index, 413 | 421 | 3448 | 4043 | 4127 | 5110..=5133);
            if !allowed_non_stone && (!is_stone || sanc1 != 9) {
                self.show_message(274, messages);
                return false;
            }
            if is_stone {
                let Some(it2) = inv.item_at_carry_pos(pos[1]) else {
                    self.show_message(274, messages);
                    return false;
                };
                if get_item_sanc(&it2) < 15 || !matches_npc67_armor_pair(it1.index, it2.index) {
                    self.show_message(274, messages);
                    return false;
                }
                let Some(it3) = inv.item_at_carry_pos(pos[2]) else {
                    self.show_message(274, messages);
                    return false;
                };
                if !matches_npc67_catalyst(it1.index, it3.index) {
                    self.show_message(274, messages);
                    return false;
                }
            }
        }
        true
    }
}
