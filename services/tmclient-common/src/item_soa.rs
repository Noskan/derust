//! Cache-aligned Struct-of-Arrays (SoA) item evaluation engine (`Stage 3: soa_simd`).
//!
//! Separates hot item fields out of 140-byte AoS records into L1-resident parallel arrays,
//! precomputes `static_grid` (`EF_GRID` base values) for fast cargo/trade scans, and uses
//! a `u128` effect-presence bitmask (`eff_mask`) per item so absent static opcodes bypass
//! the 12-slot `stEffect` scan in a single bit-test.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::effects::{EF_DAMAGE, EF_SANC};
//! use tmclient_common::item_ability::get_item_ability;
//! use tmclient_common::item_soa::ItemTableSoA;
//! use tmclient_common::types::{BonusEffect, Item, ItemListEntry, MAX_ITEMLIST, StaticEffect};
//!
//! let mut aos = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! aos[500].pos = 64;
//! aos[500].effects[0] = StaticEffect { effect: EF_DAMAGE as i16, value: 45 };
//! let soa = ItemTableSoA::from_aos(&aos);
//!
//! let mut it = Item::empty();
//! it.index = 500;
//! it.effects[0] = BonusEffect { effect: EF_DAMAGE as u8, value: 50 };
//! it.effects[1] = BonusEffect { effect: EF_SANC as u8, value: 7 };
//! assert_eq!(soa.get_item_ability(&it, EF_DAMAGE), get_item_ability(&aos, &it, EF_DAMAGE));
//! ```

use crate::effects::*;
use crate::item_rules::{
    eval_mount_range1, eval_mount_range2, is_excluded_from_bonus_sanc, is_excluded_from_full_sanc,
    is_excluded_from_static_sanc, remap_unique_ability_type, scale_by_sanc,
};
use crate::item_sanc::get_item_sanc;
use crate::types::{Item, ItemListEntry, MAX_ITEMLIST, StaticEffect};

/// Compact 16-byte hot metadata record per item (`nUnique`, `nPos`, `nReq*`, `nIndexMesh`).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C, align(16))]
pub struct ItemHotMeta {
    /// `nUnique` (`i16`).
    pub unique: i16,
    /// `nPos` (`i16`).
    pub pos: i16,
    /// `nReqLvl` (`i16`).
    pub req_lvl: i16,
    /// `nReqStr` (`i16`).
    pub req_str: i16,
    /// `nReqInt` (`i16`).
    pub req_int: i16,
    /// `nReqDex` (`i16`).
    pub req_dex: i16,
    /// `nReqCon` (`i16`).
    pub req_con: i16,
    /// `nIndexMesh` (`i16`).
    pub index_mesh: i16,
}

/// Struct-of-Arrays representation of `g_pItemList[6500]` for cache-resident queries.
#[derive(Clone, Debug)]
pub struct ItemTableSoA {
    /// 16-byte hot metadata per item (`104 KB` total vs `910 KB` AoS).
    pub meta: Vec<ItemHotMeta>,
    /// Pre-summed static `EF_GRID` (`33`) value per item (`13 KB`, L1-resident).
    pub static_grid: Vec<i16>,
    /// 128-bit bitmask of static `sEffect` codes (`0..128`) present on each item.
    pub eff_mask: Vec<u128>,
    /// Static effect arrays (`48 B` per item, touched only when `eff_mask` bit hits).
    pub effects: Vec<[StaticEffect; 12]>,
}

impl ItemTableSoA {
    /// Builds a cache-aligned [`ItemTableSoA`] from an AoS `[ItemListEntry]` slice.
    pub fn from_aos(items: &[ItemListEntry]) -> Self {
        let len = items.len();
        let mut meta = Vec::with_capacity(len);
        let mut static_grid = Vec::with_capacity(len);
        let mut eff_mask = Vec::with_capacity(len);
        let mut effects = Vec::with_capacity(len);

        for entry in items {
            meta.push(ItemHotMeta {
                unique: entry.unique,
                pos: entry.pos,
                req_lvl: entry.req_lvl,
                req_str: entry.req_str,
                req_int: entry.req_int,
                req_dex: entry.req_dex,
                req_con: entry.req_con,
                index_mesh: entry.index_mesh,
            });

            let mut mask = 0u128;
            let mut grid_sum = 0i32;
            for eff in &entry.effects {
                if eff.effect == EF_GRID as i16 {
                    grid_sum += eff.value as i32;
                }
                if eff.effect >= 0 && eff.effect < 128 {
                    mask |= 1u128 << (eff.effect as u32);
                    if eff.effect == EF_HPADD as i16 {
                        mask |= 1u128 << (EF_HPADD2 as u32);
                    }
                }
            }
            static_grid.push(grid_sum as i16);
            eff_mask.push(mask);
            effects.push(entry.effects);
        }

        Self {
            meta,
            static_grid,
            eff_mask,
            effects,
        }
    }

    #[inline]
    fn base_req_value(m: &ItemHotMeta, ty: i8) -> i32 {
        match ty {
            EF_LEVEL => m.req_lvl as i32,
            EF_REQ_STR => m.req_str as i32,
            EF_REQ_INT => m.req_int as i32,
            EF_REQ_DEX => m.req_dex as i32,
            EF_REQ_CON => m.req_con as i32,
            EF_POS => m.pos as i32,
            _ => 0,
        }
    }

    #[inline]
    fn has_static_effect(&self, idx: usize, ty: i8) -> bool {
        if ty < 0 {
            true
        } else {
            (self.eff_mask[idx] & (1u128 << (ty as u32))) != 0
        }
    }

    /// Ultra-fast L1-resident specialization of `get_item_ability(item, EF_GRID)` (`ty = 33`).
    #[inline]
    pub fn get_item_grid(&self, item: &Item) -> i32 {
        let idx = item.index as i32;
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 || (idx as usize) >= self.static_grid.len() {
            return 0;
        }
        let mut val = self.static_grid[idx as usize] as i32;
        if (2330..2390).contains(&idx) || (3980..4000).contains(&idx) {
            return val;
        }
        for eff in &item.effects {
            if eff.effect == EF_GRID as u8 {
                val += eff.value as i32;
            }
        }
        if !(0..=7).contains(&val) { 0 } else { val }
    }

    /// SoA-accelerated `BASE_GetItemAbility` using `u128` effect bitmask filtering.
    pub fn get_item_ability(&self, item: &Item, ty: i8) -> i32 {
        if ty == EF_GRID {
            return self.get_item_grid(item);
        }
        let idx = item.index as i32;
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 || (idx as usize) >= self.meta.len() {
            return 0;
        }
        let u_idx = idx as usize;
        let m = &self.meta[u_idx];
        let n_unique = m.unique as i32;
        let n_pos = m.pos as i32;

        if (ty == EF_DAMAGEADD || ty == EF_MAGICADD) && !(41..=50).contains(&n_unique) {
            return 0;
        }

        let ty = remap_unique_ability_type(item, n_pos, ty);
        let mut value = Self::base_req_value(m, ty);

        if ty != EF_INCUBATE && self.has_static_effect(u_idx, ty) {
            let ty_i16 = ty as i16;
            for eff in &self.effects[u_idx] {
                if eff.effect == ty_i16 || (eff.effect == EF_HPADD as i16 && ty == EF_HPADD2) {
                    let mut tv = eff.value as i32;
                    if ty == EF_ATTSPEED && tv == 1 {
                        tv = 10;
                    }
                    value += tv;
                }
            }
        }

        if (2330..2390).contains(&item.index) {
            return eval_mount_range1(item, ty, value);
        }
        if (3980..4000).contains(&item.index) {
            return eval_mount_range2(u_idx, ty, value);
        }

        let ty_i32 = ty as i32;
        for eff in &item.effects {
            if (eff.effect as i32) == ty_i32 {
                let mut tv = eff.value as i32;
                if ty == EF_ATTSPEED && tv == 1 {
                    tv = 10;
                }
                value += tv;
            }
        }

        let mut sanc = if item.index <= 40 { 0 } else { get_item_sanc(item) };
        if sanc >= 9 && (n_pos & 0xF00) != 0 {
            sanc += 1;
        }
        if sanc != 0 && !is_excluded_from_full_sanc(ty) {
            value = scale_by_sanc(value, sanc);
        }
        if ty == EF_RUNSPEED {
            if value >= 3 {
                value = 2;
            }
            if value > 0 && sanc >= 9 {
                value += 1;
            }
        }
        if ty == EF_REGENMP || ty == EF_REGENHP {
            value *= sanc;
        }
        if ty == EF_GRID && !(0..=7).contains(&value) {
            value = 0;
        }
        value
    }

    /// SoA-accelerated `BASE_GetStaticItemAbility`.
    pub fn get_static_item_ability(&self, item: &Item, ty: i8) -> i32 {
        let idx = item.index as i32;
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 || (idx as usize) >= self.meta.len() {
            return 0;
        }
        if (3200..=3300).contains(&idx) {
            return 0;
        }
        let u_idx = idx as usize;
        let m = &self.meta[u_idx];
        let n_pos = m.pos as i32;
        let mut value = Self::base_req_value(m, ty);

        if ty != EF_INCUBATE && self.has_static_effect(u_idx, ty) {
            let ty_i16 = ty as i16;
            for eff in &self.effects[u_idx] {
                if eff.effect == ty_i16 {
                    let mut tv = eff.value as i32;
                    if ty == EF_ATTSPEED && tv == 1 {
                        tv = 10;
                    }
                    value += tv;
                }
            }
        }

        if (2330..2390).contains(&idx) {
            return eval_mount_range1(item, ty, value);
        }
        if (3980..=3994).contains(&idx) {
            return eval_mount_range2(u_idx, ty, value);
        }

        let mut sanc = get_item_sanc(item);
        if sanc >= 9 && (n_pos & 0xF00) != 0 {
            sanc += 1;
        }
        if sanc != 0 && !is_excluded_from_static_sanc(ty) {
            value = scale_by_sanc(value, sanc);
        }
        if ty == EF_RUNSPEED {
            if value >= 3 {
                value = 2;
            }
            if value > 0 && sanc >= 9 {
                value += 1;
            }
        }
        if (ty == EF_REGENMP || ty == EF_REGENHP) && sanc > 0 {
            value *= sanc;
        }
        value
    }

    /// SoA-accelerated `BASE_GetBonusItemAbility`.
    pub fn get_bonus_item_ability(&self, item: &Item, ty: i8) -> i32 {
        let idx = item.index as i32;
        if idx <= 0 || idx >= MAX_ITEMLIST as i32 || (idx as usize) >= self.meta.len() {
            return 0;
        }
        if (3200..=3300).contains(&idx) || (2330..2390).contains(&idx) || (3980..4000).contains(&idx) {
            return 0;
        }
        let n_pos = self.meta[idx as usize].pos as i32;
        let mut value = 0i32;
        let ty_i32 = ty as i32;
        for eff in &item.effects {
            if (eff.effect as i32) == ty_i32 {
                let mut tv = eff.value as i32;
                if ty == EF_ATTSPEED && tv == 1 {
                    tv = 10;
                }
                value += tv;
            }
        }
        let mut sanc = get_item_sanc(item);
        if sanc >= 9 && (n_pos & 0xF00) != 0 {
            sanc += 1;
        }
        if sanc != 0 && !is_excluded_from_bonus_sanc(ty) {
            value = scale_by_sanc(value, sanc);
        }
        value
    }

    /// SoA-accelerated `BASE_GetItemAbilityNosanc`.
    pub fn get_item_ability_nosanc(&self, item: &Item, ty: i8) -> i32 {
        let item_id = item.index as i32;
        if item_id < 0 || item_id >= MAX_ITEMLIST as i32 || (item_id as usize) >= self.meta.len() {
            return 0;
        }
        let u_idx = item_id as usize;
        let m = &self.meta[u_idx];
        let n_unique = m.unique as i32;
        let n_pos = m.pos as i32;

        if (ty == EF_DAMAGEADD || ty == EF_MAGICADD) && !(41..=50).contains(&n_unique) {
            return 0;
        }

        let ty = remap_unique_ability_type(item, n_pos, ty);
        let mut value = Self::base_req_value(m, ty);

        if ty != EF_INCUBATE && self.has_static_effect(u_idx, ty) {
            let ty_i16 = ty as i16;
            for eff in &self.effects[u_idx] {
                if eff.effect != ty_i16 {
                    continue;
                }
                if eff.effect == EF_HPADD as i16 || eff.effect == EF_HPADD2 as i16 {
                    continue;
                }
                let mut tv = eff.value as i32;
                if ty == EF_ATTSPEED && tv == 1 {
                    tv = 10;
                }
                value += tv;
            }
        }

        if (2330..2390).contains(&item_id) {
            return eval_mount_range1(item, ty, value);
        }
        if (3980..=3994).contains(&item_id) {
            return eval_mount_range2(u_idx, ty, value);
        }

        let ty_i32 = ty as i32;
        for eff in &item.effects {
            if (eff.effect as i32) == ty_i32 {
                let mut total = eff.value as i32;
                if ty == EF_ATTSPEED && total == 1 {
                    total = 10;
                }
                value += total;
            }
        }
        value
    }
}
