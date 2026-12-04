//! Synthetic `STRUCT_ACCOUNTFILE` generator (`loadbot prepare`) compatible with `w2db import`.

use std::fs;
use std::path::Path;

use dbsrv_core::protocol::account_codec::encode_account_file;
use dbsrv_core::protocol::account_types::{AccountFile, Mob};
use dbsrv_core::protocol::mob_codec::decode_mob;
use dbsrv_core::protocol::types::{Item, ItemEffect};
use dbsrv_core::protocol::{ACCOUNT_FILE_SIZE, ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MOB_SIZE, NAME_LENGTH};
use tmsrv_core::scores::bonus_points::get_bonus_score_point;
use tmsrv_core::scores::clear_mob_extra;
use tmsrv_core::tables::effects::{EF_AMOUNT, EF_SANC};
use tmsrv_core::tables::item_tables::{CLASS_MASTER_MORTAL, INCREMENT_HP, INCREMENT_MP};
use tmsrv_core::tables::world_tables::NEXT_LEVEL;

use crate::plan::Plan;
use crate::world::World;

const CLASS_FILES: [&str; 4] = ["TK", "FM", "BM", "HT"];
const STAT_SPLITS: [[i32; 4]; 4] = [[6, 0, 1, 3], [0, 7, 0, 3], [1, 5, 0, 4], [1, 0, 6, 3]];

fn single_item(index: i16) -> Item {
    Item::new(index, [ItemEffect::default(); 3])
}

fn stack_item(index: i16, amount: u8) -> Item {
    Item::new(
        index,
        [
            ItemEffect {
                effect: EF_AMOUNT,
                value: amount,
            },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    )
}

fn copy_cstr(dst: &mut [u8], src: &str) {
    dst.fill(0);
    let bytes = src.as_bytes();
    let n = bytes.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&bytes[..n]);
}

fn level_points(lvl: i32) -> i32 {
    let mut p = lvl * 5;
    if lvl >= 254 {
        p += (lvl - 254) * 5;
    }
    if lvl >= 299 {
        p += (lvl - 299) * 10;
    }
    if lvl >= 354 {
        p += (lvl - 354) * -8;
    }
    p
}

fn level_up(mob: &mut Mob, target_level: i32) {
    let cls = usize::from(mob.class).min(3);
    for _ in 1..target_level {
        mob.base_score.level = mob.base_score.level.saturating_add(1);
        mob.base_score.max_hp = mob.base_score.max_hp.saturating_add(INCREMENT_HP[cls]);
        mob.base_score.max_mp = mob.base_score.max_mp.saturating_add(INCREMENT_MP[cls]);
        mob.skill_bonus = mob
            .skill_bonus
            .saturating_add(if mob.base_score.level >= 200 { 4 } else { 3 });
        mob.special_bonus = mob.special_bonus.saturating_add(2);
        mob.base_score.ac = mob.base_score.ac.saturating_add(1);
    }

    let points = level_points(i32::from(mob.base_score.level));
    let mut given = 0i32;
    let split = STAT_SPLITS[cls];
    let add_str = points * split[0] / 10;
    given += add_str;
    let add_int = points * split[1] / 10;
    given += add_int;
    let add_dex = points * split[2] / 10;
    given += add_dex;
    let add_con = points - given;

    mob.base_score.str_stat = (i32::from(mob.base_score.str_stat) + add_str) as i16;
    mob.base_score.int_stat = (i32::from(mob.base_score.int_stat) + add_int) as i16;
    mob.base_score.dex_stat = (i32::from(mob.base_score.dex_stat) + add_dex) as i16;
    mob.base_score.con_stat = (i32::from(mob.base_score.con_stat) + add_con) as i16;
    mob.score_bonus = 0;
}

fn read_base_mob(tree: &Path, cls: usize) -> Result<Mob, String> {
    let path = tree.join("DBSRV").join("Run").join("BaseMob").join(CLASS_FILES[cls]);
    let raw = fs::read(&path).map_err(|_| format!("não li o BaseMob {} em {}", CLASS_FILES[cls], tree.display()))?;
    if raw.len() < MOB_SIZE {
        return Err(format!(
            "BaseMob {} curto demais ({} bytes)",
            CLASS_FILES[cls],
            raw.len()
        ));
    }
    let mut mob = decode_mob(&raw[..MOB_SIZE]);
    mob.base_score = mob.current_score;
    Ok(mob)
}

/// Writes binary account files (`<run>/account/<INITIAL>/<ACCOUNT>`) for `plans`.
pub fn write_accounts(w: &World, plans: &[Plan], tree: &Path, run: &Path) -> Result<(), String> {
    let base: [Mob; 4] = [
        read_base_mob(tree, 0)?,
        read_base_mob(tree, 1)?,
        read_base_mob(tree, 2)?,
        read_base_mob(tree, 3)?,
    ];

    let account_root = run.join("account");
    fs::create_dir_all(&account_root).map_err(|e| format!("não criei {}: {e}", account_root.display()))?;

    let mut raw_buf = vec![0u8; ACCOUNT_FILE_SIZE];
    for p in plans {
        let mut acc = AccountFile::default();
        copy_cstr(&mut acc.info.account_name[..ACCOUNTNAME_LENGTH], &p.account);
        copy_cstr(&mut acc.info.account_pass[..ACCOUNTPASS_LENGTH], &p.password);
        let num_bytes = p.numeric.as_bytes();
        let num_len = num_bytes.len().min(acc.info.numeric_token.len());
        acc.info.numeric_token[..num_len].copy_from_slice(&num_bytes[..num_len]);

        let mut mob = base[p.cls].clone();
        copy_cstr(&mut mob.mob_name[..NAME_LENGTH], &p.name);
        mob.merchant = (mob.merchant & 0x3F) | ((p.city as u8) << 6);
        level_up(&mut mob, p.level);
        mob.exp = NEXT_LEVEL[(p.level - 1).clamp(0, 400) as usize];
        mob.current_score = mob.base_score;
        mob.current_score.hp = mob.current_score.max_hp;
        mob.current_score.mp = mob.current_score.max_mp;
        mob.coin = 300_000 + ((p.index * 7_919) % 700_000) as i32;

        mob.carry = [Item::empty(); 64];
        mob.carry[0] = stack_item(w.potion, 60);
        mob.carry[1] = single_item(w.return_scroll);
        mob.carry[2] = single_item(w.return_scroll);
        for slot in &mut mob.carry[3..10] {
            *slot = single_item(413);
        }
        for slot in &mut mob.carry[10..13] {
            *slot = single_item(2441);
        }
        for slot in &mut mob.carry[13..16] {
            *slot = single_item(412);
        }
        for slot in &mut mob.carry[16..20] {
            *slot = single_item(w.junk);
        }

        if mob.equip[6].index <= 0 {
            mob.equip[6] = single_item(w.plain_weapon);
        }
        let has_sanc = mob.equip[6].effects.iter().any(|e| e.effect == EF_SANC);
        if !has_sanc && let Some(empty_ef) = mob.equip[6].effects.iter_mut().find(|e| e.effect == 0) {
            empty_ef.effect = EF_SANC;
            empty_ef.value = 0;
        }

        clear_mob_extra(&mut acc.mob_extra[0]);
        acc.mob_extra[0].class_master = CLASS_MASTER_MORTAL;
        acc.mob_extra[0].mortal_face = mob.equip[0].index;
        let _ = get_bonus_score_point(&mut mob, &acc.mob_extra[0]);
        acc.chars[0] = mob;
        acc.short_skill = [[0xFFu8; 16]; 4];

        encode_account_file(&acc, &mut raw_buf).map_err(|e| format!("encode_account_file {}: {e}", p.account))?;

        let initial = &p.account[..1];
        let dir = account_root.join(initial);
        fs::create_dir_all(&dir).map_err(|e| format!("não criei {}: {e}", dir.display()))?;
        let path = dir.join(&p.account);
        fs::write(&path, &raw_buf).map_err(|e| format!("não gravei {}: {e}", path.display()))?;
    }
    Ok(())
}
