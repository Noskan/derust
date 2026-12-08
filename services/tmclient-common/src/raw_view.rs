//! Zero-copy raw byte-slice views (`g_pItemList`, `g_pSpell`, `g_pGuildZone`) for C FFI.
//!
//! Enables `services/tmclient-ffi` to pass live C++ global buffers directly into
//! `#![forbid(unsafe_code)]` `tmclient-common` functions without heap allocations or
//! stale caches, decoding only the individual 140-byte item or 96-byte spell records
//! touched by each call.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
//! use tmclient_common::effects::EF_DAMAGE;
//! use tmclient_common::item_ability::get_item_ability_src;
//! use tmclient_common::raw_view::RawItemListView;
//! use tmclient_common::types::{BonusEffect, Item, MAX_ITEMLIST};
//!
//! let mut raw = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
//! raw[10 * ITEMLIST_ENTRY_BYTES + 80..10 * ITEMLIST_ENTRY_BYTES + 82]
//!     .copy_from_slice(&(EF_DAMAGE as i16).to_le_bytes());
//! raw[10 * ITEMLIST_ENTRY_BYTES + 82..10 * ITEMLIST_ENTRY_BYTES + 84]
//!     .copy_from_slice(&25i16.to_le_bytes());
//! let view = RawItemListView::new(&raw);
//! let it = Item { index: 10, effects: [BonusEffect::default(); 3] };
//! assert_eq!(get_item_ability_src(&view, &it, EF_DAMAGE), 25);
//! ```

use crate::codecs::{ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, decode_item_list_entry, decode_spell_entry};
use crate::combat::{get_mana_spent, get_skill_damage_by_spell, get_skill_index};
use crate::effects::{EF_CLASS, EF_POS};
use crate::item_ability::{
    get_bonus_item_ability_nosanc, get_bonus_item_ability_src, get_item_ability_nosanc_src, get_item_ability_src,
};
use crate::item_color::{COLOR_BASE_BLUE, COLOR_GREEN, get_color_count, get_option_color};
use crate::item_equip::{can_equip_inner, can_equip_recv_res_inner};
use crate::item_grid::sort_trade_items_with;
use crate::tables::EF_PARAM_ORDER;
use crate::types::{
    EquipReq, GuildZone, Item, ItemListEntry, MAX_EQUIP, MAX_GUILDZONE, MAX_ITEMLIST, MAX_SPELL_LIST, MAX_TRADE, Mob,
    Score, SpellEntry,
};

/// Abstract lookup source for static `STRUCT_ITEMLIST` records.
pub trait ItemSource {
    /// Returns the static item definition at `idx` (`0..6500`), if valid.
    fn item_entry(&self, idx: usize) -> Option<ItemListEntry>;
}

impl ItemSource for &[ItemListEntry] {
    #[inline]
    fn item_entry(&self, idx: usize) -> Option<ItemListEntry> {
        self.get(idx).copied()
    }
}

impl ItemSource for [ItemListEntry] {
    #[inline]
    fn item_entry(&self, idx: usize) -> Option<ItemListEntry> {
        self.get(idx).copied()
    }
}

/// Zero-copy view over raw `g_pItemList[6500]` memory (`910,000` bytes).
#[derive(Clone, Copy)]
pub struct RawItemListView<'a> {
    bytes: &'a [u8],
}

impl<'a> RawItemListView<'a> {
    /// Wraps a raw `STRUCT_ITEMLIST` byte slice.
    #[inline]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// Reads `nUnique` (`offset 132`) directly without decoding the full 140-byte record.
    #[inline]
    pub fn unique_at(&self, idx: usize) -> i32 {
        if idx >= MAX_ITEMLIST {
            return 0;
        }
        let off = idx * ITEMLIST_ENTRY_BYTES + 132;
        if off + 2 > self.bytes.len() {
            return 0;
        }
        i16::from_le_bytes([self.bytes[off], self.bytes[off + 1]]) as i32
    }

    /// Reads `nIndexMesh` (`offset 64`) directly.
    #[inline]
    pub fn mesh_at(&self, idx: usize) -> i32 {
        if idx >= MAX_ITEMLIST {
            return 0;
        }
        let off = idx * ITEMLIST_ENTRY_BYTES + 64;
        if off + 2 > self.bytes.len() {
            return 0;
        }
        i16::from_le_bytes([self.bytes[off], self.bytes[off + 1]]) as i32
    }
}

impl ItemSource for RawItemListView<'_> {
    #[inline]
    fn item_entry(&self, idx: usize) -> Option<ItemListEntry> {
        if idx >= MAX_ITEMLIST {
            return None;
        }
        let start = idx * ITEMLIST_ENTRY_BYTES;
        let end = start + ITEMLIST_ENTRY_BYTES;
        let arr: &[u8; ITEMLIST_ENTRY_BYTES] = self.bytes.get(start..end)?.try_into().ok()?;
        Some(decode_item_list_entry(arr))
    }
}

/// Single-item cached [`ItemSource`] so 49-iteration loops (`get_item_color_raw`) decode `idx` once.
struct SingleItemSource {
    idx: usize,
    entry: Option<ItemListEntry>,
}

impl ItemSource for SingleItemSource {
    #[inline]
    fn item_entry(&self, idx: usize) -> Option<ItemListEntry> {
        if idx == self.idx { self.entry } else { None }
    }
}

/// Evaluates `BASE_GetItemColor` over [`RawItemListView`], decoding `item.index` once on the stack.
pub fn get_item_color_raw(view: &RawItemListView<'_>, item: Option<&Item>) -> u32 {
    let Some(item) = item else {
        return COLOR_GREEN;
    };
    let u_idx = item.index.max(0) as usize;
    let cached = SingleItemSource {
        idx: u_idx,
        entry: if item.index >= 0 { view.item_entry(u_idx) } else { None },
    };
    let n_pos = get_item_ability_src(&cached, item, EF_POS);
    let mut dyn_mask = 0u128;
    for eff in &item.effects {
        if eff.effect < 128 {
            dyn_mask |= 1u128 << (eff.effect as u32);
        }
    }

    let mut color = COLOR_BASE_BLUE;
    let mut max_parm: u32 = 0;
    for &raw_parm in &EF_PARAM_ORDER {
        let parm = match raw_parm {
            45 => 69,
            46 => 70,
            other => other,
        };
        if parm == 42 || parm == 53 || (n_pos == 32 && parm == 2) {
            let val2 = get_item_ability_src(&cached, item, parm as i8);
            let val3 = get_item_ability_nosanc_src(&cached, item, parm as i8);
            let temp_color = get_option_color(n_pos, parm, val3);
            if max_parm != 0 && (max_parm as u8 as u32) == parm {
                color = get_option_color(n_pos, parm, val2);
            } else if val3 != 0 && get_color_count(color) < get_color_count(temp_color) {
                max_parm = parm;
                color = temp_color;
            }
        } else {
            if (dyn_mask & (1u128 << parm)) == 0 {
                if max_parm != 0 && (max_parm as u8 as u32) == parm {
                    color = get_option_color(n_pos, parm, 0);
                }
                continue;
            }
            let val2 = get_bonus_item_ability_src(&cached, item, parm as i8);
            let val3 = get_bonus_item_ability_nosanc(item, parm as i8);
            let temp_color = get_option_color(n_pos, parm, val3);
            if max_parm != 0 && (max_parm as u8 as u32) == parm {
                color = get_option_color(n_pos, parm, val2);
            } else if val3 != 0 && get_color_count(color) < get_color_count(temp_color) {
                max_parm = parm;
                color = temp_color;
            }
        }
    }
    color
}

/// Evaluates `BASE_GetMeshIndex` over [`RawItemListView`].
pub fn get_mesh_index_raw(view: &RawItemListView<'_>, index: i16) -> i32 {
    if index < 0 || (index as usize) >= MAX_ITEMLIST {
        return 0;
    }
    let idx = index as usize;
    let cached = SingleItemSource {
        idx,
        entry: view.item_entry(idx),
    };
    let it = Item {
        index,
        effects: Default::default(),
    };
    let mut n_pos = get_item_ability_src(&cached, &it, EF_POS);
    let n_class_type = get_item_ability_src(&cached, &it, EF_CLASS);
    let mesh = view.mesh_at(idx);

    if (40..50).contains(&mesh) && (n_pos & (4 | 8 | 0x10 | 0x20)) != 0 {
        if mesh == 40 {
            return 0;
        }
        let class_idx = match n_class_type {
            1 => 0,
            4 => 1,
            2 => 2,
            8 => 3,
            _ => 0,
        };
        n_pos = if (n_pos & 4) != 0 {
            0
        } else if (n_pos & 8) != 0 {
            1
        } else if (n_pos & 0x10) != 0 {
            2
        } else {
            3
        };
        return n_pos + 4 * (mesh + class_idx - 41) + 1401;
    }
    let class_idx = match n_class_type {
        1 => 0,
        2 => 200,
        4 => 20,
        8 => 220,
        _ => 0,
    };
    if n_class_type <= 8 {
        if (n_pos & 2) != 0 {
            return mesh + class_idx + 1001;
        }
        if (n_pos & 4) != 0 {
            return mesh + class_idx + 1041;
        }
        if (n_pos & 8) != 0 {
            return mesh + class_idx + 1081;
        }
        if (n_pos & 0x10) != 0 {
            return mesh + class_idx + 1121;
        }
        if (n_pos & 0x20) != 0 {
            return mesh + class_idx + 1161;
        }
    }
    mesh
}

/// Decodes a single 96-byte `STRUCT_SPELL` at `skill_idx` from raw `g_pSpell` bytes.
pub fn decode_spell_at(raw_spells: &[u8], skill_idx: i32) -> Option<SpellEntry> {
    if skill_idx < 0 || (skill_idx as usize) >= MAX_SPELL_LIST {
        return None;
    }
    let start = (skill_idx as usize) * SPELL_ENTRY_BYTES;
    let arr: &[u8; SPELL_ENTRY_BYTES] = raw_spells.get(start..(start + SPELL_ENTRY_BYTES))?.try_into().ok()?;
    Some(decode_spell_entry(arr))
}

/// Evaluates `BASE_GetManaSpent` from raw `g_pSpell` bytes without copying all 248 spells.
pub fn get_mana_spent_raw(raw_spells: &[u8], skill_number: i32, save_mana: i32, special: i32) -> i32 {
    let Some(sp) = decode_spell_at(raw_spells, skill_number) else {
        return 0;
    };
    let single = [sp];
    get_mana_spent(&single, 0, save_mana, special)
}

/// Evaluates `IsPassiveSkill` from raw `g_pSpell` bytes.
pub fn is_passive_skill_raw(raw_spells: &[u8], skill_index: i32) -> i32 {
    let idx = get_skill_index(skill_index);
    decode_spell_at(raw_spells, idx).map_or(0, |s| (s.passive == 1) as i32)
}

/// Evaluates `BASE_GetSkillDamage(skillnum, mob, weather, weapondamage, face)` from raw `g_pSpell` bytes.
pub fn get_skill_damage_spell_raw(
    raw_spells: &[u8],
    skillnum: i32,
    mob: &Mob,
    weather: i32,
    weapon_damage: i32,
    original_face: i32,
) -> i32 {
    let Some(sp) = decode_spell_at(raw_spells, skillnum) else {
        return 0;
    };
    let mut table = [SpellEntry::default(); MAX_SPELL_LIST];
    table[skillnum as usize] = sp;
    get_skill_damage_by_spell(&table, skillnum, mob, weather, weapon_damage, original_face)
}

/// Decodes 5 `STRUCT_GUILDZONE` bounding boxes (`84` bytes each, `vx1..vy2` at offsets `24..40`).
pub fn decode_guild_zones_raw(raw_zones: &[u8]) -> [GuildZone; MAX_GUILDZONE] {
    let mut zones = [GuildZone::default(); MAX_GUILDZONE];
    for (i, z) in zones.iter_mut().enumerate() {
        let base = i * 84;
        if base + 40 <= raw_zones.len() {
            let i32_at = |o: usize| {
                i32::from_le_bytes([
                    raw_zones[base + o],
                    raw_zones[base + o + 1],
                    raw_zones[base + o + 2],
                    raw_zones[base + o + 3],
                ])
            };
            *z = GuildZone {
                vx1: i32_at(24),
                vy1: i32_at(28),
                vx2: i32_at(32),
                vy2: i32_at(36),
            };
        }
    }
    zones
}

/// Evaluates `BASE_SortTradeItem` over [`RawItemListView`].
pub fn sort_trade_items_raw(view: &RawItemListView<'_>, trade: &mut [Item; MAX_TRADE], ty: i32) {
    let ty_i8 = ty as i8;
    sort_trade_items_with(trade, |it, _| get_item_ability_src(view, it, ty_i8));
}

/// Zero-copy `BASE_CanEquip` over [`RawItemListView`].
#[allow(clippy::too_many_arguments)]
pub fn can_equip_raw(
    view: &RawItemListView<'_>,
    item: &Item,
    score: &Score,
    pos: i32,
    class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
    has_soul_limit_skill: bool,
) -> i32 {
    can_equip_inner(
        item,
        score,
        pos,
        class,
        base_equip,
        original_face,
        has_soul_limit_skill,
        |it, ty| get_item_ability_src(view, it, ty),
        |u_idx| view.unique_at(u_idx),
    )
}

/// Zero-copy `BASE_CanEquip_RecvRes` over [`RawItemListView`].
#[allow(clippy::too_many_arguments)]
pub fn can_equip_recv_res_raw(
    view: &RawItemListView<'_>,
    req: &mut EquipReq,
    item: &Item,
    score: &Score,
    pos: i32,
    class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
) -> i32 {
    can_equip_recv_res_inner(
        req,
        item,
        score,
        pos,
        class,
        base_equip,
        original_face,
        |it, ty| get_item_ability_src(view, it, ty),
        |u_idx| view.unique_at(u_idx),
    )
}
