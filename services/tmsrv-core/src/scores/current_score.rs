//! Full `BASE_GetCurrentScore` engine (`safe_rust` scalar and `soa_simd` single-pass) (`BaseCombat.cpp:677-1817`).

use dbsrv_core::protocol::account_types::{Mob, MobExtra};
use dbsrv_core::protocol::types::Affect;

use crate::items::sanc::get_item_sanc;
use crate::tables::effects::{
    EF_AC, EF_ACADD, EF_ATTSPEED, EF_CON, EF_CRITICAL, EF_DAMAGE, EF_DEX, EF_HP, EF_HPADD, EF_HPADD2, EF_INT, EF_MAGIC,
    EF_MAGICADD, EF_MP, EF_MPADD, EF_MPADD2, EF_REGENHP, EF_REGENMP, EF_RUNSPEED, EF_SAVEMANA, EF_SPECIAL1,
    EF_SPECIAL2, EF_SPECIAL3, EF_SPECIAL4, EF_SPECIALALL, EF_STR,
};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, RSV_CAST};
use crate::tables::{MAX_DAMAGE_MG, MAX_HP, MAX_LEVEL, MAX_MP};

use super::affects::{ScoreWork, run_affect_pass1, run_affect_pass2, weapon6_type};
use super::equip_stats::{EquipSummary, aggregate_mob_equips};
use super::trans_mount::{apply_soul_hp_mp, mount_run_speed};
use super::{CurrentScoreOut, get_mob_ability};

fn scalar_summary(mob: &Mob, list: &ItemList) -> EquipSummary {
    EquipSummary {
        ac: get_mob_ability(mob, EF_AC, list),
        ac_add: get_mob_ability(mob, EF_ACADD, list),
        damage: get_mob_ability(mob, EF_DAMAGE, list),
        hp: get_mob_ability(mob, EF_HP, list),
        mp: get_mob_ability(mob, EF_MP, list),
        str_stat: get_mob_ability(mob, EF_STR, list),
        int_stat: get_mob_ability(mob, EF_INT, list),
        dex_stat: get_mob_ability(mob, EF_DEX, list),
        con_stat: get_mob_ability(mob, EF_CON, list),
        special1: get_mob_ability(mob, EF_SPECIAL1, list),
        special2: get_mob_ability(mob, EF_SPECIAL2, list),
        special3: get_mob_ability(mob, EF_SPECIAL3, list),
        special4: get_mob_ability(mob, EF_SPECIAL4, list),
        special_all: get_mob_ability(mob, EF_SPECIALALL, list),
        save_mana: get_mob_ability(mob, EF_SAVEMANA, list),
        magic: get_mob_ability(mob, EF_MAGIC, list),
        magic_add: get_mob_ability(mob, EF_MAGICADD, list),
        run_speed: get_mob_ability(mob, EF_RUNSPEED, list),
        att_speed: get_mob_ability(mob, EF_ATTSPEED, list),
        regen_hp: get_mob_ability(mob, EF_REGENHP, list),
        regen_mp: get_mob_ability(mob, EF_REGENMP, list),
        critical: get_mob_ability(mob, EF_CRITICAL, list),
        hp_add: get_mob_ability(mob, EF_HPADD, list),
        hp_add2: get_mob_ability(mob, EF_HPADD2, list),
        mp_add: get_mob_ability(mob, EF_MPADD, list),
        mp_add2: get_mob_ability(mob, EF_MPADD2, list),
        wtype6: weapon6_type(mob, list),
    }
}

fn finish_current_score(
    mob: &mut Mob,
    affects: &[Affect],
    extra: &MobExtra,
    is_summon: bool,
    list: &ItemList,
    eq: &EquipSummary,
) -> CurrentScoreOut {
    let mut out = CurrentScoreOut::default();
    mob.rsv = 0;
    let hp = mob.current_score.hp;
    let mp = mob.current_score.mp;
    mob.current_score = mob.base_score;
    mob.current_score.hp = hp;
    mob.current_score.mp = mp;

    mob.current_score.ac += eq.ac + eq.ac_add;
    mob.current_score.damage += eq.damage;
    mob.current_score.max_hp += eq.hp;
    mob.current_score.max_mp += eq.mp;
    mob.current_score.str_stat += eq.str_stat as i16;
    mob.current_score.int_stat += eq.int_stat as i16;
    mob.current_score.dex_stat += eq.dex_stat as i16;
    mob.current_score.con_stat += eq.con_stat as i16;

    let is_kibita_soul = if !is_summon {
        apply_soul_hp_mp(mob, affects, extra)
    } else {
        0
    };

    let s0 = (i32::from(mob.current_score.special[0]) + eq.special1).min(320);
    let s1 = (i32::from(mob.current_score.special[1]) + eq.special2 + eq.special_all).min(320);
    let s2 = (i32::from(mob.current_score.special[2]) + eq.special3 + eq.special_all).min(320);
    let s3 = (i32::from(mob.current_score.special[3]) + eq.special4 + eq.special_all).min(320);
    mob.current_score.special = [s0 as i16, s1 as i16, s2 as i16, s3 as i16];

    mob.save_mana = eq.save_mana as u8;
    let mut magic = (eq.magic + eq.magic_add + 1) / 4;
    let mut run = (i32::from(mob.current_score.attack_run & 15) + eq.run_speed).min(6);
    let mut att = (i32::from(mob.base_score.attack_run) / 16) * 10 + eq.att_speed;
    let mut critical = eq.critical / 4;

    let face = i32::from(mob.equip[0].index) / 10;
    if face < 4 {
        mob.equip[0].effects[0].effect = 43;
        mob.equip[0].effects[0].value = 0;
        if matches!(mob.clan, 7..=9) {
            mob.clan = 0;
        }
    }
    let mantle = mob.equip[15].index;
    if mob.clan != 4 {
        if matches!(mantle, 543 | 545 | 734 | 736 | 3191 | 3194 | 3197) {
            mob.clan = 7;
        }
        if matches!(mantle, 544 | 546 | 735 | 737 | 3192 | 3195 | 3198) {
            mob.clan = 8;
        }
    }

    if mob.class == 0 && (mob.learned_skill[0] & (1 << 15)) != 0 {
        mob.current_score.ac = ((mob.current_score.ac as f32) * 1.1f32) as i32;
        critical += 24;
    }

    let hp_add = i64::from(eq.hp_add + eq.hp_add2 + 100);
    let max_hp = i64::from(mob.current_score.max_hp) * hp_add / 100;
    mob.current_score.max_hp = if max_hp >= i64::from(MAX_HP) {
        MAX_HP
    } else {
        max_hp as i32
    };

    let mp_add = i64::from(eq.mp_add + eq.mp_add2 + 100);
    let max_mp = i64::from(mob.current_score.max_mp) * mp_add / 100;
    mob.current_score.max_mp = if max_mp >= i64::from(MAX_MP) {
        MAX_MP
    } else {
        max_mp as i32
    };

    if ((20..30).contains(&mob.equip[0].index)) || mob.equip[0].index == 32 {
        mob.equip[0].index = if extra.class_master == CLASS_MASTER_MORTAL {
            extra.mortal_face
        } else {
            extra.mortal_face + 5 + i16::from(mob.class)
        };
    }

    let mut work = ScoreWork {
        resist: mob.resist.map(|r| i32::from(r as i8)),
        mob,
        extra,
        out: &mut out,
        special2: s2,
        special3: s3,
        magic,
        run,
        att,
        critical,
        damage_multi: 100,
        att_bonus: 0,
        run_bonus: 0,
    };
    run_affect_pass1(&mut work, affects, eq.wtype6);
    run_affect_pass2(&mut work, affects);

    magic = work.magic;
    run = work.run;
    att = work.att;
    critical = work.critical;
    let damage_multi = work.damage_multi;
    let att_bonus = work.att_bonus;
    let run_bonus = work.run_bonus;
    let resist = work.resist;

    for p in 1..=7usize {
        let idx = i32::from(mob.equip[p].index);
        let Some(entry) = (idx > 0 && idx < crate::tables::MAX_ITEMLIST as i32)
            .then(|| list.get(idx))
            .flatten()
        else {
            continue;
        };
        if get_item_sanc(&mob.equip[p]) < 9 {
            continue;
        }
        match entry.pos {
            4 | 8 | 128 => mob.current_score.ac += 25,
            16 => mob.rsv |= RSV_CAST,
            64 | 192 => {
                if entry.unique == 47 {
                    magic += 8;
                } else {
                    mob.current_score.damage += 40;
                }
            }
            _ => {}
        }
    }

    if mob.class == 3 {
        let ls = mob.learned_skill[0];
        if (ls & (1 << 2)) != 0 {
            let lidx = i32::from(mob.equip[6].index);
            if let Some(le) = (lidx > 0 && lidx < crate::tables::MAX_ITEMLIST as i32)
                .then(|| list.get(lidx))
                .flatten()
                && le.unique == 64
            {
                mob.current_score.damage += s1 + 10;
            }
        }
        if (ls & (1 << 7)) != 0 {
            mob.current_score.damage += s1 * 2;
        }
        if (ls & (1 << 18)) != 0 {
            let ca = ((s3 + 1) / 10 + i32::from(mob.current_score.dex_stat) / 75).max(4);
            critical += ca;
        }
        if (ls & (1 << 22)) != 0 {
            mob.current_score.ac += (s3 / 3) + 10;
        }
    }

    if is_kibita_soul != 0 {
        mob.current_score.str_stat = 2000;
        mob.current_score.int_stat = 2000;
        mob.current_score.max_hp = 10_000;
        let item_int = if i32::from(mob.current_score.int_stat) - i32::from(mob.base_score.int_stat) > 2000 {
            2000
        } else {
            i32::from(mob.base_score.int_stat)
        };
        let mp_delta = item_int * 2;
        let mmp = (mob.current_score.max_mp as u32).wrapping_add(mp_delta as u32);
        mob.current_score.max_mp = (mob.current_score.max_mp as u32).wrapping_add(mmp) as i32;
    }

    if face < 4 {
        let lvl_add = if extra.class_master == CLASS_MASTER_ARCH || extra.class_master == CLASS_MASTER_MORTAL {
            i32::from(mob.current_score.level)
        } else {
            i32::from(mob.current_score.level) + MAX_LEVEL
        };
        mob.current_score.damage += i32::from(mob.current_score.str_stat) / 2
            + i32::from(mob.current_score.dex_stat) / 3
            + i32::from(mob.current_score.special[0])
            + lvl_add;
    }
    if damage_multi != 100 {
        mob.current_score.damage = mob.current_score.damage * damage_multi / 100;
    }

    mob.regen_hp = eq.regen_hp.clamp(0, 255) as u8;
    mob.regen_mp = eq.regen_mp.clamp(0, 255) as u8;
    mob.current_score.merchant = (mob.current_score.merchant & 240) | mob.merchant;

    att += att_bonus + i32::from(mob.current_score.dex_stat) / 5;
    run = mount_run_speed(mob, face, run + run_bonus).clamp(0, 6);
    att = att.clamp(0, 150) / 10;
    mob.current_score.attack_run = (att * 16 + run) as u8;

    mob.current_score.hp = mob.current_score.hp.max(0).min(mob.current_score.max_hp);
    mob.current_score.mp = mob.current_score.mp.max(0).min(mob.current_score.max_mp);
    mob.magic = magic.min(MAX_DAMAGE_MG) as u8;
    mob.critical = critical.min(255) as u8;
    for (slot, &r) in mob.resist.iter_mut().zip(&resist) {
        *slot = r.clamp(0, 100) as u8;
    }
    out
}

/// Canonical scalar `BASE_GetCurrentScore` port (`BaseCombat.cpp:677-1817`).
pub fn get_current_score(
    mob: &mut Mob,
    affects: &[Affect],
    extra: &MobExtra,
    is_summon: bool,
    list: &ItemList,
) -> CurrentScoreOut {
    let eq = scalar_summary(mob, list);
    finish_current_score(mob, affects, extra, is_summon, list, &eq)
}

/// Single-pass SoA `BASE_GetCurrentScore` evaluation (`soa_simd`) matching [`get_current_score`].
pub fn get_current_score_soa(
    mob: &mut Mob,
    affects: &[Affect],
    extra: &MobExtra,
    is_summon: bool,
    list: &ItemList,
) -> CurrentScoreOut {
    let eq = aggregate_mob_equips(mob, list);
    finish_current_score(mob, affects, extra, is_summon, list, &eq)
}
