//! Binary codecs for `STRUCT_MOB` (`1024` B) and `STRUCT_MOBEXTRA` (`536` B).

use super::account_codec::{decode_item, decode_score, encode_item, encode_score};
use super::account_types::{Mob, MobExtra, SaveCelestial};
use super::{MOB_SIZE, MOBEXTRA_SIZE, NAME_LENGTH};

#[inline]
fn rd_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn rd_u16(b: &[u8], off: usize) -> u16 {
    u16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn rd_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

#[inline]
fn rd_i64(b: &[u8], off: usize) -> i64 {
    i64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

#[inline]
fn wr_i16(b: &mut [u8], off: usize, v: i16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_u32(b: &mut [u8], off: usize, v: u32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

#[inline]
fn wr_i64(b: &mut [u8], off: usize, v: i64) {
    b[off..off + 8].copy_from_slice(&v.to_le_bytes());
}

/// Decodes a `1024`-byte `STRUCT_MOB` buffer.
#[must_use]
pub fn decode_mob(b: &[u8]) -> Mob {
    let mut mob = Mob::default();
    mob.mob_name.copy_from_slice(&b[..NAME_LENGTH]);
    mob.clan = b[16] as i8;
    mob.merchant = b[17];
    mob.guild = rd_u16(b, 18);
    mob.class = b[20];
    mob.rsv = b[21];
    mob.quest = rd_u16(b, 22);
    mob.coin = rd_i32(b, 24);
    mob.exp = rd_i64(b, 32);
    mob.home_town_x = rd_i16(b, 40);
    mob.home_town_y = rd_i16(b, 42);
    mob.base_score = decode_score(&b[44..92]);
    mob.current_score = decode_score(&b[92..140]);
    for (i, slot) in mob.equip.iter_mut().enumerate() {
        let start = 140 + i * 8;
        *slot = decode_item(&b[start..start + 8]);
    }
    for (i, slot) in mob.carry.iter_mut().enumerate() {
        let start = 268 + i * 8;
        *slot = decode_item(&b[start..start + 8]);
    }
    mob.learned_skill = [rd_u32(b, 780), rd_u32(b, 784)];
    mob.score_bonus = rd_u16(b, 788);
    mob.special_bonus = rd_u16(b, 790);
    mob.skill_bonus = rd_u16(b, 792);
    mob.critical = b[794];
    mob.save_mana = b[795];
    mob.short_skill.copy_from_slice(&b[796..800]);
    mob.guild_level = b[800];
    mob.magic = b[801];
    mob.regen_hp = b[802];
    mob.regen_mp = b[803];
    mob.resist.copy_from_slice(&b[804..808]);
    mob.dummy.copy_from_slice(&b[808..1020]);
    mob.current_kill = rd_u16(b, 1020);
    mob.total_kill = rd_u16(b, 1022);
    mob
}

/// Encodes a [`Mob`] into a `1024`-byte `STRUCT_MOB` buffer.
pub fn encode_mob(mob: &Mob, b: &mut [u8]) {
    b[..MOB_SIZE].fill(0);
    b[..NAME_LENGTH].copy_from_slice(&mob.mob_name);
    b[16] = mob.clan as u8;
    b[17] = mob.merchant;
    wr_u16(b, 18, mob.guild);
    b[20] = mob.class;
    b[21] = mob.rsv;
    wr_u16(b, 22, mob.quest);
    wr_i32(b, 24, mob.coin);
    wr_i64(b, 32, mob.exp);
    wr_i16(b, 40, mob.home_town_x);
    wr_i16(b, 42, mob.home_town_y);
    encode_score(&mob.base_score, &mut b[44..92]);
    encode_score(&mob.current_score, &mut b[92..140]);
    for (i, slot) in mob.equip.iter().enumerate() {
        let start = 140 + i * 8;
        encode_item(slot, &mut b[start..start + 8]);
    }
    for (i, slot) in mob.carry.iter().enumerate() {
        let start = 268 + i * 8;
        encode_item(slot, &mut b[start..start + 8]);
    }
    wr_u32(b, 780, mob.learned_skill[0]);
    wr_u32(b, 784, mob.learned_skill[1]);
    wr_u16(b, 788, mob.score_bonus);
    wr_u16(b, 790, mob.special_bonus);
    wr_u16(b, 792, mob.skill_bonus);
    b[794] = mob.critical;
    b[795] = mob.save_mana;
    b[796..800].copy_from_slice(&mob.short_skill);
    b[800] = mob.guild_level;
    b[801] = mob.magic;
    b[802] = mob.regen_hp;
    b[803] = mob.regen_mp;
    b[804..808].copy_from_slice(&mob.resist);
    b[808..1020].copy_from_slice(&mob.dummy);
    wr_u16(b, 1020, mob.current_kill);
    wr_u16(b, 1022, mob.total_kill);
}

fn decode_save_celestial(b: &[u8]) -> SaveCelestial {
    let mut sc = SaveCelestial {
        class: rd_i32(b, 0),
        exp: rd_i64(b, 8),
        sp_x: rd_i16(b, 16),
        sp_y: rd_i16(b, 18),
        base_score: decode_score(&b[20..68]),
        learned_skill: rd_u32(b, 68),
        score_bonus: rd_u16(b, 72),
        special_bonus: rd_u16(b, 74),
        skill_bonus: rd_u16(b, 76),
        ..SaveCelestial::default()
    };
    sc.skill_bar1.copy_from_slice(&b[78..82]);
    sc.skill_bar2.copy_from_slice(&b[82..98]);
    sc.soul = b[98] as i8;
    sc.empty.copy_from_slice(&b[99..129]);
    sc
}

fn encode_save_celestial(sc: &SaveCelestial, b: &mut [u8]) {
    wr_i32(b, 0, sc.class);
    wr_i64(b, 8, sc.exp);
    wr_i16(b, 16, sc.sp_x);
    wr_i16(b, 18, sc.sp_y);
    encode_score(&sc.base_score, &mut b[20..68]);
    wr_u32(b, 68, sc.learned_skill);
    wr_u16(b, 72, sc.score_bonus);
    wr_u16(b, 74, sc.special_bonus);
    wr_u16(b, 76, sc.skill_bonus);
    b[78..82].copy_from_slice(&sc.skill_bar1);
    b[82..98].copy_from_slice(&sc.skill_bar2);
    b[98] = sc.soul as u8;
    b[99..129].copy_from_slice(&sc.empty);
}

/// Decodes a `536`-byte `STRUCT_MOBEXTRA` buffer.
#[must_use]
pub fn decode_mob_extra(b: &[u8]) -> MobExtra {
    let mut ex = MobExtra {
        class_master: rd_i16(b, 0),
        citizen: b[2] as i8,
        fame: rd_i32(b, 4),
        soul: b[8] as i8,
        mortal_face: rd_i16(b, 10),
        celestial_levels: [rd_i16(b, 82), rd_i16(b, 84), rd_i16(b, 86)],
        circle: b[126] as i8,
        save_celestial: [decode_save_celestial(&b[160..296]), decode_save_celestial(&b[296..432])],
        last_nt: rd_i64(b, 432),
        nt: rd_i32(b, 440),
        kefra_ticket: rd_i32(b, 444),
        divine_end: rd_i64(b, 448),
        hold: rd_i32(b, 456),
        day_log_exp: rd_i64(b, 464),
        day_log_year_day: rd_i32(b, 472),
        donate_last_time: rd_i64(b, 480),
        donate_count: rd_i32(b, 488),
        ..MobExtra::default()
    };
    for i in 0..4 {
        ex.mortal_quests[i] = b[12 + i] as i8;
    }
    ex.mortal_reserved.copy_from_slice(&b[16..46]);
    for i in 0..5 {
        ex.arch_quests[i] = b[46 + i] as i8;
    }
    ex.arch_reserved.copy_from_slice(&b[51..81]);
    for i in 0..8 {
        ex.celestial_quests[i] = b[88 + i] as i8;
    }
    ex.celestial_reserved.copy_from_slice(&b[96..126]);
    ex.quest_reserved.copy_from_slice(&b[127..157]);
    ex.reserved.copy_from_slice(&b[496..532]);
    ex
}

/// Encodes a [`MobExtra`] into a `536`-byte `STRUCT_MOBEXTRA` buffer.
pub fn encode_mob_extra(ex: &MobExtra, b: &mut [u8]) {
    b[..MOBEXTRA_SIZE].fill(0);
    wr_i16(b, 0, ex.class_master);
    b[2] = ex.citizen as u8;
    wr_i32(b, 4, ex.fame);
    b[8] = ex.soul as u8;
    wr_i16(b, 10, ex.mortal_face);
    for (i, &q) in ex.mortal_quests.iter().enumerate() {
        b[12 + i] = q as u8;
    }
    b[16..46].copy_from_slice(&ex.mortal_reserved);
    for (i, &q) in ex.arch_quests.iter().enumerate() {
        b[46 + i] = q as u8;
    }
    b[51..81].copy_from_slice(&ex.arch_reserved);
    for (i, &lvl) in ex.celestial_levels.iter().enumerate() {
        wr_i16(b, 82 + i * 2, lvl);
    }
    for (i, &q) in ex.celestial_quests.iter().enumerate() {
        b[88 + i] = q as u8;
    }
    b[96..126].copy_from_slice(&ex.celestial_reserved);
    b[126] = ex.circle as u8;
    b[127..157].copy_from_slice(&ex.quest_reserved);
    encode_save_celestial(&ex.save_celestial[0], &mut b[160..296]);
    encode_save_celestial(&ex.save_celestial[1], &mut b[296..432]);
    wr_i64(b, 432, ex.last_nt);
    wr_i32(b, 440, ex.nt);
    wr_i32(b, 444, ex.kefra_ticket);
    wr_i64(b, 448, ex.divine_end);
    wr_i32(b, 456, ex.hold);
    wr_i64(b, 464, ex.day_log_exp);
    wr_i32(b, 472, ex.day_log_year_day);
    wr_i64(b, 480, ex.donate_last_time);
    wr_i32(b, 488, ex.donate_count);
    b[496..532].copy_from_slice(&ex.reserved);
}
