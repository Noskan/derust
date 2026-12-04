//! Item bonus generation and extraction secondary rolls (`ItemSpawnSystem.cpp::SetItemBonus`, `SetItemBonus2`).

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;

use crate::items::ability::{get_item_ability, get_item_ability_soa};
use crate::items::sanc::{get_item_sanc, set_item_sanc};
use crate::tables::MAX_ITEMLIST;
use crate::tables::effects::{EF_DAMAGE, EF_SANC};
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::{
    BONUS_TYPE, BONUS_VALUE, BONUS_VALUE2, BONUS_VALUE3, BONUS_VALUE4, BONUS_VALUE5, EF_GRADE0, EF_GRADE5,
};

/// Result global drop-level diagnostics (`g_dLevel`, `g_dLevel1`, `g_dLevel2`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BonusLevelDiag {
    pub d_level: i32,
    pub d_level1: i32,
    pub d_level2: i32,
}

#[inline]
fn roll_first_attr(n_pos: i32, n_unique: i32, v34: i32) -> (u8, i32, i32) {
    match (n_pos, n_unique != 44 && n_unique != 47, v34) {
        (2, _, 0) => (26, 3, 0),
        (2, _, 1) => (60, 2, 0),
        (4 | 8, _, _) => (71, 10, 1),
        (16, _, _) => (72, 5, 0),
        (32, _, _) => (73, 6, -1),
        (64 | 192, true, 0) => (26, 3, 1),
        (64 | 192, true, 1) => (2, 9, -1),
        (64 | 192, true, 2) => (74, 3, 0),
        (64 | 192, false, 0) => (60, 4, -1),
        (64 | 192, false, 1) => (74, 3, 1),
        _ => (59, 0, 0),
    }
}

#[inline]
fn roll_second_attr(n_pos: i32, n_unique: i32, v32: i32) -> (u8, i32, i32) {
    match (n_pos, n_unique != 44 && n_unique != 47, v32) {
        (2, _, 0) => (4, 10, 0),
        (2, _, 1) => (3, 5, -1),
        (4 | 8, _, 0) | (16 | 32, _, 0) => (60, 2, -1),
        (4 | 8 | 16, _, 1) => (2, 6, -1),
        (4 | 8, _, 2) => (3, 5, -1),
        (16, _, 2) | (32, _, 1) => (74, 3, 0),
        (16, _, 3) => (54, 3, 0),
        (64 | 128 | 192, true, 0) => (26, 3, 1),
        (64 | 128 | 192, true, 1) => (2, 9, -1),
        (64 | 128 | 192, true, 2) => (74, 3, 1),
        (64 | 128 | 192, false, 0) => (60, 4, -1),
        (64 | 128 | 192, false, 1) => (74, 3, 1),
        _ => (59, 0, 0),
    }
}

#[inline]
fn roll_tier_value(lvdif: i32, r: i32) -> i32 {
    let idx = usize::try_from(lvdif).ok().filter(|&v| v <= 3).unwrap_or(4);
    const CUTS: [[(i32, i32); 4]; 5] = [
        [(2, 4), (6, 3), (24, 2), (55, 1)],
        [(1, 5), (5, 4), (24, 3), (65, 2)],
        [(2, 5), (16, 4), (60, 3), (100, 2)],
        [(2, 6), (9, 5), (45, 4), (75, 3)],
        [(2, 7), (10, 6), (30, 5), (75, 4)],
    ];
    const TAILS: [i32; 5] = [0, 1, 2, 2, 3];
    for &(bound, val) in &CUTS[idx] {
        if r < bound {
            return val;
        }
    }
    TAILS[idx]
}

#[inline]
fn upgrade_sanc_by_grade(add2: i32, v21: i32) -> u8 {
    match (add2, v21) {
        (3, 0..=29) => 3,
        (4, 0..=9) => 4,
        (4, 10..=39) => 3,
        (5, 0..=9) => 5,
        (5, 10..=29) => 4,
        (5, 30..=59) => 3,
        (6, 0..=9) => 6,
        (6, 10..=19) => 5,
        (6, 20..=39) => 4,
        (6, 40..=59) => 3,
        (7, 0..=3) => 7,
        (7, 4..=9) => 6,
        (7, 10..=19) => 5,
        (7, 20..=34) => 4,
        (7, 35..=59) => 3,
        _ => 2,
    }
}

#[inline]
fn roll_slot0_effect(dest: &mut Item, rng: &mut W2Rng, lvdif: i32, a3: i32, add2: i32) {
    let mut v26 = i32::from(rng.next_u16()) % 100;
    if a3 != 0 {
        v26 /= 2;
    }
    let (v25, v24, v23, v22) = if lvdif >= 2 { (6, 35, 85, 100) } else { (6, 22, 75, 90) };
    if v26 < v25 {
        dest.effects[0].effect = 43;
        dest.effects[0].value = if add2 > 2 {
            upgrade_sanc_by_grade(add2, i32::from(rng.next_u16()) % 100)
        } else {
            2
        };
    } else if v26 < v24 {
        dest.effects[0].effect = 43;
        dest.effects[0].value = 1;
    } else if v26 < v23 {
        dest.effects[0].effect = 43;
        dest.effects[0].value = 0;
    } else if v26 < v22 {
        let v20 = usize::from(rng.next_u16()) % 10;
        let v19 = BONUS_TYPE[v20] as u8;
        let v18 = usize::from(lvdif >= 1);
        let lo = BONUS_VALUE[v20][v18][0];
        let hi = BONUS_VALUE[v20][v18][1];
        let span = hi + 1 - lo;
        let v14 = (i32::from(rng.next_u16()) % span) + lo;
        dest.effects[0].effect = v19;
        dest.effects[0].value = v14 as u8;
    } else {
        dest.effects[0].effect = 59;
        dest.effects[0].value = (rng.next_u16() & 0x7F) as u8;
    }
}

/// Applies randomized drop bonuses (`ItemSpawnSystem.cpp::SetItemBonus`).
pub fn set_item_bonus(
    dest: &mut Item,
    mut level: i32,
    a3: i32,
    drop_bonus: i32,
    list: &ItemList,
    rng: &mut W2Rng,
    use_soa: bool,
) -> BonusLevelDiag {
    let add_drop_bonus = (drop_bonus / 8).clamp(0, 2);
    let mut add1 = -1i32;
    let mut add2 = -1i32;
    if dest.effects[0].effect >= EF_GRADE0 && dest.effects[0].effect <= EF_GRADE5 {
        add1 = i32::from(dest.effects[0].effect - EF_GRADE0);
        add2 = i32::from(dest.effects[0].value);
        dest.effects[0].effect = 0;
        dest.effects[0].value = 0;
    }
    if a3 == 0 && level >= 210 {
        level -= 47;
    }
    let item_id = i32::from(dest.index);
    let Some(entry) = list.get(item_id) else {
        return BonusLevelDiag::default();
    };
    let (n_unique, n_req_lv, n_pos) = (i32::from(entry.unique), i32::from(entry.req_lvl), i32::from(entry.pos));

    let mut lvdif = if add1 != -1 { add1 } else { (level - n_req_lv + 1) / 25 };
    let d_level = lvdif;
    let p_forc = lvdif >= 4;
    lvdif = lvdif.clamp(0, 3);
    if a3 != 0 && lvdif >= 3 {
        lvdif = 2;
    }

    let (mut d_level1, mut d_level2) = (0, 0);
    if (n_pos & 0xFE) != 0 && dest.effects[0].effect == 0 && n_pos != 128 {
        let mut v35 = i32::from(rng.next_u16()) % 101;
        let v34 = if a3 != 0 {
            v35 % 3
        } else if lvdif == 1 || lvdif == 2 {
            v35 % (6 - add_drop_bonus)
        } else if lvdif >= 3 {
            v35 % 4
        } else {
            v35 % (8 - add_drop_bonus)
        };
        let (v38, v36, v37) = roll_first_attr(n_pos, n_unique, v34);

        let mut v33 = i32::from(rng.next_u16()) % 100;
        if a3 != 0 {
            v33 = 2 * v33 / 3;
        }
        let v32 = if a3 != 0 || lvdif >= 3 {
            v33 % 4
        } else if lvdif == 1 || lvdif == 2 {
            v33 % 6
        } else {
            v33 % 8
        };
        let (v31, v30, v29) = roll_second_attr(n_pos, n_unique, v32);

        v35 = i32::from(rng.next_u16()) % 100;
        let mut v28 = roll_tier_value(lvdif, v35);
        if p_forc && v28 < 4 {
            v28 = 4;
        }
        v28 += v37;
        if a3 != 0 && v28 == 0 {
            v28 = 1;
        }
        if dest.effects[1].effect == 0 {
            if v28 > 0 {
                dest.effects[1].effect = v38;
                dest.effects[1].value = (v36 * v28) as u8;
            } else if n_pos == 32 {
                dest.effects[1].effect = v38;
                dest.effects[1].value = 0;
            } else {
                dest.effects[1].effect = 59;
                dest.effects[1].value = (rng.next_u16() & 0x7F) as u8;
            }
        }
        d_level1 = v28;

        v33 = i32::from(rng.next_u16()) % 100;
        let mut v27 = if lvdif == 0 {
            // Preserves C++ quirk (`ItemSpawnSystem.cpp:749-766`): reuses `v35 >= 2` and maps `v33 < 6` -> 3.
            if v35 >= 2 {
                match v33 {
                    0..=5 => 3,
                    6..=23 => 2,
                    24..=54 => 1,
                    _ => 0,
                }
            } else {
                0
            }
        } else {
            roll_tier_value(lvdif, v33)
        };
        if p_forc && v27 < 3 {
            v27 = 3;
        }
        if a3 != 0 && v27 >= 5 {
            v27 = 4;
        }
        v27 += v29;
        if add_drop_bonus != 0 && v27 == 0 {
            v27 = add_drop_bonus;
        }
        if a3 != 0 && v27 == 0 {
            v27 = 1;
        }
        if dest.effects[2].effect == 0 {
            if v27 > 0 {
                dest.effects[2].effect = v31;
                dest.effects[2].value = (v30 * v27) as u8;
            } else {
                dest.effects[2].effect = 59;
                dest.effects[2].value = (rng.next_u16() & 0x7F) as u8;
            }
        }
        d_level2 = v27;

        if dest.effects[0].effect == 0 {
            roll_slot0_effect(dest, rng, lvdif, a3, add2);
        }
    }

    let static_slice = if use_soa {
        &entry.compact_effects[..usize::from(entry.compact_len)]
    } else {
        &entry.effects[..]
    };
    for st in static_slice {
        match st.effect {
            0x2B => (dest.effects[0].effect, dest.effects[0].value) = (43, st.value as u8),
            0x3D => (dest.effects[0].effect, dest.effects[0].value) = (61, st.value as u8),
            0x4E => {
                let v11 = ((i32::from(rng.next_u16()) % 4) + i32::from(st.value)).min(9);
                (dest.effects[0].effect, dest.effects[0].value) = (78, v11 as u8);
            }
            _ => {}
        }
    }

    let idx = dest.index;
    if matches!(idx, 412 | 413 | 419 | 420 | 753 | 447..=450 | 692..=695) {
        for slot in &mut dest.effects {
            if slot.effect == 0 {
                slot.effect = 59;
                slot.value = rng.next_u16() as u8;
            }
        }
    }
    BonusLevelDiag {
        d_level,
        d_level1,
        d_level2,
    }
}

#[inline]
fn apply_sanc_and_preset(dest: &mut Item, preset: [u8; 4], rng: &mut W2Rng) {
    if dest.effects[0].effect == EF_SANC {
        let mut sanc = get_item_sanc(dest);
        if sanc < 6 {
            sanc = (sanc + i32::from(rng.next_u16() % 2)).min(6);
            let _ = set_item_sanc(dest, sanc, 0);
        }
    } else {
        dest.effects[0].effect = EF_SANC;
        dest.effects[0].value = (rng.next_u16() % 2) as u8;
    }
    dest.effects[1].effect = preset[0];
    dest.effects[1].value = preset[1];
    dest.effects[2].effect = preset[2];
    dest.effects[2].value = preset[3];
}

/// Applies extraction/craft secondary bonus tables (`ItemSpawnSystem.cpp::SetItemBonus2`).
pub fn set_item_bonus2(dest: &mut Item, list: &ItemList, rng: &mut W2Rng, use_soa: bool) {
    let idx = i32::from(dest.index);
    if idx < 0 || (idx as usize) >= MAX_ITEMLIST {
        return;
    }
    let n_pos = list.get(idx).map_or(0, |e| i32::from(e.pos));
    match n_pos {
        2 => apply_sanc_and_preset(dest, BONUS_VALUE3[usize::from(rng.next_u16()) % 25], rng),
        4 | 8 => apply_sanc_and_preset(dest, BONUS_VALUE2[usize::from(rng.next_u16()) % 48], rng),
        16 => apply_sanc_and_preset(dest, BONUS_VALUE4[usize::from(rng.next_u16()) % 30], rng),
        32 => {
            apply_sanc_and_preset(dest, BONUS_VALUE5[usize::from(rng.next_u16()) % 30], rng);
            let ab = |it: &Item| {
                if use_soa {
                    get_item_ability_soa(it, EF_DAMAGE, list)
                } else {
                    get_item_ability(it, EF_DAMAGE, list)
                }
            };
            for slot in 1..=2 {
                if dest.effects[slot].effect == EF_DAMAGE {
                    let dmg = ab(dest);
                    if dmg > 30 {
                        let excess = dmg - 30;
                        let cur = i32::from(dest.effects[slot].value);
                        dest.effects[slot].value = if cur < excess { 0 } else { (cur - excess) as u8 };
                    }
                }
            }
        }
        _ => {}
    }
}
