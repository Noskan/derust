//! Bounds-checked outgoing unicast state/inventory/party emitters (`SendFunc.cpp` part 2).

use dbsrv_core::protocol::types::{Affect, Item};

use crate::packets::builders::{encode_affects, fill_mob_equips};
use crate::packets::send_packets::{
    PartyMemberWire, UpdateScoreFields, encode_cnf_add_party, encode_send_affect, encode_send_item,
    encode_send_req_party, encode_set_hp_mode, encode_set_hp_mp, encode_shop_list, encode_standard_parm,
    encode_update_carry, encode_update_equip, encode_update_etc, encode_update_score,
};
use crate::tables::{
    AFFECT_1D, ESCENE_FIELD, ITEM_PLACE_EQUIP, MAX_AFFECT, MAX_CARRY, MAX_EQUIP, MAX_SHOPLIST, MAX_USER,
    MSG_CNF_ADD_PARTY_OPCODE, MSG_REMOVE_PARTY_OPCODE, MSG_SEND_AFFECT_OPCODE, MSG_SEND_ITEM_OPCODE,
    MSG_SEND_REQ_PARTY_OPCODE, MSG_SEND_WAR_INFO_OPCODE, MSG_SET_HP_MODE_OPCODE, MSG_SET_HP_MP_OPCODE,
    MSG_SHOP_LIST_OPCODE, MSG_UPDATE_CARGO_COIN_OPCODE, MSG_UPDATE_CARRY_OPCODE, MSG_UPDATE_EQUIP_OPCODE,
    MSG_UPDATE_ETC_OPCODE, MSG_UPDATE_SCORE_OPCODE,
};
use crate::world::get_village;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::send_client_signal_parm3;
use crate::dispatch::{DispatchSink, DispatchWorld, user_play_sock_ok};

/// Sends single item-slot update to `conn` (`SendFunc.cpp::SendItem`).
pub fn send_item(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    dest_type: i32,
    slot: i32,
    item: &Item,
) {
    if !user_play_sock_ok(world.users, conn) {
        return;
    }
    let buf = encode_send_item(
        MSG_SEND_ITEM_OPCODE,
        conn as i16,
        world.current_time,
        dest_type as i16,
        slot as i16,
        item,
    );
    let _ = sink.send_message(conn, &buf, false);
}

/// Broadcasts equipped visual gear (`60B`) and fixes dead mount slot sync (`SendFunc.cpp::SendEquip`).
pub fn send_equip(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, skip: usize) {
    if conn == 0 || conn >= world.mobs.len() {
        return;
    }
    let mut equip = [0u16; MAX_EQUIP];
    let mut equip2 = [0u8; MAX_EQUIP];
    let send_mount = fill_mob_equips(&world.mobs[conn], &mut equip, &mut equip2) != 0;

    let mut buf = encode_update_equip(
        MSG_UPDATE_EQUIP_OPCODE,
        conn as i16,
        world.current_time,
        &equip,
        &equip2,
    );
    let (tx, ty) = (world.mobs[conn].target_x, world.mobs[conn].target_y);
    grid_multicast_pos(world, sink, tx, ty, &mut buf, skip);

    if send_mount {
        let mitem = world.mobs[conn].mob.equip[14];
        send_item(world, sink, conn, ITEM_PLACE_EQUIP, 14, &mitem);
    }
}

/// Broadcasts live score/affects (`152B`) around AOI then syncs affects (`SendFunc.cpp::SendScore`).
pub fn send_score(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if conn >= world.mobs.len() {
        return;
    }
    let (tx, ty, mut guild, mut guild_level, critical, save_mana, regen_hp, regen_mp, magic, resist, score, aff) = {
        let m = &world.mobs[conn];
        (
            m.target_x,
            m.target_y,
            if m.guild_disable != 0 { 0 } else { m.mob.guild },
            (m.mob.guild_level as i8) as i16 as u16,
            m.mob.critical,
            m.mob.save_mana,
            m.mob.regen_hp,
            m.mob.regen_mp,
            m.mob.magic,
            m.mob.resist,
            m.mob.current_score,
            encode_affects(&m.affect),
        )
    };
    let (req_hp, req_mp) = if conn < MAX_USER { (score.hp, score.mp) } else { (0, 0) };
    if world.br_state != 0 && conn < MAX_USER && (2604..=2648).contains(&tx) && (1708..=1744).contains(&ty) {
        guild = 0;
        guild_level = 0;
    }
    let fields = UpdateScoreFields {
        score: &score,
        critical,
        save_mana,
        affect: aff,
        guild,
        guild_level,
        resist,
        regen_hp,
        regen_mp,
        req_hp,
        req_mp,
        magic: u16::from(magic),
        rsv: 0,
        learned_skill: 0,
    };
    let mut buf = encode_update_score(MSG_UPDATE_SCORE_OPCODE, conn as i16, world.current_time, &fields);
    grid_multicast_pos(world, sink, tx, ty, &mut buf, 0);
    send_affect(world, sink, conn);
}

/// Sends XP, skill/stat points, coin, and hold (`48B`) to `conn` (`SendFunc.cpp::SendEtc`).
pub fn send_etc(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if !user_play_sock_ok(world.users, conn) || conn >= world.mobs.len() {
        return;
    }
    let m = &world.mobs[conn];
    let buf = encode_update_etc(
        MSG_UPDATE_ETC_OPCODE,
        conn as i16,
        world.current_time,
        m.extra.hold as u32,
        m.mob.exp,
        u64::from(m.mob.learned_skill[0]),
        m.mob.score_bonus,
        m.mob.special_bonus,
        m.mob.skill_bonus,
        u16::from(m.mob.magic),
        m.mob.coin,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends warehouse coin balance (`16B`) (`SendFunc.cpp::SendCargoCoin`).
pub fn send_cargo_coin(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if !user_play_sock_ok(world.users, conn) {
        return;
    }
    let buf = encode_standard_parm(
        MSG_UPDATE_CARGO_COIN_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        world.users[conn].coin,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends NPC shop catalog + city tax (`236B`) (`SendFunc.cpp::SendShopList`).
pub fn send_shop_list(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    mob_idx: usize,
    shop_type: i32,
) {
    if !user_play_sock_ok(world.users, conn) || mob_idx >= world.mobs.len() {
        return;
    }
    let npc = &world.mobs[mob_idx];
    let mut shop_items = [Item::empty(); MAX_SHOPLIST];
    for (i, dst) in shop_items.iter_mut().enumerate() {
        let inv_pos = (i % 9) + (i / 9) * MAX_SHOPLIST;
        if inv_pos < MAX_CARRY {
            *dst = npc.mob.carry[inv_pos];
        }
    }
    let village = get_village(npc.target_x, npc.target_y);
    let tax = if (0..world.guild_zones_tax_charge.len() as i32).contains(&village) {
        world.guild_zones_tax_charge[village as usize].0
    } else {
        0
    };
    let buf = encode_shop_list(
        MSG_SHOP_LIST_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        shop_type,
        &shop_items,
        tax,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sanitizes guild ID and sends war/ally status signal (`SendFunc.cpp::SendWarInfo`).
pub fn send_war_info(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, clan: i32) {
    if conn >= world.mobs.len() {
        return;
    }
    let mut guild = usize::from(world.mobs[conn].mob.guild);
    if guild >= world.guild_war.len() || guild >= world.guild_ally.len() {
        world.mobs[conn].mob.guild = 0;
        guild = 0;
    }
    let mut war = if guild > 0 {
        usize::from(world.guild_war[guild])
    } else {
        0
    };
    if war >= world.guild_war.len() {
        war = 0;
    }
    let mut ally = if guild > 0 {
        usize::from(world.guild_ally[guild])
    } else {
        0
    };
    if ally >= world.guild_ally.len() {
        ally = 0;
    }
    let reciprocal_war = if guild != 0 && war != 0 && usize::from(world.guild_war[war]) == guild {
        war as i32
    } else {
        0
    };
    send_client_signal_parm3(
        world,
        sink,
        conn,
        ESCENE_FIELD,
        MSG_SEND_WAR_INFO_OPCODE,
        reciprocal_war,
        clan,
        ally as i32,
    );
}

/// Sends party invitation (`44B`) (`SendFunc.cpp::SendReqParty`).
pub fn send_req_party(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    conn: usize,
    leader_conn: usize,
    party_id: i32,
) {
    if !user_play_sock_ok(world.users, conn) || leader_conn >= world.mobs.len() {
        return;
    }
    let lm = &world.mobs[leader_conn];
    let leader = PartyMemberWire {
        class: lm.mob.class,
        party_pos: 0,
        level: lm.mob.current_score.level,
        max_hp: lm.mob.current_score.max_hp as i16,
        hp: lm.mob.current_score.hp as i16,
        party_id: party_id as i16,
        mob_name: &lm.mob.mob_name,
    };
    let buf = encode_send_req_party(MSG_SEND_REQ_PARTY_OPCODE, ESCENE_FIELD, world.current_time, &leader, 0);
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends member-joined party frame (`40B`, `SendOneMessage`) (`SendFunc.cpp::SendAddParty`).
pub fn send_add_party(
    world: &DispatchWorld<'_>,
    sink: &mut dyn DispatchSink,
    leader_conn: usize,
    conn: usize,
    party_id: i32,
) {
    if !user_play_sock_ok(world.users, leader_conn) || conn >= world.mobs.len() {
        return;
    }
    let mm = &world.mobs[conn];
    let scale = |v: i32| -> i16 { if v > 32_000 { ((v + 1) / 100) as i16 } else { v as i16 } };
    let member = PartyMemberWire {
        class: mm.mob.class,
        party_pos: party_id as i8,
        level: mm.mob.current_score.level,
        max_hp: scale(mm.mob.current_score.max_hp),
        hp: scale(mm.mob.current_score.hp),
        party_id: conn as i16,
        mob_name: &mm.mob.mob_name,
    };
    let buf = encode_cnf_add_party(MSG_CNF_ADD_PARTY_OPCODE, ESCENE_FIELD, world.current_time, &member);
    if !sink.send_one_message(leader_conn, &buf) {
        sink.on_close_user(leader_conn);
    }
}

/// Sends party-leave notice (`16B`) (`SendFunc.cpp::SendRemoveParty`).
pub fn send_remove_party(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize, conn_exit: usize) {
    if !user_play_sock_ok(world.users, conn) {
        return;
    }
    let buf = encode_standard_parm(
        MSG_REMOVE_PARTY_OPCODE,
        ESCENE_FIELD,
        world.current_time,
        conn_exit as i32,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends full inventory carry + coin (`528B`) (`SendFunc.cpp::SendCarry`).
pub fn send_carry(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if !user_play_sock_ok(world.users, conn) || conn >= world.mobs.len() {
        return;
    }
    let m = &world.mobs[conn];
    let buf = encode_update_carry(
        MSG_UPDATE_CARRY_OPCODE,
        conn as i16,
        world.current_time,
        &m.mob.carry,
        m.mob.coin,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Refreshes req HP/MP caps and sends `MSG_SetHpMp` (`28B`) (`SendFunc.cpp::SendSetHpMp`).
pub fn send_set_hp_mp(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if !user_play_sock_ok(world.users, conn) || conn >= world.mobs.len() {
        return;
    }
    sink.on_set_req_hp(world.users, world.mobs, conn);
    sink.on_set_req_mp(world.users, world.mobs, conn);
    let hp = world.mobs[conn].mob.current_score.hp;
    let mp = world.mobs[conn].mob.current_score.mp;
    let req_hp = world.users[conn].req_hp;
    let req_mp = world.users[conn].req_mp;
    let buf = encode_set_hp_mp(
        MSG_SET_HP_MP_OPCODE,
        conn as i16,
        world.current_time,
        hp,
        mp,
        req_hp,
        req_mp,
    );
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends HP + session mode update (`20B`) (`SendFunc.cpp::SendHpMode`).
pub fn send_hp_mode(world: &DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if !user_play_sock_ok(world.users, conn) || conn >= world.mobs.len() {
        return;
    }
    let hp = world.mobs[conn].mob.current_score.hp as u32;
    let mode = world.users[conn].mode as i16;
    let buf = encode_set_hp_mode(MSG_SET_HP_MODE_OPCODE, conn as i16, world.current_time, hp, mode);
    if !sink.send_message(conn, &buf, false) {
        sink.on_close_user(conn);
    }
}

/// Sends 32 affect slots (`268B`), normalizing expired divine buffs (`SendFunc.cpp::SendAffect`).
pub fn send_affect(world: &mut DispatchWorld<'_>, sink: &mut dyn DispatchSink, conn: usize) {
    if conn == 0 || conn >= MAX_USER || conn >= world.mobs.len() {
        return;
    }
    let mut out = [Affect::default(); MAX_AFFECT];
    let divine_end = world.mobs[conn].extra.divine_end;
    for (slot, dst) in world.mobs[conn].affect.iter_mut().zip(out.iter_mut()) {
        if slot.kind == 34 && slot.time >= 32_000_000 {
            if divine_end - world.now_secs <= 3600 {
                slot.time = 450;
                *dst = *slot;
            } else {
                *dst = Affect {
                    kind: slot.kind,
                    level: slot.level,
                    value: slot.value,
                    time: (((divine_end - world.now_secs) / 60 / 60 / 24 * AFFECT_1D) - 1) as u32,
                };
            }
        } else if slot.kind >= 1 {
            *dst = *slot;
        }
    }
    let buf = encode_send_affect(MSG_SEND_AFFECT_OPCODE, conn as i16, world.current_time, &out);
    let _ = sink.send_message(conn, &buf, false);
}
