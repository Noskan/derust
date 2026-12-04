//! Crafting & upgrade combination recipe matchers (`GetFunc.cpp:32-563`).

use dbsrv_core::protocol::types::Item;

use crate::items::ability::get_item_ability;
use crate::items::sanc::get_item_sanc;
use crate::items::stack::get_item_amount;
use crate::loaders::settings::CompRateConfig;
use crate::tables::effects::{EF_ITEMLEVEL, EF_ITEMTYPE, EF_MOBTYPE, EF_POS};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};
use crate::tables::{MAX_COMBINE, MAX_ITEMLIST, REF_10, REF_15};

#[inline]
fn has_blocker_item(items: &[Item; MAX_COMBINE]) -> bool {
    items.iter().any(|it| it.index == 747)
}

#[inline]
fn all_indices_in_range(items: &[Item; MAX_COMBINE], count: usize, min_idx: i16) -> bool {
    items
        .iter()
        .take(count)
        .all(|it| it.index >= min_idx && (it.index as usize) < MAX_ITEMLIST)
}

/// Ancient weapon/armor combination rate (`GetFunc.cpp::GetMatchCombine`).
#[must_use]
pub fn match_combine(items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
    if has_blocker_item(items) {
        return 0;
    }
    let target = i32::from(items[0].index);
    let stone = i32::from(items[1].index);
    if target <= 0 || target >= MAX_ITEMLIST as i32 || stone <= 0 || stone >= MAX_ITEMLIST as i32 {
        return 0;
    }
    let Some(t_entry) = list.get(target) else {
        return 0;
    };
    if t_entry.unique < 41 || t_entry.unique > 49 || t_entry.extra <= 0 {
        return 0;
    }
    if get_item_ability(&items[0], EF_MOBTYPE, list) == 3 {
        return 0;
    }

    let mut rate = 1;
    let il1 = get_item_ability(&items[0], EF_ITEMLEVEL, list);
    for it in items.iter().skip(2) {
        let idx = it.index as usize;
        if it.index <= 0 || idx >= MAX_ITEMLIST {
            continue;
        }
        if get_item_ability(it, EF_POS, list) == 0 {
            return 0;
        }
        if il1 > get_item_ability(it, EF_ITEMLEVEL, list) {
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

/// Ehre recipe matcher (`GetFunc.cpp::GetMatchCombineEhre`, returns `0..=8`).
#[must_use]
pub fn match_combine_ehre(items: &[Item; MAX_COMBINE]) -> i32 {
    if has_blocker_item(items) || !all_indices_in_range(items, MAX_COMBINE, 0) {
        return 0;
    }
    let i0 = items[0].index;
    let i1 = items[1].index;
    let i2 = items[2].index;
    if i0 == 697 && i1 == 697 && get_item_sanc(&items[2]) >= 9 && i2 != 3338 {
        1
    } else if (5110..=5133).contains(&i0)
        && (5110..=5133).contains(&i1)
        && i2 == 413
        && get_item_amount(&items[2]) >= 10
    {
        2
    } else if (661..=663).contains(&i0) && (661..=663).contains(&i1) && i2 == 633 && get_item_sanc(&items[2]) >= 9 {
        3
    } else if (661..=663).contains(&i0) && (661..=663).contains(&i1) && i2 == 3464 && get_item_sanc(&items[2]) >= 9 {
        4
    } else if i0 == 697 && i1 == 697 && i2 == 3338 && get_item_sanc(&items[2]) <= 8 {
        5
    } else if (2360..=2389).contains(&i0) && (4190..=4199).contains(&i1) {
        6
    } else if (2360..=2389).contains(&i0) && i1 == 4899 {
        7
    } else if (2441..=2444).contains(&i0) && (2441..=2444).contains(&i1) && (2441..=2444).contains(&i2) {
        8
    } else {
        0
    }
}

/// Tiny arch Ancient bonus-transfer matcher (`GetFunc.cpp::GetMatchCombineTiny`).
#[must_use]
pub fn match_combine_tiny(items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
    if has_blocker_item(items) || !all_indices_in_range(items, 3, 1) {
        return 0;
    }
    let Some(arch) = list.get(i32::from(items[0].index)) else {
        return 0;
    };
    let Some(donor) = list.get(i32::from(items[1].index)) else {
        return 0;
    };
    if get_item_ability(&items[0], EF_MOBTYPE, list) != i32::from(CLASS_MASTER_ARCH)
        || get_item_ability(&items[0], EF_ITEMLEVEL, list) != 6
        || arch.pos == 0
        || (arch.pos & 0x3F) != 0
    {
        return 0;
    }
    if donor.unique / 10 < 4
        || get_item_ability(&items[1], EF_ITEMLEVEL, list) != 6
        || (arch.unique != donor.unique && !(arch.unique == 45 && donor.unique == 48))
        || arch.pos != donor.pos
    {
        return 0;
    }
    for it in &items[..3] {
        if get_item_sanc(it) < 9 || list.get(i32::from(it.index)).is_none_or(|e| e.pos == 0) {
            return 0;
        }
    }
    comp.tiny_base + get_item_ability(&items[1], EF_ITEMLEVEL, list) * 5
}

/// Shany core-stone matcher (`GetFunc.cpp::GetMatchCombineShany`).
#[must_use]
pub fn match_combine_shany(items: &[Item; MAX_COMBINE]) -> i32 {
    if has_blocker_item(items) || !all_indices_in_range(items, 7, 1) {
        return 0;
    }
    if ((items[0].index != 540 && items[0].index != 541) || get_item_sanc(&items[0]) < 9)
        || ((items[1].index != 540 && items[1].index != 541) || get_item_sanc(&items[1]) < 9)
        || (items[2].index != 540 && items[2].index != 541 && items[2].index != 633)
        || items[3..7].iter().any(|it| it.index != 413)
    {
        return 0;
    }
    1
}

/// Ailyn armor/weapon upgrade matcher (`GetFunc.cpp::GetMatchCombineAilyn`).
#[must_use]
pub fn match_combine_ailyn(items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
    if has_blocker_item(items) || !all_indices_in_range(items, 7, 1) || items[0].index != items[1].index {
        return 0;
    }
    let Some(entry0) = list.get(i32::from(items[0].index)) else {
        return 0;
    };
    if items[2].index != 1774 || !matches!(entry0.pos, 2 | 4 | 8 | 16 | 32 | 64 | 128 | 192) {
        return 0;
    }
    let mut rate = 1;
    let expected = match entry0.grade {
        5 => Some(2441i16),
        6 => Some(2442),
        7 => Some(2443),
        8 => Some(2444),
        _ => None,
    };
    for it in &items[3..7] {
        if it.index == 0 {
            continue;
        }
        let target_idx = expected.unwrap_or(items[3].index);
        if it.index != target_idx {
            return 0;
        }
        rate += comp.ailyn_base;
    }
    rate
}

/// Agatha arch stone-transfer matcher (`GetFunc.cpp::GetMatchCombineAgatha`).
#[must_use]
pub fn match_combine_agatha(items: &[Item; MAX_COMBINE], list: &ItemList, comp: &CompRateConfig) -> i32 {
    if has_blocker_item(items) || !all_indices_in_range(items, 6, 1) {
        return 0;
    }
    if get_item_ability(&items[0], EF_MOBTYPE, list) != i32::from(CLASS_MASTER_ARCH) {
        return 0;
    }
    let donor_type = get_item_ability(&items[1], EF_ITEMTYPE, list);
    if donor_type != i32::from(CLASS_MASTER_MORTAL) && donor_type != 0 {
        return 0;
    }
    let il1 = get_item_ability(&items[1], EF_ITEMLEVEL, list);
    let Some(e0) = list.get(i32::from(items[0].index)) else {
        return 0;
    };
    let Some(e1) = list.get(i32::from(items[1].index)) else {
        return 0;
    };
    if il1 < 4
        || e0.pos != e1.pos
        || get_item_sanc(&items[0]) < 9
        || get_item_sanc(&items[1]) < 9
        || items[2..6].iter().any(|it| it.index != 3140)
    {
        return 0;
    }
    comp.agatha_base + i32::from(e1.grade) * 5 + if il1 == 5 { 30 } else { 1 }
}

/// Odin celestial/runes recipe matcher (`GetFunc.cpp::GetMatchCombineOdin`, returns `0..=11`).
#[must_use]
pub fn match_combine_odin(items: &[Item; MAX_COMBINE], list: &ItemList) -> i32 {
    if has_blocker_item(items) || !all_indices_in_range(items, MAX_COMBINE, 0) {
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
    let e1 = list.get(i32::from(idx[1]));
    let e2 = list.get(i32::from(idx[2]));

    if e1.is_some_and(|e| idx[0] == e.extra)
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
        && is_stone(idx[3])
        && is_stone(idx[4])
        && is_stone(idx[5])
        && is_stone(idx[6])
        && e2.is_some_and(|e| matches!(e.pos, 2 | 4 | 8 | 16 | 32 | 64 | 128 | 192))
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

/// Alchemy combination matcher (`GetFunc.cpp::GetMatchCombineAlquimia`, returns `-1..=9`).
#[must_use]
pub fn match_combine_alquimia(items: &[Item; MAX_COMBINE]) -> i32 {
    if has_blocker_item(items) {
        return 0;
    }
    if !all_indices_in_range(items, MAX_COMBINE, 0) {
        return -1;
    }
    let idx: [i16; 4] = [items[0].index, items[1].index, items[2].index, items[3].index];
    match idx {
        [413, 2441, 2442, _] => 0,
        [413, 2443, 2442, _] => 1,
        [4127, 4127, 4127, _] => 2,
        [4127, 4127, 697, _] => 3,
        [412, 2441, 2444, _] => 4,
        [412, 2444, 2443, _] => 5,
        [612, 2441, 2442, _] if get_item_sanc(&items[0]) >= 9 => 6,
        [612, 613, 614, 615] => 7,
        [614, 2443, 2444, _] if get_item_sanc(&items[0]) >= 9 => 8,
        [615, 697, 697, 697] if get_item_sanc(&items[0]) >= 9 => 9,
        _ => -1,
    }
}
