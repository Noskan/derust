//! `CombineSoA`: L1 item-meta LUT (`52 KB`), 60-bit carry/catalyst bitmasks, & binary celestial level search.

use dbsrv_core::protocol::types::Item;

use crate::combine::{
    match_combine, match_combine_agatha, match_combine_ailyn, match_combine_odin, match_combine_tiny,
};
use crate::items::ability::{get_item_ability, get_static_item_ability};
use crate::items::sanc::get_item_sanc;
use crate::items::stack::get_item_amount;
use crate::loaders::settings::CompRateConfig;
use crate::tables::effects::{EF_DAMAGE, EF_ITEMLEVEL, EF_ITEMTYPE, EF_MOBTYPE, EF_POS};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};
use crate::tables::world_tables::NEXT_LEVEL_CELESTIAL;
use crate::tables::{MAX_CARRY, MAX_CLEVEL, MAX_COMBINE, MAX_ITEMLIST, MAX_USER, REF_10, REF_15};

/// Compact `8 B` static item attribute record for L1-cached combine recipe checks (`0..MAX_ITEMLIST`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CombineItemMeta {
    pub unique: i16,
    pub extra: i16,
    pub pos: i16,
    pub mob_type: i16,
    pub item_level: i16,
    pub item_type: i16,
    pub static_damage: i16,
    pub grade: u8,
}

/// Bitset & L1-LUT accelerator for Slice 17 combine handlers.
#[derive(Debug, Clone)]
pub struct CombineSoA {
    /// Bit `i == 1` iff `Carry[i].index == 0` (`i in 0..60`).
    pub carry_empty_mask: Vec<u64>,
    /// Bit `i == 1` iff `Carry[i].index == 1774` (`Wise Man's Stone`, `i in 0..60`).
    pub extracao_catalyst_mask: Vec<u64>,
    /// Optional L1 item metadata LUT over `0..MAX_ITEMLIST`.
    pub ability_lut: Option<Box<[CombineItemMeta; MAX_ITEMLIST]>>,
}

impl CombineSoA {
    /// Allocates empty-carry and Extracao catalyst bitmasks for `user_cap` users (clamped to `MAX_USER`).
    #[must_use]
    pub fn with_capacity(user_cap: usize) -> Self {
        let cap = user_cap.min(MAX_USER);
        Self {
            carry_empty_mask: vec![!0u64; cap],
            extracao_catalyst_mask: vec![0u64; cap],
            ability_lut: None,
        }
    }

    /// Precomputes static item metadata over `0..MAX_ITEMLIST` once at startup.
    pub fn init_ability_lut(&mut self, list: &ItemList) {
        let mut lut = vec![CombineItemMeta::default(); MAX_ITEMLIST].into_boxed_slice();
        for (id, dst) in lut.iter_mut().enumerate() {
            let Some(e) = list.get(id as i32) else {
                continue;
            };
            let base = Item {
                index: id as i16,
                effects: Item::empty().effects,
            };
            *dst = CombineItemMeta {
                unique: e.unique,
                extra: e.extra,
                pos: e.pos,
                mob_type: get_item_ability(&base, EF_MOBTYPE, list) as i16,
                item_level: get_item_ability(&base, EF_ITEMLEVEL, list) as i16,
                item_type: get_item_ability(&base, EF_ITEMTYPE, list) as i16,
                static_damage: get_static_item_ability(&base, EF_DAMAGE, list) as i16,
                grade: e.grade as u8,
            };
        }
        self.ability_lut = Some(lut.try_into().expect("MAX_ITEMLIST length"));
    }

    /// Recomputes `carry_empty_mask[conn]` and `extracao_catalyst_mask[conn]` from `Carry[0..60]`.
    #[inline]
    pub fn sync_carry_masks(&mut self, conn: usize, carry: &[Item; MAX_CARRY]) {
        if conn >= self.carry_empty_mask.len() {
            return;
        }
        let mut empty = 0u64;
        let mut cat = 0u64;
        for (i, it) in carry.iter().take(MAX_CARRY - 4).enumerate() {
            if it.index == 0 {
                empty |= 1u64 << i;
            } else if it.index == 1774 {
                cat |= 1u64 << i;
            }
        }
        self.carry_empty_mask[conn] = empty;
        self.extracao_catalyst_mask[conn] = cat;
    }

    /// Updates `Carry[slot]` occupancy & catalyst bits in `O(1)`.
    #[inline]
    pub fn update_carry_slot(&mut self, conn: usize, slot: usize, idx: i16) {
        if conn < self.carry_empty_mask.len() && slot < MAX_CARRY - 4 {
            let bit = 1u64 << slot;
            if idx == 0 {
                self.carry_empty_mask[conn] |= bit;
            } else {
                self.carry_empty_mask[conn] &= !bit;
            }
            if idx == 1774 {
                self.extracao_catalyst_mask[conn] |= bit;
            } else {
                self.extracao_catalyst_mask[conn] &= !bit;
            }
        }
    }

    #[inline]
    fn usable_bag_mask(carry: &[Item; MAX_CARRY]) -> u64 {
        let mut allowed = (1u64 << 30) - 1;
        if carry[60].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 30;
        }
        if carry[61].index == 3467 {
            allowed |= ((1u64 << 15) - 1) << 45;
        }
        allowed
    }

    /// Returns first usable empty slot in `0..60`, or `60` when full, matching `BASE_NextCarry` in `O(1)`.
    #[must_use]
    #[inline]
    pub fn first_free_carry_usable(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> usize {
        let raw = self.carry_empty_mask.get(conn).copied().unwrap_or(0);
        let m = raw & Self::usable_bag_mask(carry);
        if m == 0 { 60 } else { m.trailing_zeros() as usize }
    }

    /// Returns first usable `1774` catalyst slot in `0..60`, or `60` if absent, matching `BASE_NextCarry` in `O(1)`.
    #[must_use]
    #[inline]
    pub fn first_catalyst_usable(&self, conn: usize, carry: &[Item; MAX_CARRY]) -> usize {
        let raw = self.extracao_catalyst_mask.get(conn).copied().unwrap_or(0);
        let m = raw & Self::usable_bag_mask(carry);
        if m == 0 { 60 } else { m.trailing_zeros() as usize }
    }

    #[inline]
    fn no_instance_overrides(item: &Item) -> bool {
        !item
            .effects
            .iter()
            .any(|e| matches!(e.effect, EF_MOBTYPE | EF_ITEMLEVEL | EF_ITEMTYPE | EF_POS))
    }

    /// Fast L1-LUT static damage query matching `BASE_GetStaticItemAbility(item, EF_DAMAGE)`.
    #[must_use]
    #[inline]
    pub fn get_static_damage_fast(&self, item: &Item, list: &ItemList) -> i32 {
        if let Some(lut) = &self.ability_lut
            && !item.effects.iter().any(|e| e.effect == EF_DAMAGE)
            && (0..MAX_ITEMLIST as i32).contains(&i32::from(item.index))
        {
            return i32::from(lut[item.index as usize].static_damage);
        }
        get_static_item_ability(item, EF_DAMAGE, list)
    }

    #[inline]
    fn meta_of(&self, item: &Item) -> Option<CombineItemMeta> {
        let lut = self.ability_lut.as_ref()?;
        if !Self::no_instance_overrides(item) || !(0..MAX_ITEMLIST as i32).contains(&i32::from(item.index)) {
            return None;
        }
        Some(lut[item.index as usize])
    }

    /// L1-LUT accelerated Ancient recipe matcher matching `combine::match_combine`.
    #[must_use]
    pub fn match_combine_fast(&self, items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
        if items.iter().any(|it| it.index == 747) {
            return 0;
        }
        let Some(m0) = self.meta_of(&items[0]) else {
            return match_combine(items, list, comp);
        };
        if !(41..=49).contains(&m0.unique) || m0.extra <= 0 || m0.mob_type == 3 || items[1].index <= 0 {
            return 0;
        }
        let mut rate = 1;
        for it in items.iter().skip(2) {
            if it.index <= 0 || (it.index as usize) >= MAX_ITEMLIST {
                continue;
            }
            let Some(mi) = self.meta_of(it) else {
                return match_combine(items, list, comp);
            };
            if mi.pos == 0 || m0.item_level > mi.item_level {
                return 0;
            }
            match get_item_sanc(it) {
                7 => rate += comp.anct_chance[0],
                8 => rate += comp.anct_chance[1],
                9 => rate += comp.anct_chance[2],
                _ => return 0,
            }
        }
        rate
    }

    /// L1-LUT accelerated Tiny matcher matching `combine::match_combine_tiny`.
    #[must_use]
    pub fn match_combine_tiny_fast(&self, items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
        if items.iter().any(|it| it.index == 747) || items[..3].iter().any(|it| it.index < 1) {
            return 0;
        }
        let (Some(m0), Some(m1), Some(m2)) = (
            self.meta_of(&items[0]),
            self.meta_of(&items[1]),
            self.meta_of(&items[2]),
        ) else {
            return match_combine_tiny(items, list, comp);
        };
        if m0.mob_type != CLASS_MASTER_ARCH
            || m0.item_level != 6
            || m0.pos == 0
            || (m0.pos & 0x3F) != 0
            || m1.unique / 10 < 4
            || m1.item_level != 6
            || (m0.unique != m1.unique && !(m0.unique == 45 && m1.unique == 48))
            || m0.pos != m1.pos
            || m2.pos == 0
            || items[..3].iter().any(|it| get_item_sanc(it) < 9)
        {
            return 0;
        }
        comp.tiny_base + i32::from(m1.item_level) * 5
    }

    /// L1-LUT accelerated Agatha matcher matching `combine::match_combine_agatha`.
    #[must_use]
    pub fn match_combine_agatha_fast(
        &self,
        items: &[Item; MAX_COMBINE],
        list: &ItemList,
        comp: &CompRateConfig,
    ) -> i32 {
        if items.iter().any(|it| it.index == 747) || items[..6].iter().any(|it| it.index < 1) {
            return 0;
        }
        let (Some(m0), Some(m1)) = (self.meta_of(&items[0]), self.meta_of(&items[1])) else {
            return match_combine_agatha(items, list, comp);
        };
        if m0.mob_type != CLASS_MASTER_ARCH
            || (m1.item_type != CLASS_MASTER_MORTAL && m1.item_type != 0)
            || m1.item_level < 4
            || m0.pos != m1.pos
            || get_item_sanc(&items[0]) < 9
            || get_item_sanc(&items[1]) < 9
            || items[2..6].iter().any(|it| it.index != 3140)
        {
            return 0;
        }
        comp.agatha_base + i32::from(m1.grade) * 5 + if m1.item_level == 5 { 30 } else { 1 }
    }

    /// L1-LUT accelerated Ailyn matcher matching `combine::match_combine_ailyn`.
    #[must_use]
    pub fn match_combine_ailyn_fast(&self, items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
        let Some(lut) = &self.ability_lut else {
            return match_combine_ailyn(items, list, comp);
        };
        if items.iter().any(|it| it.index == 747)
            || items[..7]
                .iter()
                .any(|it| it.index < 1 || (it.index as usize) >= MAX_ITEMLIST)
            || items[0].index != items[1].index
            || items[2].index != 1774
        {
            return 0;
        }
        let m0 = lut[items[0].index as usize];
        if !matches!(m0.pos, 2 | 4 | 8 | 16 | 32 | 64 | 128 | 192) {
            return 0;
        }
        let expected = match m0.grade {
            5 => Some(2441i16),
            6 => Some(2442),
            7 => Some(2443),
            8 => Some(2444),
            _ => None,
        };
        let mut rate = 1;
        for it in &items[3..7] {
            if it.index != 0 {
                if it.index != expected.unwrap_or(items[3].index) {
                    return 0;
                }
                rate += comp.ailyn_base;
            }
        }
        rate
    }

    /// L1-LUT accelerated Odin matcher matching `combine::match_combine_odin`.
    #[must_use]
    pub fn match_combine_odin_fast(&self, items: &[Item; MAX_COMBINE], list: &ItemList) -> i32 {
        let Some(lut) = &self.ability_lut else {
            return match_combine_odin(items, list);
        };
        if items
            .iter()
            .any(|it| it.index == 747 || it.index < 0 || (it.index as usize) >= MAX_ITEMLIST)
        {
            return 0;
        }
        let idx: [i16; 7] = [
            items[0].index,
            items[1].index,
            items[2].index,
            items[3].index,
            items[4].index,
            items[5].index,
            items[6].index,
        ];
        if lut[idx[1] as usize].extra == idx[0]
            && get_item_sanc(&items[0]) >= 9
            && get_item_sanc(&items[1]) == REF_15
            && (idx[2] == 542 || idx[2] == 772)
            && idx[3..7] == [5334, 5335, 5336, 5337]
        {
            return 1;
        }
        let valid_fuel =
            (idx[0] == 413 && get_item_amount(&items[0]) >= 10 && idx[1] == 413 && get_item_amount(&items[1]) >= 10)
                || (idx[0] == 4043 && idx[1] == 4043);
        let sanc2 = get_item_sanc(&items[2]);
        let is_stone = |id: i16| (5334..=5337).contains(&id) || id == 3338;
        if valid_fuel
            && sanc2 > REF_10
            && sanc2 <= REF_15
            && idx[3..7].iter().all(|&id| is_stone(id))
            && matches!(lut[idx[2] as usize].pos, 2 | 4 | 8 | 16 | 32 | 64 | 128 | 192)
        {
            return 2;
        }
        match idx {
            [413, 413, 413, 413, 413, 413, 413] => 3,
            [4127, 4127, 5135, 5113, 5129, 5112, 5110] => 4,
            [5125, 5115, 5111, 5112, 5120, 5128, 5119] => 5,
            [5126, 5127, 5121, 5114, 5125, 5111, 5118] => 6,
            [5131, 5113, 5115, 5116, 5125, 5112, 5114] => 7,
            [5110, 5124, 5117, 5129, 5114, 5125, 5128] => 8,
            [5122, 5119, 5132, 5120, 5130, 5133, 5123] => 9,
            [421, 422, 423, 424, 425, 426, 427] => 10,
            [4127, 4127, 5135, 413, 413, 413, 413] => 11,
            _ => 0,
        }
    }

    /// Binary search on monotonic `NEXT_LEVEL_CELESTIAL[0..=199]` returning highest `i < MAX_CLEVEL` matching C++ loop.
    #[must_use]
    pub fn find_celestial_level_fast(exp: i64) -> i32 {
        let hi = MAX_CLEVEL as usize;
        if exp < NEXT_LEVEL_CELESTIAL[0] || exp > NEXT_LEVEL_CELESTIAL[hi] {
            return 0;
        }
        let idx = NEXT_LEVEL_CELESTIAL[..hi].partition_point(|&v| v <= exp);
        let mut i = idx.saturating_sub(1);
        while i > 0 {
            if exp >= NEXT_LEVEL_CELESTIAL[i] && exp <= NEXT_LEVEL_CELESTIAL[i + 1] {
                return i as i32;
            }
            i -= 1;
        }
        0
    }
}
