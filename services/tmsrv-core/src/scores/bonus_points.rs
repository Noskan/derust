//! Skill point, stat point, and base HP/MP validators (`BaseCombat.cpp:33-433`).

use dbsrv_core::protocol::account_types::{Mob, MobExtra};

use crate::tables::item_tables::{
    BASE_SIDCHM, CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL,
    CLASS_MASTER_SCELESTIAL, INCREMENT_HP, INCREMENT_MP,
};
use crate::tables::spell::SpellTable;
use crate::tables::{MAX_CLASS, MAX_HP, MAX_LEVEL, MAX_MP, MAX_SKILL};

/// Validates unspent skill points against `LearnedSkill` costs (`BaseCombat.cpp:33`).
pub fn get_bonus_skill_point(mob: &mut Mob, extra: &MobExtra, spells: &SpellTable) -> bool {
    let mut spell_per_level = i32::from(mob.current_score.level) * 3;
    if extra.class_master == CLASS_MASTER_ARCH {
        spell_per_level += 112;
    }
    if extra.class_master != CLASS_MASTER_ARCH && extra.class_master != CLASS_MASTER_MORTAL {
        spell_per_level += 1500;
    }
    let mod_lvl = i32::from(mob.current_score.level) - 199;
    if mod_lvl > 0 {
        spell_per_level += mod_lvl;
    }
    if extra.mortal_quests[3] != 0 {
        spell_per_level += 9;
    }

    let cls = usize::from(mob.class);
    if cls >= MAX_CLASS {
        return false;
    }

    let mut spell_use = 0i32;
    for j in 0..MAX_SKILL {
        if (mob.learned_skill[0] & (1u32 << j)) != 0
            && let Some(sp) = spells.get((cls * MAX_SKILL + j) as i32)
        {
            spell_use += sp.skill_point;
        }
    }

    let rest = spell_per_level - spell_use;
    if rest != 0 {
        mob.skill_bonus = rest as u16;
        return false;
    }
    true
}

fn celestial_sub_bonus(lvl: i32) -> i32 {
    let mut bonus = (lvl * 6) / 2;
    if lvl >= 120 {
        bonus += (lvl - 119) * 6;
    }
    if lvl >= 150 {
        bonus += (lvl - 149) * 2;
    }
    if lvl >= 170 {
        bonus += (lvl - 169) * 2;
    }
    if lvl >= 180 {
        bonus += (lvl - 179) * 2;
    }
    if lvl >= 190 {
        bonus += (lvl - 189) * 2;
    }
    bonus
}

fn celestial_main_budget(lvl: i32, extra: &MobExtra) -> i32 {
    let mut level_use =
        lvl * 6 + i32::from(extra.arch_quests[4]) * 100 + i32::from(extra.celestial_quests[7]) * 200 + 1001;
    level_use += match extra.celestial_levels[0] {
        1 => 100,
        2 => 300,
        3 => 600,
        4 => 900,
        5 => 1200,
        _ => 0,
    };
    if lvl >= 120 {
        level_use += (lvl - 119) * 6;
    }
    if lvl >= 150 {
        level_use += (lvl - 149) * 2;
    }
    if lvl >= 170 {
        level_use += (lvl - 169) * 2;
    }
    if lvl >= 180 {
        level_use += (lvl - 179) * 2;
    }
    if lvl >= 190 {
        level_use += (lvl - 189) * 2;
    }
    level_use
}

fn trim_overused_stats(mob: &mut Mob, cls: usize, level_use: i32) {
    let mut total_use = i32::from(mob.base_score.str_stat) - BASE_SIDCHM[cls][0] + i32::from(mob.base_score.int_stat)
        - BASE_SIDCHM[cls][1]
        + i32::from(mob.base_score.dex_stat)
        - BASE_SIDCHM[cls][2]
        + i32::from(mob.base_score.con_stat)
        - BASE_SIDCHM[cls][3];

    if total_use > level_use {
        let dif = total_use - level_use;
        if i32::from(mob.base_score.str_stat) >= dif {
            mob.base_score.str_stat = (i32::from(mob.base_score.str_stat) - dif) as i16;
        } else if i32::from(mob.base_score.int_stat) >= dif {
            mob.base_score.int_stat = (i32::from(mob.base_score.int_stat) - dif) as i16;
        } else if i32::from(mob.base_score.dex_stat) >= dif {
            mob.base_score.dex_stat = (i32::from(mob.base_score.dex_stat) - dif) as i16;
        } else if i32::from(mob.base_score.con_stat) >= dif {
            mob.base_score.con_stat = (i32::from(mob.base_score.con_stat) - dif) as i16;
        }
        total_use = i32::from(mob.base_score.str_stat)
            + i32::from(mob.base_score.int_stat)
            + i32::from(mob.base_score.dex_stat)
            + i32::from(mob.base_score.con_stat)
            - BASE_SIDCHM[cls][0]
            - BASE_SIDCHM[cls][1]
            - BASE_SIDCHM[cls][2]
            - BASE_SIDCHM[cls][3];
    }
    mob.score_bonus = (level_use - total_use) as u16;
}

/// Computes and clamps available attribute bonus points (`BaseCombat.cpp:82`).
pub fn get_bonus_score_point(mob: &mut Mob, extra: &MobExtra) -> bool {
    let cls = usize::from(mob.class);
    if cls >= MAX_CLASS {
        return false;
    }
    let lvl = i32::from(mob.base_score.level);
    let level_use = match extra.class_master {
        CLASS_MASTER_MORTAL => {
            let mut lu = lvl * 5;
            if lvl >= 254 {
                lu += (lvl - 254) * 5;
            }
            if lvl >= 299 {
                lu += (lvl - 299) * 10;
            }
            if lvl >= 354 {
                lu += (lvl - 354) * -8;
            }
            Some(lu)
        }
        CLASS_MASTER_ARCH => {
            let mut lu = lvl * 6 + i32::from(extra.arch_quests[1]) * 6;
            if lvl >= 354 {
                lu += (lvl - 354) * 6;
            }
            Some(lu)
        }
        CLASS_MASTER_CELESTIAL => Some(celestial_main_budget(lvl, extra)),
        CLASS_MASTER_CELESTIAL_CS => {
            Some(celestial_main_budget(lvl, extra) + celestial_sub_bonus(i32::from(extra.celestial_levels[2])))
        }
        CLASS_MASTER_SCELESTIAL => {
            Some(celestial_main_budget(lvl, extra) + celestial_sub_bonus(i32::from(extra.celestial_levels[1])))
        }
        _ => None,
    };

    if let Some(lu) = level_use {
        trim_overused_stats(mob, cls, lu);
    }
    true
}

/// Recomputes base `MaxHp` and `MaxMp` from `Con`, `Int`, class, and evolution (`BaseCombat.cpp:399`).
pub fn get_hp_mp(mob: &mut Mob, extra: &MobExtra) -> bool {
    let cls = usize::from(mob.class);
    if cls >= MAX_CLASS {
        return false;
    }
    let eff_lvl = if extra.class_master == CLASS_MASTER_ARCH || extra.class_master == CLASS_MASTER_MORTAL {
        i32::from(mob.current_score.level)
    } else {
        i32::from(mob.current_score.level) + MAX_LEVEL
    };

    let t_hp = (BASE_SIDCHM[cls][4]
        + (i32::from(mob.base_score.con_stat) - BASE_SIDCHM[cls][3]) * 2
        + eff_lvl * INCREMENT_HP[cls])
        .min(MAX_HP);
    mob.base_score.max_hp = t_hp;
    mob.current_score.max_hp = t_hp;

    let t_mp = (BASE_SIDCHM[cls][5]
        + (i32::from(mob.base_score.int_stat) - BASE_SIDCHM[cls][1]) * 2
        + eff_lvl * INCREMENT_MP[cls])
        .min(MAX_MP);
    mob.base_score.max_mp = t_mp;
    mob.current_score.max_mp = t_mp;

    true
}
