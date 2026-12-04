//! Converts [`AccountFile`] + [`SerialSlots`] into `pb::Account` matching `W2DbConvert.cpp`.

use dbsrv_core::protocol::account_types::{AccountFile, Mob, MobExtra, SaveCelestial};
use dbsrv_core::protocol::mob_codec::{encode_mob, encode_mob_extra};
use dbsrv_core::protocol::types::{Item, Score};
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, MAX_AFFECT, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, MOB_SIZE, MOBEXTRA_SIZE,
    NAME_LENGTH,
};
use dbsrv_core::serials::SerialSlots;

use crate::pb;
use crate::wire::encode_affects;

fn cstr_into(buf: &[u8], dst: &mut Vec<u8>) {
    dst.clear();
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    dst.extend_from_slice(&buf[..end]);
}

fn reserved_into(buf: &[u8], dst: &mut Vec<u8>) {
    dst.clear();
    if !buf.iter().all(|&b| b == 0) {
        dst.extend_from_slice(buf);
    }
}

fn set_slice(dst: &mut Vec<u8>, src: &[u8]) {
    dst.clear();
    dst.extend_from_slice(src);
}

fn items_to_proto_into(items: &[Item], serials: &[u64], out: &mut Vec<pb::StoredItem>) {
    let mut count = 0usize;
    for (slot, (it, &serial)) in items.iter().zip(serials.iter()).enumerate() {
        if *it == Item::empty() {
            continue;
        }
        if count == out.len() {
            out.push(pb::StoredItem {
                serial,
                slot: slot as u32,
                item: Some(pb::Item {
                    index: i32::from(it.index),
                    effects: it
                        .effects
                        .iter()
                        .map(|e| pb::ItemEffect {
                            effect: u32::from(e.effect),
                            value: u32::from(e.value),
                        })
                        .collect(),
                }),
            });
        } else {
            let dst = &mut out[count];
            dst.serial = serial;
            dst.slot = slot as u32;
            let pi = dst.item.get_or_insert_with(pb::Item::default);
            pi.index = i32::from(it.index);
            pi.effects.clear();
            for e in &it.effects {
                pi.effects.push(pb::ItemEffect {
                    effect: u32::from(e.effect),
                    value: u32::from(e.value),
                });
            }
        }
        count += 1;
    }
    out.truncate(count);
}

fn score_to_proto_into(s: &Score, dst: &mut Option<pb::Score>) {
    let ps = dst.get_or_insert_with(pb::Score::default);
    ps.level = i32::from(s.level);
    ps.ac = s.ac;
    ps.damage = s.damage;
    ps.merchant = u32::from(s.merchant);
    ps.attack_run = u32::from(s.attack_run);
    ps.direction = u32::from(s.direction);
    ps.chaos_rate = u32::from(s.chaos_rate);
    ps.max_hp = s.max_hp;
    ps.max_mp = s.max_mp;
    ps.hp = s.hp;
    ps.mp = s.mp;
    ps.str = i32::from(s.str_stat);
    ps.int = i32::from(s.int_stat);
    ps.dex = i32::from(s.dex_stat);
    ps.con = i32::from(s.con_stat);
    ps.special.clear();
    ps.special.extend(s.special.iter().map(|&v| i32::from(v)));
}

fn mob_to_proto_into(m: &Mob, dst: &mut Option<pb::Mob>) {
    let mut ls_len = m.learned_skill.len();
    while ls_len > 0 && m.learned_skill[ls_len - 1] == 0 {
        ls_len -= 1;
    }
    let pm = dst.get_or_insert_with(pb::Mob::default);
    pm.clan = i32::from(m.clan);
    pm.merchant = u32::from(m.merchant);
    pm.guild = u32::from(m.guild);
    pm.class = u32::from(m.class);
    pm.rsv = u32::from(m.rsv);
    pm.quest = u32::from(m.quest);
    pm.coin = m.coin;
    pm.exp = m.exp;
    pm.home_town_x = i32::from(m.home_town_x);
    pm.home_town_y = i32::from(m.home_town_y);
    score_to_proto_into(&m.base_score, &mut pm.base_score);
    score_to_proto_into(&m.current_score, &mut pm.current_score);
    pm.learned_skill.clear();
    pm.learned_skill.extend_from_slice(&m.learned_skill[..ls_len]);
    pm.score_bonus = u32::from(m.score_bonus);
    pm.special_bonus = u32::from(m.special_bonus);
    pm.skill_bonus = u32::from(m.skill_bonus);
    pm.critical = u32::from(m.critical);
    pm.save_mana = u32::from(m.save_mana);
    set_slice(&mut pm.short_skill, &m.short_skill);
    pm.guild_level = u32::from(m.guild_level);
    pm.magic = u32::from(m.magic);
    pm.regen_hp = u32::from(m.regen_hp);
    pm.regen_mp = u32::from(m.regen_mp);
    set_slice(&mut pm.resist, &m.resist);
    reserved_into(&m.dummy, &mut pm.reserved_dummy);
    pm.current_kill = u32::from(m.current_kill);
    pm.total_kill = u32::from(m.total_kill);
}

fn save_celestial_to_proto_into(s: &SaveCelestial, ps: &mut pb::SaveCelestial) {
    ps.class = s.class;
    ps.exp = s.exp;
    ps.spx = i32::from(s.sp_x);
    ps.spy = i32::from(s.sp_y);
    score_to_proto_into(&s.base_score, &mut ps.base_score);
    ps.learned_skill = s.learned_skill as i32;
    ps.score_bonus = u32::from(s.score_bonus);
    ps.special_bonus = u32::from(s.special_bonus);
    ps.skill_bonus = u32::from(s.skill_bonus);
    set_slice(&mut ps.skill_bar1, &s.skill_bar1);
    set_slice(&mut ps.skill_bar2, &s.skill_bar2);
    ps.soul = i32::from(s.soul);
    reserved_into(&s.empty, &mut ps.reserved);
}

fn extra_to_proto_into(e: &MobExtra, dst: &mut Option<pb::MobExtra>) {
    let pe = dst.get_or_insert_with(pb::MobExtra::default);
    pe.class_master = i32::from(e.class_master);
    pe.citizen = i32::from(e.citizen);
    pe.fame = e.fame;
    pe.soul = i32::from(e.soul);
    pe.mortal_face = i32::from(e.mortal_face);
    pe.mortal_newbie = i32::from(e.mortal_quests[0]);
    pe.mortal_terra_mistica = i32::from(e.mortal_quests[1]);
    pe.mortal_molar_gargula = i32::from(e.mortal_quests[2]);
    pe.mortal_pilula_orc = i32::from(e.mortal_quests[3]);
    reserved_into(&e.mortal_reserved, &mut pe.mortal_reserved);
    pe.arch_mortal_slot = i32::from(e.arch_quests[0]);
    pe.arch_mortal_level = i32::from(e.arch_quests[1]);
    pe.arch_level355 = i32::from(e.arch_quests[2]);
    pe.arch_level370 = i32::from(e.arch_quests[3]);
    pe.arch_cristal = i32::from(e.arch_quests[4]);
    reserved_into(&e.arch_reserved, &mut pe.arch_reserved);
    pe.celestial_arch_level = i32::from(e.celestial_levels[0]);
    pe.celestial_celestial_level = i32::from(e.celestial_levels[1]);
    pe.celestial_sub_celestial_level = i32::from(e.celestial_levels[2]);
    pe.celestial_lv40 = i32::from(e.celestial_quests[0]);
    pe.celestial_lv90 = i32::from(e.celestial_quests[1]);
    pe.celestial_add120 = i32::from(e.celestial_quests[2]);
    pe.celestial_add150 = i32::from(e.celestial_quests[3]);
    pe.celestial_add180 = i32::from(e.celestial_quests[4]);
    pe.celestial_add200 = i32::from(e.celestial_quests[5]);
    pe.celestial_arcana = i32::from(e.celestial_quests[6]);
    pe.celestial_reset = i32::from(e.celestial_quests[7]);
    reserved_into(&e.celestial_reserved, &mut pe.celestial_reserved);
    pe.circle = i32::from(e.circle);
    reserved_into(&e.quest_reserved, &mut pe.quest_reserved);
    pe.save_celestial
        .resize_with(e.save_celestial.len(), pb::SaveCelestial::default);
    for (src, pdst) in e.save_celestial.iter().zip(pe.save_celestial.iter_mut()) {
        save_celestial_to_proto_into(src, pdst);
    }
    pe.last_nt = e.last_nt;
    pe.nt = e.nt;
    pe.kefra_ticket = e.kefra_ticket;
    pe.divine_end = e.divine_end;
    pe.hold = e.hold as u32;
    pe.day_log_exp = e.day_log_exp;
    pe.day_log_year_day = e.day_log_year_day;
    pe.donate_last_time = e.donate_last_time;
    pe.donate_count = e.donate_count;
    reserved_into(&e.reserved, &mut pe.reserved);
}

/// Converts [`AccountFile`] and [`SerialSlots`] into a fresh `pb::Account`.
#[must_use]
pub fn account_to_proto(file: &AccountFile, serials: &SerialSlots, version: u64) -> pb::Account {
    let mut out = pb::Account::default();
    account_to_proto_into(file, serials, version, &mut out);
    out
}

/// Populates `out` in place from [`AccountFile`] and [`SerialSlots`], reusing allocated `Vec`s.
pub fn account_to_proto_into(file: &AccountFile, serials: &SerialSlots, version: u64, out: &mut pb::Account) {
    cstr_into(&file.info.account_name[..ACCOUNTNAME_LENGTH], &mut out.name);
    out.version = version;
    out.cargo_coin = file.coin;
    out.donate = file.donate;
    out.year = file.info.year;
    out.year_day = file.info.year_day;
    reserved_into(&file.temp_key, &mut out.temp_key);
    out.empty_slots.clear();

    let mut char_count = 0usize;
    let default_mob = Mob::default();
    let default_af = dbsrv_core::protocol::types::Affect::default();

    for slot in 0..MOB_PER_ACCOUNT {
        let mob = &file.chars[slot];
        if mob.mob_name[0] == 0 {
            let mut rmob = Vec::new();
            if *mob != default_mob {
                let mut mob_buf = [0u8; MOB_SIZE];
                encode_mob(mob, &mut mob_buf);
                reserved_into(&mob_buf, &mut rmob);
            }
            let rshort = if file.short_skill[slot].iter().all(|&b| b == 0) {
                Vec::new()
            } else {
                file.short_skill[slot].to_vec()
            };
            let mut raf = Vec::new();
            if file.affects[slot].iter().any(|a| *a != default_af) {
                let mut af_buf = [0u8; MAX_AFFECT * 8];
                encode_affects(&file.affects[slot], &mut af_buf);
                reserved_into(&af_buf, &mut raf);
            }
            let mut extra_buf = [0u8; MOBEXTRA_SIZE];
            encode_mob_extra(&file.mob_extra[slot], &mut extra_buf);
            let mut rex = Vec::new();
            reserved_into(&extra_buf, &mut rex);
            if !(rmob.is_empty() && rshort.is_empty() && raf.is_empty() && rex.is_empty()) {
                out.empty_slots.push(pb::EmptySlot {
                    slot: slot as u32,
                    mob: rmob,
                    short_skill: rshort,
                    affects: raf,
                    extra: rex,
                });
            }
            continue;
        }
        let eq_start = SerialSlots::equip_offset(slot, 0);
        let ca_start = SerialSlots::carry_offset(slot, 0);
        let mut af_n = MAX_AFFECT;
        while af_n > 0 && file.affects[slot][af_n - 1] == default_af {
            af_n -= 1;
        }
        if char_count == out.characters.len() {
            out.characters.push(pb::Character::default());
        }
        let pc = &mut out.characters[char_count];
        pc.slot = slot as u32;
        cstr_into(&mob.mob_name[..NAME_LENGTH], &mut pc.name);
        mob_to_proto_into(mob, &mut pc.mob);
        items_to_proto_into(
            &mob.equip[..MAX_EQUIP],
            &serials.serials[eq_start..eq_start + MAX_EQUIP],
            &mut pc.equip,
        );
        items_to_proto_into(
            &mob.carry[..MAX_CARRY],
            &serials.serials[ca_start..ca_start + MAX_CARRY],
            &mut pc.carry,
        );
        pc.affects.clear();
        for a in &file.affects[slot][..af_n] {
            pc.affects.push(pb::Affect {
                r#type: u32::from(a.kind),
                level: u32::from(a.level),
                value: u32::from(a.value),
                time: a.time,
            });
        }
        set_slice(&mut pc.short_skill, &file.short_skill[slot]);
        extra_to_proto_into(&file.mob_extra[slot], &mut pc.extra);
        char_count += 1;
    }
    out.characters.truncate(char_count);

    let cg_start = SerialSlots::cargo_offset(0);
    items_to_proto_into(
        &file.cargo[..MAX_CARGO],
        &serials.serials[cg_start..cg_start + MAX_CARGO],
        &mut out.cargo,
    );
    let tok0 = file.info.numeric_token[0] as i8;
    out.numeric_set = tok0 != -1 && tok0 != 0;
}
