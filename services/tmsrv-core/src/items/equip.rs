//! Equipment slot, class, transformation, and stat validation (`BaseItem.cpp::BASE_CanEquip`).

use dbsrv_core::protocol::types::{Item, Score};

use crate::tables::effects::{
    EF_CLASS, EF_LEVEL, EF_POS, EF_REQ_CON, EF_REQ_DEX, EF_REQ_INT, EF_REQ_STR, EF_TRANS, EF_WTYPE,
};
use crate::tables::item_list::ItemList;
use crate::tables::{MAX_EQUIP, MAX_ITEMLIST};

use super::ability::get_item_ability;

/// Validates whether `item` can be equipped at slot `pos` (`-1` = any slot) (`BaseItem.cpp:1232`).
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn can_equip(
    item: &Item,
    score: &Score,
    pos: i32,
    mut class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
    has_soul_limit_skill: bool,
    list: &ItemList,
) -> bool {
    let idx = i32::from(item.index);
    let Some(entry) = (idx > 0 && idx < MAX_ITEMLIST as i32).then(|| list.get(idx)).flatten() else {
        return false;
    };
    let n_unique = i32::from(entry.unique);
    if pos == 15 {
        return false;
    }

    if pos != -1 {
        let tpos = get_item_ability(item, EF_POS, list);
        if ((tpos >> ((pos as u32) & 31)) & 1) == 0 {
            return false;
        }
        if pos == 6 || pos == 7 {
            let other_pos = if pos == 6 { 7 } else { 6 };
            let other_idx = i32::from(base_equip[other_pos].index);
            if let Some(other_entry) = (other_idx > 0 && other_idx < MAX_ITEMLIST as i32)
                .then(|| list.get(other_idx))
                .flatten()
            {
                let n_unique2 = i32::from(other_entry.unique);
                let other_tpos = get_item_ability(&base_equip[other_pos], EF_POS, list);
                if tpos == 64 || other_tpos == 64 {
                    if n_unique == 46 {
                        if other_tpos != 128 {
                            return false;
                        }
                    } else if n_unique2 == 46 {
                        if tpos != 128 {
                            return false;
                        }
                    } else {
                        return false;
                    }
                }
            }
        }
    }

    if (22..=25).contains(&class) || class == 32 {
        class = original_face;
    }
    let trans = class % 10;

    if pos == 1 && trans > 5 && !matches!(item.index, 747 | 3303 | 3500 | 3501 | 3502 | 3507) {
        return false;
    }

    let trans_item = get_item_ability(item, EF_TRANS, list);
    match trans_item {
        1 if trans < 6 => return false,
        2 if trans >= 6 => return false,
        3 if trans < 6 || !has_soul_limit_skill => return false,
        _ => {}
    }

    let shift = ((class / 10) as u32) & 31;
    if ((get_item_ability(item, EF_CLASS, list) >> shift) & 1) == 0 {
        if trans <= 5 {
            return false;
        }
        let eq_pos = get_item_ability(item, EF_POS, list);
        if !matches!(eq_pos, 64 | 128 | 192) {
            return false;
        }
    }

    if n_unique % 10 >= 9 && n_unique < 40 && trans < 6 {
        return false;
    }

    let mut lvl = get_item_ability(item, EF_LEVEL, list);
    let mut str_req = get_item_ability(item, EF_REQ_STR, list);
    let mut int_req = get_item_ability(item, EF_REQ_INT, list);
    let mut dex_req = get_item_ability(item, EF_REQ_DEX, list);
    let mut con_req = get_item_ability(item, EF_REQ_CON, list);

    let wtype = get_item_ability(item, EF_WTYPE, list);
    let weapontype = wtype % 10;
    let modweapon = wtype % 10;
    let divweapon = (wtype % 10) / 10;
    if pos == 7 && weapontype != 0 {
        let rate = if divweapon != 0 || modweapon <= 1 {
            if divweapon == 6 && modweapon > 1 { 150 } else { 100 }
        } else {
            130
        };
        lvl = rate * lvl / 100;
        str_req = rate * str_req / 100;
        int_req = rate * int_req / 100;
        dex_req = rate * dex_req / 100;
        con_req = rate * con_req / 100;
    }

    if trans < 5
        && (lvl > i32::from(score.level)
            || str_req > i32::from(score.str_stat)
            || int_req > i32::from(score.int_stat)
            || dex_req > i32::from(score.dex_stat)
            || con_req > i32::from(score.con_stat))
    {
        return false;
    }
    true
}
