//! Single-pass SoA equip ability aggregator eliminating ~30x redundant 16x12 scans (`soa_simd`).

use dbsrv_core::protocol::account_types::Mob;

use crate::items::eff_svalue;
use crate::items::sanc::get_item_sanc;
use crate::tables::MAX_ITEMLIST;
use crate::tables::effects::{
    EF_AC, EF_ACADD, EF_ACADD2, EF_ATTSPEED, EF_CON, EF_CRITICAL, EF_CRITICAL2, EF_DAMAGE, EF_DAMAGE2, EF_DEX, EF_HP,
    EF_HPADD, EF_HPADD2, EF_INT, EF_MAGIC, EF_MAGICADD, EF_MP, EF_MPADD, EF_MPADD2, EF_REGENHP, EF_REGENMP,
    EF_RUNSPEED, EF_SAVEMANA, EF_SPECIAL1, EF_SPECIAL2, EF_SPECIAL3, EF_SPECIAL4, EF_SPECIALALL, EF_STR, EF_WTYPE,
};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{MOUNT_BONUS, MOUNT_BONUS2};

/// Aggregated equipment ability sums mirroring separate `get_mob_ability(mob, EF_*, list)` calls.
#[derive(Debug, Default)]
pub struct EquipSummary {
    pub ac: i32,
    pub ac_add: i32,
    pub damage: i32,
    pub hp: i32,
    pub mp: i32,
    pub str_stat: i32,
    pub int_stat: i32,
    pub dex_stat: i32,
    pub con_stat: i32,
    pub special1: i32,
    pub special2: i32,
    pub special3: i32,
    pub special4: i32,
    pub special_all: i32,
    pub save_mana: i32,
    pub magic: i32,
    pub magic_add: i32,
    pub run_speed: i32,
    pub att_speed: i32,
    pub regen_hp: i32,
    pub regen_mp: i32,
    pub critical: i32,
    pub hp_add: i32,
    pub hp_add2: i32,
    pub mp_add: i32,
    pub mp_add2: i32,
    pub wtype6: i32,
}

#[inline]
const fn up_sanc_mul(sanc: i32) -> i32 {
    match sanc - 10 {
        1 => 220,
        2 => 250,
        3 => 280,
        4 => 320,
        5 => 370,
        6 => 400,
        _ => sanc - 10,
    }
}

#[inline]
fn scale(val: i32, sanc: i32) -> i32 {
    if sanc == 0 {
        val
    } else if sanc > 10 {
        up_sanc_mul(sanc) * 10 * val / 100 / 10
    } else {
        val * (sanc + 10) / 10
    }
}

#[inline]
fn add_stat_bucket(b: &mut [i32; 28], eff: u8, val: i32, skip_magic: bool, unique_ok: bool) {
    let slot = match eff {
        EF_AC => 0,
        EF_ACADD => 1,
        EF_ACADD2 => 2,
        EF_HP => 3,
        EF_MP => 4,
        EF_STR => 5,
        EF_INT => 6,
        EF_DEX => 7,
        EF_CON => 8,
        EF_SPECIAL1 => 9,
        EF_SPECIAL2 => 10,
        EF_SPECIAL3 => 11,
        EF_SPECIAL4 => 12,
        EF_SPECIALALL => 13,
        EF_SAVEMANA => 14,
        EF_MAGIC if !skip_magic => 15,
        EF_MAGICADD if unique_ok => 16,
        EF_RUNSPEED => 17,
        EF_ATTSPEED => 18,
        EF_REGENHP => 19,
        EF_REGENMP => 20,
        EF_CRITICAL => 21,
        EF_CRITICAL2 => 22,
        EF_HPADD => 23,
        EF_HPADD2 => 24,
        EF_MPADD => 25,
        EF_MPADD2 => 26,
        EF_WTYPE => 27,
        _ => return,
    };
    b[slot] += if eff == EF_ATTSPEED && val == 1 { 10 } else { val };
}

/// Evaluates all 23 abilities + `weapon6` `EF_WTYPE` in a single cache-local pass over `mob.equip`.
#[must_use]
pub fn aggregate_mob_equips(mob: &Mob, list: &ItemList) -> EquipSummary {
    let mut totals = [0i32; 28];
    let mut dam6 = [0i32; 2];
    let mut dam7 = [0i32; 2];
    let mut uniq6 = 0i32;
    let mut uniq7 = 0i32;
    let mut wtype6 = 0i32;

    for (i, item) in mob.equip.iter().enumerate() {
        if item.index == 0 {
            continue;
        }
        let idx = i32::from(item.index);
        let Some(entry) = list.get(idx).filter(|_| idx > 0 && idx < MAX_ITEMLIST as i32) else {
            continue;
        };
        if i == 6 {
            uniq6 = i32::from(entry.unique);
        } else if i == 7 {
            uniq7 = i32::from(entry.unique);
        }

        let mut local = [0i32; 28];
        let (mut l_dam, mut l_dam2) = (0i32, 0i32);
        let skip_magic = i == 7;
        let uniq_ok = (41..=50).contains(&entry.unique);

        for se in &entry.compact_effects[..entry.compact_len as usize] {
            let v = i32::from(se.value);
            if se.effect <= u8::MAX as i16 {
                let ef = se.effect as u8;
                add_stat_bucket(&mut local, ef, v, skip_magic, uniq_ok);
                if ef == EF_DAMAGE {
                    l_dam += v;
                } else if ef == EF_DAMAGE2 {
                    l_dam2 += v;
                }
            }
        }

        if (2330..2390).contains(&idx) {
            if i == 6 {
                wtype6 = local[27];
            }
            let dm = if idx >= 2362 && eff_svalue(item.effects[0]) > 0 {
                let cd = (idx - 2360) as usize;
                let lv = i32::from(item.effects[1].effect);
                if !skip_magic {
                    local[15] = MOUNT_BONUS[cd][1] * (lv + 15) / 100;
                }
                MOUNT_BONUS[cd][0] * (lv + 20) / 100
            } else {
                l_dam
            };
            if i == 6 {
                dam6[0] += dm;
                dam6[1] += l_dam2;
            } else if i == 7 {
                dam7[0] += dm;
                dam7[1] += l_dam2;
            } else {
                totals[27] += dm;
            }
            for k in 0..27 {
                totals[k] += local[k];
            }
            continue;
        }
        if (3980..4000).contains(&idx) {
            if i == 6 {
                wtype6 = local[27];
            }
            let cd = (idx - 3980) as usize;
            if !skip_magic {
                local[15] = MOUNT_BONUS2[cd][1];
            }
            let dm = MOUNT_BONUS2[cd][0];
            if i == 6 {
                dam6[0] += dm;
                dam6[1] += l_dam2;
            } else if i == 7 {
                dam7[0] += dm;
                dam7[1] += l_dam2;
            } else {
                totals[27] += dm;
            }
            for k in 0..27 {
                totals[k] += local[k];
            }
            continue;
        }

        let mut sanc = if item.index <= 40 { 0 } else { get_item_sanc(item) };
        if sanc >= 9 && (entry.pos & 0xF00) != 0 {
            sanc += 1;
        }
        for ef in &item.effects {
            add_stat_bucket(&mut local, ef.effect, i32::from(ef.value), skip_magic, uniq_ok);
            if ef.effect == EF_DAMAGE {
                l_dam += i32::from(ef.value);
            } else if ef.effect == EF_DAMAGE2 {
                l_dam2 += i32::from(ef.value);
            }
        }

        let e1 = item.effects[1].effect;
        let e2 = item.effects[2].effect;
        let crit = scale(
            if e1 == EF_CRITICAL2 || e2 == EF_CRITICAL2 {
                local[22]
            } else {
                local[21]
            },
            sanc,
        );
        let ac_add = scale(
            if e1 == EF_ACADD2 || e2 == EF_ACADD2 {
                local[2]
            } else {
                local[1]
            },
            sanc,
        );
        let cleared_slot0 = i == 0 && (idx / 10) < 4;
        let (mut mp1_adj, mut mp2_adj, mut hp1_adj, mut hp2_adj) = (local[25], local[26], local[23], 0i32);
        if cleared_slot0 {
            let e0 = item.effects[0];
            let v0 = i32::from(e0.value);
            if e0.effect == EF_MPADD {
                mp1_adj -= v0;
            } else if e0.effect == EF_MPADD2 {
                mp2_adj -= v0;
            } else if e0.effect == EF_HPADD {
                hp1_adj -= v0;
            } else if e0.effect == EF_HPADD2 {
                hp2_adj -= v0;
            }
        }
        let mp_add = scale(
            if e1 == EF_MPADD2 || e2 == EF_MPADD2 {
                mp2_adj
            } else {
                mp1_adj
            },
            sanc,
        );
        let mp_add2 = scale(mp2_adj, sanc);
        let mut hp_static_both = 0i32;
        for se in &entry.compact_effects[..entry.compact_len as usize] {
            if se.effect == i16::from(EF_HPADD) || se.effect == i16::from(EF_HPADD2) {
                hp_static_both += i32::from(se.value);
            }
        }
        let hp_dyn2: i32 = item
            .effects
            .iter()
            .filter(|e| e.effect == EF_HPADD2)
            .map(|e| i32::from(e.value))
            .sum::<i32>()
            + hp2_adj;
        let hp_add2 = scale(hp_static_both + hp_dyn2, sanc);
        let hp_add = if e1 == EF_HPADD2 || e2 == EF_HPADD2 {
            hp_add2
        } else {
            scale(hp1_adj, sanc)
        };

        for k in [0, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18] {
            totals[k] += scale(local[k], sanc);
        }
        let mut rs = scale(local[17], sanc);
        if rs >= 3 {
            rs = 2;
        }
        if rs > 0 && sanc >= 9 {
            rs += 1;
        }
        totals[17] += rs;
        totals[19] += local[19] * sanc;
        totals[20] += local[20] * sanc;
        totals[21] += crit;
        totals[1] += ac_add;
        totals[23] += hp_add;
        totals[24] += hp_add2;
        totals[25] += mp_add;
        totals[26] += mp_add2;
        if i == 6 {
            wtype6 = local[27];
            let d = if entry.pos == 32 && (e1 == EF_DAMAGE2 || e2 == EF_DAMAGE2) {
                l_dam2
            } else {
                l_dam
            };
            dam6 = [scale(d, sanc), scale(l_dam2, sanc)];
        } else if i == 7 {
            let d = if entry.pos == 32 && (e1 == EF_DAMAGE2 || e2 == EF_DAMAGE2) {
                l_dam2
            } else {
                l_dam
            };
            dam7 = [scale(d, sanc), scale(l_dam2, sanc)];
        } else {
            let d = if entry.pos == 32 && (e1 == EF_DAMAGE2 || e2 == EF_DAMAGE2) {
                l_dam2
            } else {
                l_dam
            };
            totals[27] += scale(d, sanc);
        }
    }

    let dual = dual_sum(mob, dam6[0] + dam6[1], dam7[0] + dam7[1], uniq6, uniq7);
    let damage = (totals[27] + dual).max(0);
    EquipSummary {
        ac: totals[0].max(0),
        ac_add: totals[1].max(0),
        damage,
        hp: totals[3].max(0),
        mp: totals[4].max(0),
        str_stat: totals[5].max(0),
        int_stat: totals[6].max(0),
        dex_stat: totals[7].max(0),
        con_stat: totals[8].max(0),
        special1: totals[9].max(0),
        special2: totals[10].max(0),
        special3: totals[11].max(0),
        special4: totals[12].max(0),
        special_all: totals[13].max(0),
        save_mana: totals[14].max(0),
        magic: totals[15].max(0),
        magic_add: totals[16].max(0),
        run_speed: totals[17].max(0),
        att_speed: totals[18].max(0),
        regen_hp: totals[19].max(0),
        regen_mp: totals[20].max(0),
        critical: totals[21].max(0),
        hp_add: totals[23].max(0),
        hp_add2: totals[24].max(0),
        mp_add: totals[25].max(0),
        mp_add2: totals[26].max(0),
        wtype6,
    }
}

#[inline]
fn dual_sum(mob: &Mob, ldam: i32, rdam: i32, ltype: i32, rtype: i32) -> i32 {
    if ltype == 0 || rtype == 0 {
        ldam.max(rdam)
    } else if ltype == 47 && rtype == 45 {
        ldam
    } else {
        let mut multi = if ltype == rtype { 50 } else { 30 };
        if mob.class == 0 && (mob.learned_skill[0] & 0x200) != 0 {
            multi += 15;
        }
        if mob.class == 3 && (mob.learned_skill[0] & 0x400) != 0 {
            multi += 10;
        }
        if ldam <= rdam {
            multi * ldam / 100 + rdam
        } else {
            multi * rdam / 100 + ldam
        }
    }
}
