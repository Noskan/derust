//! Converts `pb::Account` back into [`AccountFile`] + [`SerialSlots`] matching `W2DbConvert.cpp`.

use dbsrv_core::protocol::account_types::{AccountFile, Mob, MobExtra, SaveCelestial};
use dbsrv_core::protocol::mob_codec::{decode_mob, decode_mob_extra};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, Score};
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, MAX_AFFECT, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, MOB_SIZE, MOBEXTRA_SIZE,
    NAME_LENGTH,
};
use dbsrv_core::serials::SerialSlots;
use thiserror::Error;

use crate::pb;
use crate::wire::decode_affects;

/// Errors returned when validating and converting `pb::Account` into fixed wire buffers.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ConvertError {
    #[error("account name too long ({0} >= {ACCOUNTNAME_LENGTH})")]
    AccountNameTooLong(usize),
    #[error("character name too long ({0} >= {NAME_LENGTH})")]
    CharacterNameTooLong(usize),
    #[error("invalid character slot {0}")]
    InvalidCharSlot(u32),
    #[error("empty slot {0} collides with populated character")]
    EmptySlotCollision(u32),
    #[error("item slot {slot} out of bounds for {container} (max {limit})")]
    ItemSlotOutOfBounds {
        container: &'static str,
        slot: u32,
        limit: usize,
    },
}

fn put_bytes(dst: &mut [u8], src: &[u8]) {
    dst.fill(0);
    let n = src.len().min(dst.len());
    dst[..n].copy_from_slice(&src[..n]);
}

fn item_from_proto(p: Option<&pb::Item>) -> Item {
    let Some(it) = p else {
        return Item::empty();
    };
    let mut effects = [ItemEffect::default(); 3];
    for (i, e) in it.effects.iter().take(3).enumerate() {
        effects[i] = ItemEffect {
            effect: e.effect as u8,
            value: e.value as u8,
        };
    }
    Item::new(it.index as i16, effects)
}

fn items_from_proto(
    container: &'static str,
    src: &[pb::StoredItem],
    dst: &mut [Item],
    serials: &mut [u64],
) -> Result<(), ConvertError> {
    let limit = dst.len();
    for s in src {
        let slot = s.slot as usize;
        if slot >= limit {
            return Err(ConvertError::ItemSlotOutOfBounds {
                container,
                slot: s.slot,
                limit,
            });
        }
        dst[slot] = item_from_proto(s.item.as_ref());
        serials[slot] = s.serial;
    }
    Ok(())
}

fn score_from_proto(o: Option<&pb::Score>) -> Score {
    let Some(s) = o else {
        return Score::default();
    };
    let mut special = [0i16; 4];
    for (i, &v) in s.special.iter().take(4).enumerate() {
        special[i] = v as i16;
    }
    Score {
        level: s.level as i16,
        ac: s.ac,
        damage: s.damage,
        merchant: s.merchant as u8,
        attack_run: s.attack_run as u8,
        direction: s.direction as u8,
        chaos_rate: s.chaos_rate as u8,
        max_hp: s.max_hp,
        max_mp: s.max_mp,
        hp: s.hp,
        mp: s.mp,
        str_stat: s.str as i16,
        int_stat: s.int as i16,
        dex_stat: s.dex as i16,
        con_stat: s.con as i16,
        special,
    }
}

fn mob_from_proto_into(o: Option<&pb::Mob>, name: &[u8], m: &mut Mob) {
    *m = Mob::default();
    put_bytes(&mut m.mob_name, name);
    let Some(p) = o else {
        return;
    };
    m.clan = p.clan as i8;
    m.merchant = p.merchant as u8;
    m.guild = p.guild as u16;
    m.class = p.class as u8;
    m.rsv = p.rsv as u8;
    m.quest = p.quest as u16;
    m.coin = p.coin;
    m.exp = p.exp;
    m.home_town_x = p.home_town_x as i16;
    m.home_town_y = p.home_town_y as i16;
    m.base_score = score_from_proto(p.base_score.as_ref());
    m.current_score = score_from_proto(p.current_score.as_ref());
    for (i, &v) in p.learned_skill.iter().take(2).enumerate() {
        m.learned_skill[i] = v;
    }
    m.score_bonus = p.score_bonus as u16;
    m.special_bonus = p.special_bonus as u16;
    m.skill_bonus = p.skill_bonus as u16;
    m.critical = p.critical as u8;
    m.save_mana = p.save_mana as u8;
    put_bytes(&mut m.short_skill, &p.short_skill);
    m.guild_level = p.guild_level as u8;
    m.magic = p.magic as u8;
    m.regen_hp = p.regen_hp as u8;
    m.regen_mp = p.regen_mp as u8;
    put_bytes(&mut m.resist, &p.resist);
    put_bytes(&mut m.dummy, &p.reserved_dummy);
    m.current_kill = p.current_kill as u16;
    m.total_kill = p.total_kill as u16;
}

fn save_celestial_from_proto(o: &pb::SaveCelestial) -> SaveCelestial {
    let mut s = SaveCelestial {
        class: o.class,
        exp: o.exp,
        sp_x: o.spx as i16,
        sp_y: o.spy as i16,
        base_score: score_from_proto(o.base_score.as_ref()),
        learned_skill: o.learned_skill as u32,
        score_bonus: o.score_bonus as u16,
        special_bonus: o.special_bonus as u16,
        skill_bonus: o.skill_bonus as u16,
        skill_bar1: [0; 4],
        skill_bar2: [0; 16],
        soul: o.soul as i8,
        empty: [0; 30],
    };
    put_bytes(&mut s.skill_bar1, &o.skill_bar1);
    put_bytes(&mut s.skill_bar2, &o.skill_bar2);
    put_bytes(&mut s.empty, &o.reserved);
    s
}

fn extra_from_proto_into(o: Option<&pb::MobExtra>, e: &mut MobExtra) {
    *e = MobExtra::default();
    let Some(p) = o else {
        return;
    };
    e.class_master = p.class_master as i16;
    e.citizen = p.citizen as i8;
    e.fame = p.fame;
    e.soul = p.soul as i8;
    e.mortal_face = p.mortal_face as i16;
    e.mortal_quests = [
        p.mortal_newbie as i8,
        p.mortal_terra_mistica as i8,
        p.mortal_molar_gargula as i8,
        p.mortal_pilula_orc as i8,
    ];
    put_bytes(&mut e.mortal_reserved, &p.mortal_reserved);
    e.arch_quests = [
        p.arch_mortal_slot as i8,
        p.arch_mortal_level as i8,
        p.arch_level355 as i8,
        p.arch_level370 as i8,
        p.arch_cristal as i8,
    ];
    put_bytes(&mut e.arch_reserved, &p.arch_reserved);
    e.celestial_levels = [
        p.celestial_arch_level as i16,
        p.celestial_celestial_level as i16,
        p.celestial_sub_celestial_level as i16,
    ];
    e.celestial_quests = [
        p.celestial_lv40 as i8,
        p.celestial_lv90 as i8,
        p.celestial_add120 as i8,
        p.celestial_add150 as i8,
        p.celestial_add180 as i8,
        p.celestial_add200 as i8,
        p.celestial_arcana as i8,
        p.celestial_reset as i8,
    ];
    put_bytes(&mut e.celestial_reserved, &p.celestial_reserved);
    e.circle = p.circle as i8;
    put_bytes(&mut e.quest_reserved, &p.quest_reserved);
    for (i, sc) in p.save_celestial.iter().take(2).enumerate() {
        e.save_celestial[i] = save_celestial_from_proto(sc);
    }
    e.last_nt = p.last_nt;
    e.nt = p.nt;
    e.kefra_ticket = p.kefra_ticket;
    e.divine_end = p.divine_end;
    e.hold = p.hold as i32;
    e.day_log_exp = p.day_log_exp;
    e.day_log_year_day = p.day_log_year_day;
    e.donate_last_time = p.donate_last_time;
    e.donate_count = p.donate_count;
    put_bytes(&mut e.reserved, &p.reserved);
}

/// Converts a `pb::Account` into fresh `(AccountFile, SerialSlots)`.
///
/// # Errors
///
/// Returns [`ConvertError`] if names exceed fixed bounds or any slot exceeds capacity.
pub fn proto_to_account(o: &pb::Account) -> Result<(AccountFile, SerialSlots), ConvertError> {
    let mut file = AccountFile::default();
    let mut serials = SerialSlots::default();
    proto_to_account_into(o, &mut file, &mut serials)?;
    Ok((file, serials))
}

/// Converts `pb::Account` into caller-owned `file` and `serials` buffers.
///
/// # Errors
///
/// Returns [`ConvertError`] on invalid names, empty-slot collisions, or out-of-range item slots.
pub fn proto_to_account_into(
    o: &pb::Account,
    file: &mut AccountFile,
    serials: &mut SerialSlots,
) -> Result<(), ConvertError> {
    *file = AccountFile::default();
    serials.serials.fill(0);

    if o.name.len() >= ACCOUNTNAME_LENGTH {
        return Err(ConvertError::AccountNameTooLong(o.name.len()));
    }
    put_bytes(&mut file.info.account_name, &o.name);
    if !o.numeric_set {
        file.info.numeric_token[0] = (-1i8) as u8;
    }
    file.info.year = o.year;
    file.info.year_day = o.year_day;

    for c in &o.characters {
        let slot = c.slot as usize;
        if slot >= MOB_PER_ACCOUNT {
            return Err(ConvertError::InvalidCharSlot(c.slot));
        }
        if c.name.len() >= NAME_LENGTH {
            return Err(ConvertError::CharacterNameTooLong(c.name.len()));
        }
        let mob = &mut file.chars[slot];
        mob_from_proto_into(c.mob.as_ref(), &c.name, mob);
        let eq_start = SerialSlots::equip_offset(slot, 0);
        let ca_start = SerialSlots::carry_offset(slot, 0);
        items_from_proto(
            "equip",
            &c.equip,
            &mut mob.equip[..MAX_EQUIP],
            &mut serials.serials[eq_start..eq_start + MAX_EQUIP],
        )?;
        items_from_proto(
            "carry",
            &c.carry,
            &mut mob.carry[..MAX_CARRY],
            &mut serials.serials[ca_start..ca_start + MAX_CARRY],
        )?;
        for (i, a) in c.affects.iter().take(MAX_AFFECT).enumerate() {
            file.affects[slot][i] = Affect {
                kind: a.r#type as u8,
                level: a.level as u8,
                value: a.value as u16,
                time: a.time,
            };
        }
        put_bytes(&mut file.short_skill[slot], &c.short_skill);
        extra_from_proto_into(c.extra.as_ref(), &mut file.mob_extra[slot]);
    }

    if !o.empty_slots.is_empty() {
        let mut scratch_mob = [0u8; MOB_SIZE];
        let mut scratch_extra = [0u8; MOBEXTRA_SIZE];
        let mut scratch_af = [0u8; MAX_AFFECT * 8];
        for e in &o.empty_slots {
            let slot = e.slot as usize;
            if slot >= MOB_PER_ACCOUNT {
                return Err(ConvertError::InvalidCharSlot(e.slot));
            }
            if file.chars[slot].mob_name[0] != 0 {
                return Err(ConvertError::EmptySlotCollision(e.slot));
            }
            put_bytes(&mut scratch_mob, &e.mob);
            file.chars[slot] = decode_mob(&scratch_mob);
            put_bytes(&mut file.short_skill[slot], &e.short_skill);
            put_bytes(&mut scratch_af, &e.affects);
            file.affects[slot] = decode_affects(&scratch_af);
            put_bytes(&mut scratch_extra, &e.extra);
            file.mob_extra[slot] = decode_mob_extra(&scratch_extra);
        }
    }

    let cg_start = SerialSlots::cargo_offset(0);
    items_from_proto(
        "cargo",
        &o.cargo,
        &mut file.cargo[..MAX_CARGO],
        &mut serials.serials[cg_start..cg_start + MAX_CARGO],
    )?;
    file.coin = o.cargo_coin;
    file.donate = o.donate;
    put_bytes(&mut file.temp_key, &o.temp_key);
    Ok(())
}
