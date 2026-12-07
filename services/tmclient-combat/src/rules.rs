//! Tactical combat rules: skill delay, safe mastery lookup, weapon damage, swing colors, and belt cycling.

use tmclient_common::effects::EF_DAMAGE;
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_sanc::get_item_sanc;
use tmclient_common::item_soa::ItemTableSoA;
use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, Mob};
use tmclient_common::world::get_distance;

use crate::arena_soa::CombatSceneState;

/// Computes effective skill cooldown in seconds (`Delay >= 1`) after `+9` set and `DilpunchJewel`.
///
/// # Examples
/// ```
/// use tmclient_combat::rules::effective_skill_delay;
///
/// assert_eq!(effective_skill_delay(3, 9, true), 1);
/// assert_eq!(effective_skill_delay(1, 11, true), 1);
/// ```
#[inline]
#[must_use]
pub const fn effective_skill_delay(base_delay: i32, my_sanc: i32, dilpunch_jewel: bool) -> u32 {
    let mut d = base_delay;
    if my_sanc >= 9 && d >= 2 {
        d -= 1;
    }
    if dilpunch_jewel {
        d -= 1;
    }
    if d < 1 {
        d = 1;
    }
    d as u32
}

/// Safely resolves mastery/level `Special` points for `skill_idx`, fixing Bug #15 OOB `Special[..]`.
#[inline]
#[must_use]
pub fn skill_special_points(skill_idx: u8, caster_level: i16, mob: &Mob) -> i32 {
    let sk = i32::from(skill_idx);
    if sk < 96 {
        let slot = ((sk - 24 * i32::from(mob.class)) / 8 + 1).clamp(0, 3) as usize;
        i32::from(mob.current_score.special[slot])
    } else {
        i32::from(caster_level)
    }
}

/// Evaluates dual-wield weapon damage (`TMFieldScene::GetWeaponDamage`), fixing negative `sIndex` OOB.
///
/// # Examples
/// ```
/// use tmclient_combat::rules::compute_weapon_damage;
/// use tmclient_common::types::{ItemListEntry, MAX_ITEMLIST, Mob};
///
/// let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
/// let mut mob = Mob::default();
/// mob.equip[6].index = -1; // previously OOB in legacy C++!
/// assert_eq!(compute_weapon_damage(&mob, &items, None), 0);
/// ```
#[must_use]
pub fn compute_weapon_damage(mob: &Mob, items: &[ItemListEntry], soa: Option<&ItemTableSoA>) -> i32 {
    let eq6 = &mob.equip[6];
    let eq7 = &mob.equip[7];
    let (w1, mut w2) = if let Some(s) = soa {
        (s.get_item_ability(eq6, EF_DAMAGE), s.get_item_ability(eq7, EF_DAMAGE))
    } else {
        (
            get_item_ability(items, eq6, EF_DAMAGE),
            get_item_ability(items, eq7, EF_DAMAGE),
        )
    };

    let idx1 = i32::from(eq6.index);
    let idx2 = i32::from(eq7.index);
    let in1 = idx1 >= 0 && (idx1 as usize) < MAX_ITEMLIST && (idx1 as usize) < items.len();
    let in2 = idx2 >= 0 && (idx2 as usize) < MAX_ITEMLIST && (idx2 as usize) < items.len();

    let t1 = if in1 { i32::from(items[idx1 as usize].unique) } else { 0 };
    let t2 = if in2 { i32::from(items[idx2 as usize].unique) } else { 0 };

    if t1 == 47 && t2 == 45 {
        w2 = 0;
    }
    let mut dmg = if w1 <= w2 { w2 + w1 / 3 } else { w1 + w2 / 3 };

    let pos1 = if in1 { i32::from(items[idx1 as usize].pos) } else { 0 };
    if in1 && (pos1 == 64 || pos1 == 192) && t1 != 44 && t2 != 47 && get_item_sanc(eq6) >= 9 && t1 != 47 {
        dmg += 40;
    }

    let pos2 = if in2 { i32::from(items[idx2 as usize].pos) } else { 0 };
    if in2 && (pos2 == 64 || pos2 == 192) && t1 != 44 && t2 != 47 && get_item_sanc(eq7) >= 9 && t2 != 44 {
        dmg += 40;
    }
    dmg
}

/// Rotates the active auto-skill belt slot (`TMFieldScene::IncSkillSel`, `TMFieldScene_Combat.cpp:2358-2421`).
pub fn inc_skill_sel(state: &mut CombatSceneState) {
    if state.auto_attack != 1 {
        return;
    }
    let vis = i32::from(state.belt3_visible);
    let n_max = if state.belt3_visible { 20 } else { 10 };
    let n_base = n_max - state.auto_skill_num;
    let n_back = i32::from(state.select_short_skill);

    let mut sel = n_back;
    if sel < n_base {
        sel = n_base;
    } else {
        sel += 1;
        if sel >= n_max {
            sel = n_base;
        }
    }

    let belt_has = |slot: i32| -> bool {
        let local = slot - 10 * vis;
        if !(0..10).contains(&local) {
            return false;
        }
        if state.belt3_visible {
            state.belt3_has_item[local as usize]
        } else {
            state.belt2_has_item[local as usize]
        }
    };

    let mut found = belt_has(sel);
    if !found {
        let mut n_start = sel + 1;
        if n_start >= n_max {
            n_start = n_base;
        }
        for i in n_start..n_max {
            if belt_has(i) {
                sel = i;
                found = true;
                break;
            }
        }
    }
    if !found {
        sel = n_back;
        if !belt_has(sel) {
            state.select_short_skill = sel as i8;
            return;
        }
    }
    state.select_short_skill = sel as i8;

    for j in 0..10usize {
        if state.belt2_has_item[j] {
            state.belt2_tex_set[j] = if (j as i32) == sel { 200 } else { 199 };
        }
        if state.belt3_has_item[j] {
            state.belt3_tex_set[j] = if (j as i32 + 10) == sel { 200 } else { 199 };
        }
    }
}

/// Computes the greedy step-closer destination within `max_range` (`ApproachTarget` inner loop).
#[must_use]
pub fn approach_target_coords(
    mut move_sx: i32,
    mut move_sy: i32,
    tx: i32,
    ty: i32,
    max_range: i32,
) -> Option<[i32; 2]> {
    let mut dist = get_distance(move_sx, move_sy, tx, ty);
    let plus_x = if move_sx > tx { -1 } else { 1 };
    let plus_y = if move_sy > ty { -1 } else { 1 };
    let mut steps = 0;
    while dist > max_range {
        if steps > 500 {
            return None;
        }
        if move_sx != tx {
            move_sx += plus_x;
        }
        if move_sy != ty {
            move_sy += plus_y;
        }
        dist = get_distance(move_sx, move_sy, tx, ty);
        steps += 1;
    }
    Some([move_sx, move_sy])
}

/// Player skill swing texture table (`dwTextureIndex[0..101]`, `2494-2514`).
const SKILL_SWING_TEX: [u32; 101] = [
    1, 5, 3, 5, 1, 5, 5, 5, 4, 0, 5, 0, 0, 5, 5, 5, 2, 2, 4, 1, 3, 2, 4, 5, 1, 5, 3, 1, 5, 5, 5, 5, 3, 1, 1, 3, 1, 0,
    0, 5, 2, 0, 5, 1, 1, 5, 1, 5, 0, 0, 1, 1, 0, 1, 5, 5, 1, 0, 3, 0, 0, 0, 5, 5, 2, 5, 2, 5, 0, 5, 5, 5, 0, 2, 1, 0,
    2, 1, 5, 5, 5, 2, 3, 2, 3, 5, 5, 5, 0, 5, 1, 2, 5, 5, 5, 5, 1, 5, 5, 5, 5,
];

/// Resolves `(sw_texture_index, hide_swing)` for `TMFieldScene::SetSkillColor`.
#[must_use]
pub fn resolve_skill_swing_color(
    attacker_id: u32,
    attacker_head_index: i16,
    skill_idx: i8,
    music_index: i32,
) -> Option<(u32, bool)> {
    if attacker_id > 0 && attacker_id < 1000 {
        let tex = if skill_idx >= 0 {
            SKILL_SWING_TEX.get(skill_idx as usize).copied().unwrap_or(0) + 216
        } else {
            221
        };
        return Some((tex, skill_idx == 75));
    }
    let tex = match music_index {
        2 => 222,
        3 | 6 | 8 => 221,
        4 => 223,
        5 | 7 => match attacker_head_index {
            287 => 226,
            283 => 227,
            175 => 228,
            _ => 224,
        },
        9 => {
            if attacker_head_index == 175 {
                228
            } else {
                225
            }
        }
        _ => return None,
    };
    Some((tex, false))
}

/// Marks `scene` to run `GetItemFromGround(dwServerTime)` on the Humble View and returns `0`.
#[inline]
pub fn fallback_ground(scene: &mut CombatSceneState) -> i32 {
    scene.try_get_item_from_ground = true;
    0
}
