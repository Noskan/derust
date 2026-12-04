//! Soul alignment HP/MP multipliers and Beastmaster transformation helpers (`BaseCombat.cpp`).

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::Affect;

use crate::tables::MAX_LEVEL;
use crate::tables::effects::EF_SANC;
use crate::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, MOUNT_BONUS, MOUNT_BONUS2, SOUL_C, SOUL_CD, SOUL_CF, SOUL_CI, SOUL_D,
    SOUL_DC, SOUL_DF, SOUL_DI, SOUL_F, SOUL_FC, SOUL_FD, SOUL_FI, SOUL_I, SOUL_IC, SOUL_ID, SOUL_IF, TRANS_BONUS,
};

/// Applies Soul (`Type == 29`) INT/CON scaling to pre-affect HP/MP delta (`BaseCombat.cpp:705-827`).
///
/// Returns `is_kibita_soul` flag (`0` or `1`).
pub fn apply_soul_hp_mp(mob: &mut Mob, affects: &[Affect], extra: &MobExtra) -> i32 {
    let mut b_int = i32::from(mob.current_score.int_stat);
    let mut b_con = i32::from(mob.current_score.con_stat);
    let mut is_kibita_soul = 0i32;

    for aff in affects {
        if aff.kind != 29 {
            continue;
        }
        if extra.class_master != CLASS_MASTER_MORTAL && extra.class_master != CLASS_MASTER_ARCH {
            let soul = extra.soul;
            if soul == SOUL_I {
                b_int = ((b_int as f32) * 2.2f32) as i32;
            }
            match soul {
                SOUL_C => b_con = ((b_con as f32) * 2.2f32) as i32,
                SOUL_FI => b_int = ((b_int as f32) * 1.40f32) as i32,
                SOUL_FC => b_con = ((b_con as f32) * 1.40f32) as i32,
                SOUL_IF | SOUL_ID => b_int = ((b_int as f32) * 1.80f32) as i32,
                SOUL_IC => {
                    b_int = ((b_int as f32) * 1.80f32) as i32;
                    b_con = ((b_con as f32) * 1.40f32) as i32;
                }
                SOUL_DI => b_int = ((b_int as f32) * 1.40f32) as i32,
                SOUL_DC => b_con = ((b_con as f32) * 1.40f32) as i32,
                SOUL_CF | SOUL_CD => b_con = ((b_con as f32) * 1.80f32) as i32,
                SOUL_CI => {
                    b_con = ((b_con as f32) * 1.80f32) as i32;
                    b_int = ((b_int as f32) * 1.40f32) as i32;
                }
                _ => {}
            }
        } else if extra.class_master == CLASS_MASTER_MORTAL && mob.current_score.level < 369 {
            is_kibita_soul = 1;
        } else if extra.class_master == CLASS_MASTER_MORTAL {
            let soul = extra.soul;
            if soul == SOUL_I {
                b_int = ((b_int as f32) * 1.8f32) as i32;
            }
            match soul {
                SOUL_C => b_con = ((b_con as f32) * 1.8f32) as i32,
                SOUL_FI => b_int = ((b_int as f32) * 1.40f32) as i32,
                SOUL_FC => b_con = ((b_con as f32) * 1.40f32) as i32,
                SOUL_IF | SOUL_ID => b_int = ((b_int as f32) * 1.60f32) as i32,
                SOUL_IC => {
                    b_int = ((b_int as f32) * 1.60f32) as i32;
                    b_con = ((b_con as f32) * 1.40f32) as i32;
                }
                SOUL_DI => b_int = ((b_int as f32) * 1.40f32) as i32,
                SOUL_DC => b_con = ((b_con as f32) * 1.40f32) as i32,
                SOUL_CF | SOUL_CD => b_con = ((b_con as f32) * 1.60f32) as i32,
                SOUL_CI => {
                    b_con = ((b_con as f32) * 1.60f32) as i32;
                    b_int = ((b_int as f32) * 1.40f32) as i32;
                }
                _ => {}
            }
        }
    }

    let mp_delta = (b_int - i32::from(mob.base_score.int_stat)) * 2;
    let hp_delta = (b_con - i32::from(mob.base_score.con_stat)) * 2;
    let mhp = (mob.current_score.max_hp as u32).wrapping_add(hp_delta as u32);
    let mmp = (mob.current_score.max_mp as u32).wrapping_add(mp_delta as u32);
    mob.current_score.max_hp = (mob.current_score.max_hp as u32).wrapping_add(mhp) as i32;
    mob.current_score.max_mp = (mob.current_score.max_mp as u32).wrapping_add(mmp) as i32;
    is_kibita_soul
}

/// Applies Soul (`Type == 29`) primary stat multipliers inside buff pass 1 (`BaseCombat.cpp:1283-1455`).
pub fn apply_soul_stats(mob: &mut Mob, extra: &MobExtra) {
    if extra.class_master == CLASS_MASTER_MORTAL {
        let mul = |s: i16, f: f32| ((i32::from(s) as f32) * f) as i16;
        match extra.soul {
            SOUL_F => mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.8f32),
            SOUL_I => mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.8f32),
            SOUL_D => mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.8f32),
            SOUL_C => mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.8f32),
            SOUL_FI => {
                mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.60f32);
                mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.40f32);
            }
            SOUL_FD => {
                mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.60f32);
                mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.40f32);
            }
            SOUL_FC => {
                mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.60f32);
                mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.40f32);
            }
            SOUL_IF => {
                mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.60f32);
                mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.40f32);
            }
            SOUL_ID => {
                mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.60f32);
                mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.40f32);
            }
            SOUL_IC => {
                mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.60f32);
                mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.40f32);
            }
            SOUL_DF => {
                mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.60f32);
                mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.40f32);
            }
            SOUL_DI => {
                mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.60f32);
                mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.40f32);
            }
            SOUL_DC => {
                mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.60f32);
                mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.40f32);
            }
            SOUL_CF => {
                mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.60f32);
                mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.40f32);
            }
            SOUL_CI => {
                mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.60f32);
                mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.40f32);
            }
            SOUL_CD => {
                mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.60f32);
                mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.40f32);
            }
            _ => {}
        }
        return;
    }

    let mul = |s: i16, f: f32| ((i32::from(s) as f32) * f) as i16;
    match extra.soul {
        SOUL_F => mob.current_score.str_stat = mul(mob.current_score.str_stat, 2.2f32),
        SOUL_I => mob.current_score.int_stat = mul(mob.current_score.int_stat, 2.2f32),
        SOUL_D => mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 2.2f32),
        SOUL_C => mob.current_score.con_stat = mul(mob.current_score.con_stat, 2.2f32),
        SOUL_FI => {
            mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.80f32);
            mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.40f32);
        }
        SOUL_FD => {
            mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.80f32);
            mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.40f32);
        }
        SOUL_FC => {
            mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.80f32);
            mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.40f32);
        }
        SOUL_IF => {
            mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.80f32);
            mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.40f32);
        }
        SOUL_ID => {
            mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.80f32);
            mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.40f32);
        }
        SOUL_IC => {
            mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.80f32);
            mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.40f32);
        }
        SOUL_DF => {
            mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.80f32);
            mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.40f32);
        }
        SOUL_DI => {
            mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.80f32);
            mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.40f32);
        }
        SOUL_DC => {
            mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.80f32);
            mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.40f32);
        }
        SOUL_CF => {
            mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.80f32);
            mob.current_score.str_stat = mul(mob.current_score.str_stat, 1.40f32);
        }
        SOUL_CI => {
            mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.80f32);
            mob.current_score.int_stat = mul(mob.current_score.int_stat, 1.40f32);
        }
        SOUL_CD => {
            mob.current_score.con_stat = mul(mob.current_score.con_stat, 1.80f32);
            mob.current_score.dex_stat = mul(mob.current_score.dex_stat, 1.40f32);
        }
        _ => {}
    }
}

/// Applies Beastmaster transformation (`Affect Type == 16`) stats (`BaseCombat.cpp:1130-1232`).
#[allow(clippy::too_many_arguments)]
pub fn apply_transformation(
    mob: &mut Mob,
    extra: &MobExtra,
    value_byte: i32,
    affect_val: i32,
    special3: i32,
    critical: &mut i32,
    damage_multi: &mut i32,
    resist: &mut [i32; 4],
    att_bonus: &mut i32,
    run_bonus: &mut i32,
) {
    let idx = value_byte - 1;
    if !(0..5).contains(&idx) || mob.class != 2 {
        return;
    }
    mob.equip[0].index = if idx == 4 { 32 } else { (idx + 22) as i16 };

    let mut dam_add = 0;
    let mut hp_add = 0;
    let mut ac_add = 0;
    let mut att_add = 0;
    let mut reg_add = 0;
    let ls = mob.learned_skill[0];
    match mob.equip[0].index {
        22 if (ls & 0x20000) != 0 => {
            dam_add = 10;
            *critical += 5;
        }
        23 if (ls & 0x80000) != 0 => {
            hp_add = 10;
            reg_add = 20;
            att_add = 20;
        }
        24 if (ls & 0x200000) != 0 => {
            dam_add = 10;
            ac_add = 5;
            hp_add = 5;
            reg_add = 20;
            att_add = 20;
        }
        25 => att_add = 30,
        32 => {
            dam_add = 10;
            ac_add = 5;
            hp_add = 10;
            reg_add = 10;
            att_add = 20;
        }
        _ => {}
    }

    let tb = &TRANS_BONUS[idx as usize];
    let eff_lvl = if extra.class_master != CLASS_MASTER_ARCH && extra.class_master != CLASS_MASTER_MORTAL {
        i32::from(mob.current_score.level) + MAX_LEVEL
    } else {
        i32::from(mob.current_score.level)
    };
    let mut sanc = ((special3 + eff_lvl * 2) / 3 - tb.sanc_level) / 12;
    sanc = sanc.clamp(0, 9);
    mob.equip[0].effects[0].effect = EF_SANC;
    mob.equip[0].effects[0].value = sanc as u8;

    let min_d = dam_add + tb.int_damage;
    let max_d = dam_add + tb.spe_damage;
    let multi_d = (max_d - min_d) * affect_val / 200 + min_d;
    if mob.equip[0].index == 22 {
        mob.current_score.damage += 10;
    }
    *damage_multi = *damage_multi + multi_d - 100;

    let min_ac = ac_add + tb.int_ac;
    let max_ac = ac_add + tb.spe_ac;
    let multi_ac = (max_ac - min_ac) * affect_val / 200 + min_ac;
    let mut ac = mob.current_score.ac * multi_ac / 100;
    if mob.equip[0].index == 22 {
        ac += 5;
    }
    mob.current_score.ac = ac;

    let min_hp = hp_add + tb.int_hp;
    let max_hp = hp_add + tb.spe_hp;
    let multi_hp = (max_hp - min_hp) * affect_val / 200 + min_hp;
    mob.current_score.max_hp = mob.current_score.max_hp * multi_hp / 100;

    for r in resist.iter_mut() {
        *r += reg_add;
    }
    *att_bonus = tb.int_attack + att_add;
    *run_bonus = tb.int_run;
}

/// Applies mount speed floor (`Equip[14]`) (`BaseCombat.cpp:1726-1746`).
#[must_use]
#[inline]
pub fn mount_run_speed(mob: &Mob, face: i32, mut run: i32) -> i32 {
    let mount = i32::from(mob.equip[14].index);
    if face <= 4 && ((2360..2390).contains(&mount) || (3980..=3994).contains(&mount)) {
        if (3980..=3994).contains(&mount) {
            run = run.max(MOUNT_BONUS2[(mount - 3980) as usize][4]);
        } else if crate::items::eff_svalue(mob.equip[14].effects[0]) > 0 {
            run = run.max(MOUNT_BONUS[(mount - 2360) as usize][4]);
        }
    }
    run
}
