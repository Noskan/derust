//! Affect buff pass 1 and pass 2 for `BASE_GetCurrentScore` (`BaseCombat.cpp:959-1604`).

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::Affect;

use crate::items::ability::get_item_ability;
use crate::tables::effects::EF_WTYPE;
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, RSV_BLOCK, RSV_DRAIN, RSV_FROST, RSV_HASTE, RSV_HIDE, RSV_PARRY,
};
use crate::tables::{MAX_DAMAGE, MAX_DAMAGE_MG, MAX_HP, MAX_LEVEL, MAX_MP};

use super::CurrentScoreOut;
use super::trans_mount::{apply_soul_stats, apply_transformation};

/// Mutable intermediate state tracked during affect passes inside `get_current_score`.
pub struct ScoreWork<'a> {
    pub mob: &'a mut Mob,
    pub extra: &'a MobExtra,
    pub out: &'a mut CurrentScoreOut,
    pub special2: i32,
    pub special3: i32,
    pub magic: i32,
    pub run: i32,
    pub att: i32,
    pub critical: i32,
    pub damage_multi: i32,
    pub att_bonus: i32,
    pub run_bonus: i32,
    pub resist: [i32; 4],
}

/// Executes Affect Pass 1 (`Types 1..=42` including Trans, Soul, ForceDamage, ExpBonus).
pub fn run_affect_pass1(w: &mut ScoreWork<'_>, affects: &[Affect], wtype6: i32) {
    for aff in affects {
        if aff.kind == 0 {
            continue;
        }
        let value = i32::from(aff.level);
        let level = i32::from(aff.value);
        match aff.kind {
            1 => {
                w.run -= value;
                w.att -= 30;
                if w.mob.equip[0].index > 50 {
                    w.mob.current_score.int_stat -= 40;
                }
            }
            2 => {
                w.run += value;
                w.mob.rsv |= RSV_HASTE;
            }
            3 => {
                let tval = if w.mob.equip[0].index < 50 {
                    value / 2
                } else {
                    value - 10
                };
                for r in &mut w.resist {
                    *r -= tval;
                }
            }
            4 => {
                w.damage_multi += 4;
                w.mob.current_score.damage += 30;
                w.magic += 5;
            }
            5 => {
                let f = (100 - value) as f32 / 100.0f32;
                w.mob.current_score.dex_stat = ((i32::from(w.mob.current_score.dex_stat) as f32) * f) as i16;
            }
            6 => {
                let f = (value + 100) as f32 / 100.0f32;
                w.mob.current_score.dex_stat = ((i32::from(w.mob.current_score.dex_stat) as f32) * f) as i16;
            }
            7 => {
                let tmp = level / 10 + 10;
                w.att -= tmp;
                if w.mob.equip[0].index > 50 {
                    w.mob.current_score.int_stat -= (tmp + 10) as i16;
                }
            }
            9 => {
                let mut add = (level * 5 / 20 + value) * 3 / 2;
                w.damage_multi += 5;
                if w.mob.class == 1 && (w.mob.learned_skill[0] & 0x80000) != 0 {
                    add *= 3;
                    w.damage_multi += 10;
                }
                w.mob.current_score.damage += add;
            }
            10 => w.mob.current_score.damage -= level / 5 + value,
            11 => w.mob.current_score.ac += level / 3 + value,
            12 => {
                let f = (100 - value) as f32 / 100.0f32;
                w.mob.current_score.ac = ((w.mob.current_score.ac as f32) * f) as i32;
            }
            13 => {
                w.damage_multi += level / 10 + value;
                w.mob.current_score.max_hp = w.mob.current_score.max_hp * 9 / 10;
            }
            14 => {
                let mut v = level * 3 / 4 + value;
                if w.extra.class_master != CLASS_MASTER_ARCH && w.extra.class_master != CLASS_MASTER_MORTAL {
                    v *= 3;
                }
                w.mob.current_score.max_hp += v * 2;
                w.mob.current_score.con_stat += v as i16;
            }
            15 => {
                let v = level / 10 + value;
                for sp in &mut w.mob.current_score.special {
                    *sp = (i32::from(*sp) + v).min(400) as i16;
                }
            }
            16 => apply_transformation(
                w.mob,
                w.extra,
                value,
                level,
                w.special3,
                &mut w.critical,
                &mut w.damage_multi,
                &mut w.resist,
                &mut w.att_bonus,
                &mut w.run_bonus,
            ),
            42 => {
                let eff_lvl =
                    if w.extra.class_master != CLASS_MASTER_ARCH && w.extra.class_master != CLASS_MASTER_MORTAL {
                        i32::from(w.mob.current_score.level) + MAX_LEVEL
                    } else {
                        i32::from(w.mob.current_score.level)
                    };
                let mana = w.mob.current_score.max_mp / 5 + ((eff_lvl + level) / 2);
                w.mob.current_score.max_hp += mana;
                w.mob.current_score.max_mp -= mana;
            }
            19 => w.mob.rsv |= RSV_BLOCK,
            21 => {
                w.mob.current_score.ac -= level / 3 + 10;
                w.damage_multi += level / 10 + value;
            }
            24 => w.mob.current_score.ac += w.mob.current_score.ac / 4 + value,
            25 => {
                let mut add = (value + level / 4) / 10;
                if level >= 255 {
                    add += 20;
                }
                w.resist[1] += add;
                w.resist[2] += add;
                w.resist[3] += add;
            }
            26 => w.mob.rsv |= RSV_PARRY,
            27 if wtype6 == 101 => w.mob.rsv |= RSV_FROST,
            28 => w.mob.rsv |= RSV_HIDE,
            36 if wtype6 == 41 => w.mob.rsv |= RSV_DRAIN,
            29 => apply_soul_stats(w.mob, w.extra),
            30 => w.out.force_mob_damage += level,
            37 => w.out.force_damage += w.special2,
            31 => w.mob.current_score.ac += level / 2 + value,
            38 => {
                let mana = w.mob.current_score.max_mp / 2;
                w.mob.current_score.max_hp += mana;
                w.mob.current_score.max_mp -= mana;
            }
            39 => w.out.exp_bonus += 100,
            _ => {}
        }
    }
}

/// Resolves weapon type in slot 6 for `Type == 27/36` checks inside Affect Pass 1.
#[inline]
pub fn weapon6_type(mob: &Mob, list: &ItemList) -> i32 {
    get_item_ability(&mob.equip[6], EF_WTYPE, list)
}

/// Executes Affect Pass 2 (`Types 8, 34, 35`) on aggregated stats & percentage caps.
pub fn run_affect_pass2(w: &mut ScoreWork<'_>, affects: &[Affect]) {
    for aff in affects {
        if aff.kind == 0 {
            continue;
        }
        let level = i32::from(aff.value);
        match aff.kind {
            8 => {
                if (level & (1 << 1)) != 0 {
                    for r in &mut w.resist {
                        *r += 25;
                    }
                }
                if (level & (1 << 3)) != 0 {
                    w.out.abs_hp += 20;
                }
                if (level & (1 << 4)) != 0 {
                    let thp = (w.mob.current_score.max_hp / 100) * 10 + w.mob.current_score.max_hp;
                    w.mob.current_score.max_hp = thp.min(MAX_HP);
                    w.mob.current_score.ac += (w.mob.current_score.ac / 100) * 10;
                }
                if (level & (1 << 5)) != 0 {
                    let thp = (w.mob.current_score.max_hp / 100) * 10 + w.mob.current_score.max_hp;
                    w.mob.current_score.max_hp = thp.min(MAX_HP);
                    w.mob.current_score.damage += (w.mob.current_score.damage / 100) * 10;
                }
                if (level & (1 << 6)) != 0 {
                    w.out.accuracy += 50;
                }
                if (level & (1 << 7)) != 0 {
                    let mana = (w.mob.current_score.max_mp + 1) / 2;
                    w.mob.current_score.max_hp += mana;
                    w.mob.current_score.max_mp -= mana;
                }
            }
            34 => {
                let sc = &mut w.mob.current_score;
                sc.max_hp = ((sc.max_hp / 100) * 20 + sc.max_hp).min(MAX_HP);
                sc.max_mp = ((sc.max_mp / 100) * 20 + sc.max_mp).min(MAX_MP);
                sc.damage = ((sc.damage / 100) * 20 + sc.damage).min(MAX_DAMAGE);
                let total_mg = (i32::from(w.mob.magic) / 100) * 10 + i32::from(w.mob.magic);
                w.mob.magic = total_mg.min(MAX_DAMAGE_MG) as u8;
            }
            35 => {
                let sc = &mut w.mob.current_score;
                sc.max_hp = ((sc.max_hp / 100) * 10 + sc.max_hp).min(MAX_HP);
                sc.max_mp = ((sc.max_mp / 100) * 10 + sc.max_mp).min(MAX_MP);
            }
            _ => {}
        }
    }
}
