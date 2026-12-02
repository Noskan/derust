//! Safe Rust spawn, item, and movement packet builders (`GetFunc.cpp:950-1272`).

use dbsrv_core::protocol::types::Affect;

use crate::entities::{GroundItem, ServerMob, UserSessionView, get_cur_kill, get_guilty, get_pk_point, get_tot_kill};
use crate::items::visual::{visual_anct_code, visual_item_code};
use crate::tables::{ESCENE_FIELD, MAX_AFFECT, MAX_EQUIP, MAX_GUILDZONE, MAX_USER, STATE_CLOSED, STATE_OPEN};
use crate::world::get_village;

use super::{MsgAction, MsgCreateItem, MsgCreateMob, MsgCreateMobTrade, copy_cstr_prefix};

/// Packs `[Affect; MAX_AFFECT]` into compact `[u16; MAX_AFFECT]` network words (`GetFunc.cpp::GetAffect`).
#[must_use]
pub fn encode_affects(affects: &[Affect; MAX_AFFECT]) -> [u16; MAX_AFFECT] {
    let mut out = [0u16; MAX_AFFECT];
    for (dst, aff) in out.iter_mut().zip(affects) {
        let ty = u16::from(aff.kind);
        let time = aff.time.min(2_550_000) as u16 & 0xFF;
        *dst = (ty << 8).wrapping_add(time);
    }
    out
}

pub(crate) fn fill_mob_equips(src: &ServerMob, equip: &mut [u16; MAX_EQUIP], equip2: &mut [u8; 16]) -> i32 {
    let mut self_dead = 0;
    for i in 0..MAX_EQUIP {
        let item = &src.mob.equip[i];
        equip[i] = visual_item_code(item, i as i32) as u16;
        equip2[i] = visual_anct_code(item) as u8;
        if i == 14 && (2360..2390).contains(&equip[i]) {
            let hp = i16::from_le_bytes([item.effects[0].effect, item.effects[0].value]);
            if hp <= 0 {
                equip[i] = 0;
                self_dead = 1;
                continue;
            }
            let sanc = (i32::from(item.effects[1].effect) / 10).clamp(0, 13);
            equip[i] = (i32::from(equip[i]) + (sanc << 12)) as u16;
        }
    }
    self_dead
}

/// Builds `MSG_CreateMob` and returns `1` if the mob's mount is dead (`GetFunc.cpp::GetCreateMob`).
#[must_use]
pub fn build_create_mob(
    mobs: &mut [ServerMob],
    mob_idx: usize,
    current_time: u32,
    br_state: i32,
) -> (MsgCreateMob, i32) {
    let mut msg = MsgCreateMob {
        id: ESCENE_FIELD,
        client_tick: current_time,
        mob_id: mob_idx as u16,
        pos_x: mobs[mob_idx].target_x as i16,
        pos_y: mobs[mob_idx].target_y as i16,
        mob_name: mobs[mob_idx].mob.mob_name,
        ..MsgCreateMob::default()
    };

    if mob_idx < MAX_USER {
        let ck = get_cur_kill(mobs, mob_idx) as u8;
        let tk = get_tot_kill(mobs, mob_idx);
        let chaos = if get_guilty(mobs, mob_idx) > 0 {
            0
        } else {
            get_pk_point(mobs, mob_idx) as u8
        };
        msg.mob_name[12] = chaos;
        msg.mob_name[13] = ck;
        msg.mob_name[14] = (tk % 256) as u8;
        msg.mob_name[15] = (tk / 256) as u8;
    }

    let m = &mobs[mob_idx];
    msg.score = m.mob.current_score;
    msg.guild = if m.guild_disable == 1 { 0 } else { m.mob.guild };
    msg.guild_level = if m.guild_disable == 1 {
        0
    } else {
        m.mob.guild_level as i8
    };
    if mob_idx >= MAX_USER {
        msg.score.ac = if m.mob.clan == 4 { 0 } else { 1 };
    }
    if m.mob.guild_level == 9 {
        msg.create_type |= 0x80;
    } else if m.mob.guild_level >= 6 {
        msg.create_type |= 0x40;
    }
    msg.server = m.extra.citizen as u8;
    copy_cstr_prefix(&mut msg.nick, &m.tab);

    let self_dead = fill_mob_equips(m, &mut msg.equip, &mut msg.equip2);
    msg.affect = encode_affects(&m.affect);

    if br_state != 0 && (2604..=2648).contains(&m.target_x) && (1708..=1744).contains(&m.target_y) {
        msg.mob_name.fill(0);
        msg.mob_name[..6].copy_from_slice(b"??????");
        msg.equip[15] = 0;
        msg.guild = 0;
    }
    (msg, self_dead)
}

/// Builds `MSG_CreateMobTrade` for player vendor stalls (`GetFunc.cpp::GetCreateMobTrade`).
#[must_use]
pub fn build_create_mob_trade(
    mobs: &[ServerMob],
    users: &[UserSessionView],
    mob_idx: usize,
    current_time: u32,
) -> (MsgCreateMobTrade, i32) {
    if mob_idx >= MAX_USER {
        return (MsgCreateMobTrade::default(), 0);
    }
    let m = &mobs[mob_idx];
    let mut base = MsgCreateMob {
        id: ESCENE_FIELD,
        client_tick: current_time,
        mob_id: mob_idx as u16,
        pos_x: m.target_x as i16,
        pos_y: m.target_y as i16,
        mob_name: m.mob.mob_name,
        score: m.mob.current_score,
        guild: if m.guild_disable == 1 { 0 } else { m.mob.guild },
        server: m.extra.citizen as u8,
        ..MsgCreateMob::default()
    };
    let ck = get_cur_kill(mobs, mob_idx) as u8;
    let tk = get_tot_kill(mobs, mob_idx);
    let pk = get_pk_point(mobs, mob_idx) as u8;
    base.mob_name[12] = pk;
    base.mob_name[13] = ck;
    base.mob_name[14] = (tk % 256) as u8;
    base.mob_name[15] = (tk / 256) as u8;
    if m.mob.guild_level == 9 {
        base.create_type |= 0x80;
    }
    if m.mob.guild_level != 0 {
        base.create_type |= 0x40;
    }
    let self_dead = fill_mob_equips(m, &mut base.equip, &mut base.equip2);
    copy_cstr_prefix(&mut base.nick, &m.tab);
    base.affect = encode_affects(&m.affect);

    let mut msg = MsgCreateMobTrade {
        base,
        ..MsgCreateMobTrade::default()
    };
    if let Some(u) = users.get(mob_idx) {
        let len = u.auto_trade_title.len().saturating_sub(1);
        copy_cstr_prefix(&mut msg.desc[..len], &u.auto_trade_title);
    }
    (msg, self_dead)
}

/// Builds `MSG_CreateItem`, applying city victory-banner metadata for item `3145` (`GetFunc.cpp::GetCreateItem`).
#[must_use]
pub fn build_create_item(
    ground_items: &[GroundItem],
    idx: usize,
    guild_zones_charge: &[(i32, i32); MAX_GUILDZONE],
    server_index: i32,
) -> MsgCreateItem {
    let it = &ground_items[idx];
    let mut msg = MsgCreateItem {
        id: ESCENE_FIELD,
        grid_x: it.pos_x as u16,
        grid_y: it.pos_y as u16,
        item_id: (idx + 10_000) as u16,
        rotate: it.rotate as u8,
        item: it.item,
        state: it.state as u8,
        height: (-204i16) as u8,
        ..MsgCreateItem::default()
    };

    if it.item.index == 3145 {
        let zone = get_village(it.pos_x, it.pos_y);
        let (victory, charge_guild) = if zone >= 0 && (zone as usize) < MAX_GUILDZONE {
            (guild_zones_charge[zone as usize].0, guild_zones_charge[zone as usize].1)
        } else {
            (0, 0)
        };
        msg.item.index = (3145 + victory) as i16;
        msg.state = STATE_CLOSED as u8;
        msg.item.effects[0].effect = 56;
        msg.item.effects[1].effect = 57;
        msg.item.effects[0].value = ((charge_guild + (server_index << 12)) >> 8) as u8;
        msg.item.effects[1].value = charge_guild as u8;
    }
    if it.item.index == 5700 {
        return msg;
    }
    if i32::from(msg.state) == STATE_OPEN {
        msg.height = it.height as u8;
        msg.create = 0;
    }
    msg
}

/// Builds `MSG_Action` teleport/move snapshot (`GetFunc.cpp::GetAction`).
#[must_use]
pub fn build_action(mob: &ServerMob, mob_idx: usize, target_x: i16, target_y: i16, current_time: u32) -> MsgAction {
    MsgAction {
        id: mob_idx as i16,
        client_tick: current_time,
        pos_x: mob.target_x as i16,
        pos_y: mob.target_y as i16,
        target_x,
        target_y,
        speed: 2,
        effect: 1,
        route: [0; 24],
    }
}
