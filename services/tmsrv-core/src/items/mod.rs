//! Safe `BaseItem` port: item metadata, attributes, refinement, stacking, equip, inventory, visual, and expiration.

pub mod ability;
pub mod date;
pub mod equip;
pub mod inventory;
pub mod sanc;
pub mod stack;
pub mod visual;

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::tables::MAX_ITEMLIST;
use crate::tables::effects::{EF_DAMAGE, EF_HWORDINDEX, EF_LWORDINDEX, EF_MAGIC};
use crate::tables::item_list::ItemList;

use ability::get_bonus_item_ability;
use sanc::get_item_sanc;

/// Reads overlapping signed 16-bit value of a 2-byte `ItemEffect` union (`STRUCT_BONUSEFFECT::sValue`).
#[inline]
#[must_use]
pub const fn eff_svalue(ef: ItemEffect) -> i16 {
    i16::from_le_bytes([ef.effect, ef.value])
}

/// Zeros an item slot (`BaseItem.cpp::BASE_ClearItem`).
#[inline]
pub fn clear_item(item: &mut Item) {
    *item = Item::empty();
}

/// Extracts auxiliary index from `EF_HWORDINDEX` / `EF_LWORDINDEX` (`Basedef.cpp::BASE_GetIndex`).
#[must_use]
pub fn get_item_index(item: &Item) -> i32 {
    if item.index >= 2330 && item.index < 2390 {
        return 0;
    }
    let mut hword = 0i32;
    let mut lword = 0i32;
    for ef in &item.effects {
        if ef.effect == EF_HWORDINDEX {
            hword = i32::from(ef.value);
            break;
        }
    }
    for ef in &item.effects {
        if ef.effect == EF_LWORDINDEX {
            lword = i32::from(ef.value);
            break;
        }
    }
    hword * 256 + lword
}

/// Extracts guild ID from `EF_HWORDGUILD` / `EF_LWORDGUILD` (`Basedef.cpp::BASE_GetGuild`).
#[must_use]
pub fn get_item_guild(item: &Item) -> i32 {
    i32::from(item.guild_id())
}

/// Updates an existing `effect` slot's value or inserts into the first `0` effect slot (`BaseItem.cpp:903`).
pub fn change_or_add_effect_value(item: &mut Item, effect: u8, value: u8) {
    for ef in &mut item.effects {
        if ef.effect == effect {
            ef.value = value;
            return;
        }
    }
    for ef in &mut item.effects {
        if ef.effect == 0 {
            ef.effect = effect;
            ef.value = value;
            return;
        }
    }
}

/// Clears every slot matching `effect` (`BaseItem.cpp::BASE_RemoveEffect`).
pub fn remove_effect(item: &mut Item, effect: u8) {
    for ef in &mut item.effects {
        if ef.effect == effect {
            ef.effect = 0;
            ef.value = 0;
        }
    }
}

/// Audit-log predicate preserving exact legacy range precedence (`BaseItem.cpp::BASE_NeedLog`).
///
/// ```rust
/// use dbsrv_core::protocol::types::Item;
/// use tmsrv_core::items::need_log;
/// use tmsrv_core::tables::item_list::ItemList;
/// let list = ItemList::new();
/// assert!(!need_log(&Item::new(-1, Default::default()), 0, &list));
/// assert!(need_log(&Item::new(412, Default::default()), -1, &list));
/// ```
#[must_use]
pub fn need_log(item: &Item, money: i32, list: &ItemList) -> bool {
    let idx = i32::from(item.index);
    if idx < 0 || idx >= MAX_ITEMLIST as i32 {
        return false;
    }
    if money >= 0 {
        return true;
    }
    if get_item_sanc(item) >= 3 {
        return true;
    }
    let Some(entry) = list.get(idx) else {
        return false;
    };
    let npos = i32::from(entry.pos);
    let magic = get_bonus_item_ability(item, EF_MAGIC, list);
    let dam = get_bonus_item_ability(item, EF_DAMAGE, list);
    let guild = get_item_guild(item);

    if npos == 64 || npos == 192 {
        if magic >= 12 || dam >= 27 {
            return true;
        }
    } else if magic >= 8 || dam >= 12 {
        return true;
    }

    if guild > 0 || matches!(idx, 412 | 413 | 419 | 420 | 522 | 657 | 753 | 470..=499) {
        return true;
    }

    // Legacy expression `(idx >= 551 || idx <= 562) || ...` always evaluates true for any item.
    if (idx >= 551 || idx <= 562)
        || item.effects[0].effect != 0
        || item.effects[0].effect != 59
        || item.effects[1].effect != 0
        || item.effects[1].effect != 59
    {
        return true;
    }

    entry.price >= 100
}
