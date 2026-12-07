//! Equipment slot, dual-wield, transcendence, and stat requirement validators (`BaseItem.cpp`).
//!
//! Implements `BASE_CanEquip` and `BASE_CanEquip_RecvRes` for both AoS (`&[ItemListEntry]`)
//! and SoA ([`ItemTableSoA`]) item tables.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::item_equip::can_equip;
//! use tmclient_common::types::{Item, ItemListEntry, MAX_EQUIP, MAX_ITEMLIST, Score};
//!
//! let mut items = vec![ItemListEntry::default(); MAX_ITEMLIST];
//! items[801].pos = 64; // slot 6 (left/main weapon)
//! items[801].req_lvl = 10;
//! items[801].effects[0] = tmclient_common::types::StaticEffect { effect: 18, value: 15 };
//!
//! let mut weapon = Item::empty();
//! weapon.index = 801;
//! let mut score = Score::default();
//! score.level = 20;
//! let equip = [Item::empty(); MAX_EQUIP];
//! assert_eq!(can_equip(&items, &weapon, &score, 6, 0, &equip, 1, false), 1);
//! ```

use crate::effects::*;
use crate::item_ability::get_item_ability;
use crate::item_soa::ItemTableSoA;
use crate::types::{EquipReq, Item, ItemListEntry, MAX_EQUIP, MAX_ITEMLIST, Score};

fn scale_offhand_reqs(
    pos: i32,
    wtype: i32,
    lvl: &mut i32,
    str_req: &mut i32,
    spt: &mut i32,
    agi: &mut i32,
    con: &mut i32,
) {
    let modweapon = wtype % 10;
    let divweapon = wtype % 10 / 10; // Intentionally preserves legacy formula (always 0) for golden hash parity.
    if pos == 7 && modweapon != 0 {
        let mut rate = 100;
        if divweapon != 0 || modweapon <= 1 {
            if divweapon == 6 && modweapon > 1 {
                rate = 150;
            }
        } else {
            rate = 130;
        }
        *lvl = rate * *lvl / 100;
        *str_req = rate * *str_req / 100;
        *spt = rate * *spt / 100;
        *agi = rate * *agi / 100;
        *con = rate * *con / 100;
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn can_equip_inner<F, U>(
    item: &Item,
    score: &Score,
    pos: i32,
    mut class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
    has_soul_limit_skill: bool,
    mut ability: F,
    unique_of: U,
) -> i32
where
    F: FnMut(&Item, i8) -> i32,
    U: Fn(usize) -> i32,
{
    let idx = item.index as i32;
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return 0;
    }
    let n_unique = unique_of(idx as usize);
    if pos == 15 {
        return 0;
    }

    if pos != -1 {
        let tpos = ability(item, EF_POS);
        if !(0..32).contains(&pos) || ((tpos >> pos) & 1) == 0 {
            return 0;
        }
        if pos == 6 || pos == 7 {
            let other_pos = if pos == 6 { 7usize } else { 6usize };
            let other_idx = base_equip[other_pos].index as i32;
            if other_idx > 0 && other_idx < MAX_ITEMLIST as i32 {
                let n_unique2 = unique_of(other_idx as usize);
                let other_tpos = ability(&base_equip[other_pos], EF_POS);
                if tpos == 64 || other_tpos == 64 {
                    if n_unique == 46 {
                        if other_tpos != 128 {
                            return 0;
                        }
                    } else if n_unique2 == 46 {
                        if tpos != 128 {
                            return 0;
                        }
                    } else {
                        return 0;
                    }
                }
            }
        }
    }

    if (22..=25).contains(&class) || class == 32 {
        class = original_face;
    }
    let trans = class % 10;

    if pos == 1 && trans > 5 && !matches!(item.index, 747 | 3500 | 3507 | 3501 | 3502 | 3303) {
        return 0;
    }

    let trans_item = ability(item, EF_TRANS);
    match trans_item {
        1 if trans < 6 => return 0,
        2 if trans >= 6 => return 0,
        3 if trans < 6 || !has_soul_limit_skill => return 0,
        _ => {}
    }

    let cls_shift = (class / 10).clamp(0, 30);
    if ((ability(item, EF_CLASS) >> cls_shift) & 1) == 0 {
        if trans <= 5 {
            return 0;
        }
        let item_pos = ability(item, EF_POS);
        if item_pos != 64 && item_pos != 128 && item_pos != 192 {
            return 0;
        }
    }
    if n_unique % 10 >= 9 && n_unique < 40 && trans < 6 {
        return 0;
    }

    let mut lvl = ability(item, EF_LEVEL);
    let mut str_req = ability(item, EF_REQ_STR);
    let mut spt = ability(item, EF_REQ_INT);
    let mut agi = ability(item, EF_REQ_DEX);
    let mut con = ability(item, EF_REQ_CON);
    let wtype = ability(item, EF_WTYPE);

    scale_offhand_reqs(pos, wtype, &mut lvl, &mut str_req, &mut spt, &mut agi, &mut con);

    if trans < 5
        && (lvl > score.level as i32
            || str_req > score.str_stat as i32
            || spt > score.int_stat as i32
            || agi > score.dex_stat as i32
            || con > score.con_stat as i32)
    {
        return 0;
    }

    1
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn can_equip_recv_res_inner<F, U>(
    req: &mut EquipReq,
    item: &Item,
    score: &Score,
    pos: i32,
    mut class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
    mut ability: F,
    unique_of: U,
) -> i32
where
    F: FnMut(&Item, i8) -> i32,
    U: Fn(usize) -> i32,
{
    *req = EquipReq::default();
    let idx = item.index as i32;
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return 0;
    }
    let n_unique = unique_of(idx as usize);
    if pos == 15 {
        return 0;
    }

    if pos != -1 {
        let n_pos = ability(item, EF_POS);
        if !(0..32).contains(&pos) || ((n_pos >> pos) & 1) == 0 {
            return 0;
        }
        if pos == 6 || pos == 7 {
            let other_pos = if pos == 6 { 7usize } else { 6usize };
            let other_idx = base_equip[other_pos].index as i32;
            if other_idx > 0 && other_idx < MAX_ITEMLIST as i32 {
                let n_unique2 = unique_of(other_idx as usize);
                let other_tpos = ability(&base_equip[other_pos], EF_POS);
                if n_pos == 64 || other_tpos == 64 {
                    if n_unique == 46 {
                        if other_tpos != 128 {
                            return 0;
                        }
                    } else if n_unique2 != 46 || n_pos != 128 {
                        return 0;
                    }
                }
            }
        }
    }

    if (22..=25).contains(&class) || class == 32 {
        class = original_face;
    }
    let mount = if (2300..2390).contains(&idx) {
        (idx - 2300) % 30
    } else {
        0
    };
    let trans = class % 10;
    if pos == 1 && item.index != 747 && trans > 5 {
        return 0;
    }
    if (mount == 19 || mount == 20) && trans <= 5 {
        return 0;
    }

    req.class_ok = true;
    let trans_item = ability(item, EF_TRANS);
    if (trans_item == 1 && trans < 6) || (trans_item == 2 && trans >= 6) {
        req.class_ok = false;
    }

    let cls_shift = (class / 10).clamp(0, 30);
    let cls = (ability(item, EF_CLASS) >> cls_shift) & 1;
    let tpos = ability(item, EF_POS);
    if cls == 0 {
        if trans > 5 {
            if tpos != 64 && tpos != 128 && tpos != 192 {
                req.class_ok = false;
            }
        } else {
            req.class_ok = false;
        }
    }
    if class <= 31 && class % 10 != 1 && tpos == 2 {
        req.class_ok = false;
    }
    if n_unique % 10 >= 9 && n_unique < 40 && trans < 6 {
        req.class_ok = false;
    }

    let mut lvl = ability(item, EF_LEVEL);
    let mut str_req = ability(item, EF_REQ_STR);
    let mut spt = ability(item, EF_REQ_INT);
    let mut agi = ability(item, EF_REQ_DEX);
    let mut con = ability(item, EF_REQ_CON);
    let wtype = ability(item, EF_WTYPE);

    scale_offhand_reqs(pos, wtype, &mut lvl, &mut str_req, &mut spt, &mut agi, &mut con);

    if (score.level as i32) >= lvl {
        req.level_ok = true;
    }
    if (score.str_stat as i32) >= str_req {
        req.str_ok = true;
    }
    if (score.int_stat as i32) >= spt {
        req.int_ok = true;
    }
    if (score.dex_stat as i32) >= agi {
        req.dex_ok = true;
    }
    if (score.con_stat as i32) >= con {
        req.con_ok = true;
    }

    1
}

/// AoS `BASE_CanEquip`.
#[allow(clippy::too_many_arguments)]
pub fn can_equip(
    items: &[ItemListEntry],
    item: &Item,
    score: &Score,
    pos: i32,
    class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
    has_soul_limit_skill: bool,
) -> i32 {
    if items.len() < MAX_ITEMLIST {
        return 0;
    }
    can_equip_inner(
        item,
        score,
        pos,
        class,
        base_equip,
        original_face,
        has_soul_limit_skill,
        |it, ty| get_item_ability(items, it, ty),
        |u_idx| items[u_idx].unique as i32,
    )
}

/// SoA `BASE_CanEquip`.
#[allow(clippy::too_many_arguments)]
pub fn can_equip_soa(
    soa: &ItemTableSoA,
    item: &Item,
    score: &Score,
    pos: i32,
    class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
    has_soul_limit_skill: bool,
) -> i32 {
    if soa.meta.len() < MAX_ITEMLIST {
        return 0;
    }
    can_equip_inner(
        item,
        score,
        pos,
        class,
        base_equip,
        original_face,
        has_soul_limit_skill,
        |it, ty| soa.get_item_ability(it, ty),
        |u_idx| soa.meta[u_idx].unique as i32,
    )
}

/// AoS `BASE_CanEquip_RecvRes`.
#[allow(clippy::too_many_arguments)]
pub fn can_equip_recv_res(
    items: &[ItemListEntry],
    req: &mut EquipReq,
    item: &Item,
    score: &Score,
    pos: i32,
    class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
) -> i32 {
    if items.len() < MAX_ITEMLIST {
        *req = EquipReq::default();
        return 0;
    }
    can_equip_recv_res_inner(
        req,
        item,
        score,
        pos,
        class,
        base_equip,
        original_face,
        |it, ty| get_item_ability(items, it, ty),
        |u_idx| items[u_idx].unique as i32,
    )
}

/// SoA `BASE_CanEquip_RecvRes`.
#[allow(clippy::too_many_arguments)]
pub fn can_equip_recv_res_soa(
    soa: &ItemTableSoA,
    req: &mut EquipReq,
    item: &Item,
    score: &Score,
    pos: i32,
    class: i32,
    base_equip: &[Item; MAX_EQUIP],
    original_face: i32,
) -> i32 {
    if soa.meta.len() < MAX_ITEMLIST {
        *req = EquipReq::default();
        return 0;
    }
    can_equip_recv_res_inner(
        req,
        item,
        score,
        pos,
        class,
        base_equip,
        original_face,
        |it, ty| soa.get_item_ability(it, ty),
        |u_idx| soa.meta[u_idx].unique as i32,
    )
}

pub use crate::raw_view::{can_equip_raw, can_equip_recv_res_raw};
