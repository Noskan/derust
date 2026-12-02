//! Deterministic combat formulas ported from `server/common/BaseCombat.cpp`.

pub mod batch;
pub mod skill_damage;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Score;

use crate::tables::spell::SpellTable;
use crate::tables::{HitRateTable, MAX_SKILLINDEX};

/// Computes effective movement speed clamped to `1..=7` (`BASE_GetSpeed`).
#[must_use]
#[inline]
pub const fn get_speed(score: &Score) -> i32 {
    let mut run = (score.attack_run & 0x0F) as i32;
    if run < 1 {
        run = 1;
    }
    if run > 7 {
        run = 7;
    }
    run
}

/// Computes randomized physical damage given attack `dam`, defender `ac`, and `combat` tier (`BASE_GetDamage`).
///
/// ```rust
/// use dbsrv_core::prng::W2Rng;
/// use tmsrv_core::combat::get_damage;
/// let mut rng = W2Rng::new(1);
/// assert!(get_damage(500, 200, 10, &mut rng) >= 1);
/// ```
#[must_use]
#[inline]
pub fn get_damage(dam: i32, ac: i32, mut combat: i32, rng: &mut W2Rng) -> i32 {
    let mut tdam = i64::from(dam) - i64::from(ac / 2);
    combat /= 2;
    if combat > 7 {
        combat = 7;
    }
    let delta = 12 - combat;
    let rnd = (i32::from(rng.next_u16()) % delta) + combat + 99;
    tdam = (i64::from(rnd) * tdam) / 100;
    if tdam < -50 {
        tdam = 0;
    } else if (-50..0).contains(&tdam) {
        tdam += 50;
        tdam /= 7;
    } else if (0..=50).contains(&tdam) {
        tdam = (5 * tdam) / 4;
        tdam += 7;
    }
    if tdam <= 0 {
        tdam = 1;
    }
    tdam as i32
}

/// Computes randomized base skill damage given `dam`, defender `ac`, and `combat` tier (`BASE_GetSkillDamage`).
#[must_use]
#[inline]
pub fn get_skill_damage_raw(dam: i32, ac: i32, mut combat: i32, rng: &mut W2Rng) -> i32 {
    let mut tdam = dam - (ac / 2);
    if combat > 15 {
        combat = 15;
    }
    let delta = 21 - combat;
    let rnd = (i32::from(rng.next_u16()) % delta) + combat + 90;
    tdam = tdam.wrapping_mul(rnd) / 100;
    if tdam < -50 {
        tdam = 0;
    } else if tdam > -50 && tdam < 0 {
        tdam += 50;
        tdam /= 10;
    } else if (0..=45).contains(&tdam) {
        tdam = (5 * tdam) / 4;
        tdam += 5;
    }
    if tdam <= 0 {
        tdam = 1;
    }
    tdam
}

/// Computes mana cost after mastery scaling and `save_mana` percent reduction (`BASE_GetManaSpent`).
///
/// Guards against out-of-range `skill_num` (returns `0`), fixing unchecked `g_pSpell[SkillNumber]` reads.
#[must_use]
#[inline]
pub fn get_mana_spent(spells: &SpellTable, skill_num: i32, save_mana: i32, special: i32) -> i32 {
    let Some(spell) = spells.get(skill_num) else {
        return 0;
    };
    let mana = spell.mana_spent * (special / 2 + 100) / 100;
    (100 - save_mana) * mana / 100
}

/// Computes melee hit rate clamped to `40..=95`, fixing integer divide-by-zero when
/// `att.dex_stat == 0 && def.dex_stat == 1` (`BaseCombat.cpp:1886`).
#[must_use]
#[inline]
pub fn get_hit_rate(att: &Score, def: &Score) -> i32 {
    if def.dex_stat == 0 || def.level == 0 {
        return 95;
    }
    if att.dex_stat < 0 || def.dex_stat < 0 || att.level < 0 || def.level < 0 {
        return 0;
    }
    let att_dex = i32::from(att.dex_stat);
    let def_dex = i32::from(def.dex_stat);
    let att_lvl = i32::from(att.level);
    let def_lvl = i32::from(def.level);
    let denom = def_dex / 2 + att_dex;
    if denom <= 0 {
        return 95;
    }
    let part_a = (60 * att_dex) / denom;
    let part_b = (100 * (def_lvl + att_lvl)) / def_lvl;
    let rate = (part_b * part_a) / 100;
    rate.clamp(40, 95)
}

/// Computes mastery skill damage rate clamped to `0..=200` (`BASE_GetDamageRate`).
#[must_use]
#[inline]
pub fn get_damage_rate(att: &Score, skill: i32) -> i32 {
    let rate = skill + i32::from(att.special[0]);
    rate.clamp(0, 200)
}

/// Computes attacker accuracy percentage clamped to `50..=100` (`BASE_GetAccuracyRate`).
#[must_use]
#[inline]
pub fn get_accuracy_rate(att: &Score) -> i32 {
    let ret = i32::from(att.dex_stat) / 2 + 50;
    ret.min(100)
}

/// Evaluates double-hit (`bit 0`) and critical-hit (`bit 1`) flags and updates sync counters (`BASE_GetDoubleCritical`).
///
/// Returns `(accepted, double_crit_mask)` where `accepted == false` indicates client/server counter desync.
pub fn get_double_critical(
    mob: &Mob,
    hit_rates: &HitRateTable,
    s_progress: Option<&mut u16>,
    c_progress: &mut u16,
) -> (bool, u8) {
    if *c_progress >= 1024 {
        *c_progress %= 1024;
    }
    let hit_value = [
        100 * (((i32::from(mob.current_score.attack_run)) >> 4) - 5),
        4 * i32::from(mob.critical),
    ];

    let mut s_prog = s_progress;
    if let Some(sp) = s_prog.as_deref_mut() {
        if *sp >= 1024 {
            *sp %= 1024;
        }
        if *sp != *c_progress {
            if *sp > *c_progress {
                *c_progress = *sp;
            } else {
                if *sp + 5 < *c_progress {
                    *c_progress = *sp;
                    return (false, 0);
                }
                *sp = *c_progress;
            }
        }
    }

    let value = hit_rates.get(usize::from(*c_progress));
    let mut mask = 0u8;
    if value < hit_value[0] {
        mask |= 1;
    }
    if 1000 - value < hit_value[1] {
        mask |= 2;
    }

    if let Some(sp) = s_prog {
        *sp = sp.wrapping_add(1);
    }
    *c_progress = c_progress.wrapping_add(1);
    (true, mask)
}

/// Clamps `skill_num` validation to `0..MAX_SKILLINDEX`.
#[must_use]
#[inline]
pub const fn is_valid_combat_skill(skill_num: i32) -> bool {
    skill_num >= 0 && (skill_num as usize) < MAX_SKILLINDEX
}
