//! Character/Account DB login handlers (`_MSG_DBCNFAccountLogin`, `_MSG_DBCNFCharacterLogin`) (`ProcessDBMessage.cpp`).

#[path = "db_message_login_spawn.rs"]
mod db_message_login_spawn;

use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_MORTAL, CLASS_MASTER_SCELESTIAL,
    MAX_CARRY, MAX_EQUIP,
};

use crate::dispatch::unicast::send_client_message;
use crate::entities::progression::compute_mob_current_score;
use crate::packets::db_login_packets::{DbCnfAccountLogin, DbCnfCharacterLogin};
use crate::packets::send_packets::encode_standard_parm2;
use crate::scores::bonus_points::{get_bonus_score_point, get_bonus_skill_point, get_hp_mp};
use crate::systems::session_core::is_free;
use crate::systems::session_lifecycle::close_user;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::db_message_tables::{
    EF_CURKILL, EF_HTOTKILL, EF_LTOTKILL, KILL_MARK, MSG_CNF_ACCOUNT_LOGIN_OPCODE, MSG_TRANSPER_CHARACTER_OPCODE,
    NN_MAC_BLOCK, NN_TRY_RECONNECT, SKIPCHECKTICK, USER_SELCHAR,
};
use crate::tables::effects::{EF_DAMAGE, EF_DAMAGE2, EF_DAMAGEADD};
use crate::tables::{ESCENE_FIELD, MAX_CLASS, MAX_GUILDZONE, MAX_ITEMLIST, MOB_USER, MSG_ACTION_OPCODE};

fn normalize_weapon_damage(item: &mut Item, item_list: &crate::tables::item_list::ItemList) {
    let idx = item.index;
    if idx > 0 && (idx as usize) < MAX_ITEMLIST {
        let npos = item_list.get(i32::from(idx)).map_or(0, |e| e.pos);
        if npos == 64 || npos == 192 {
            for eff in &mut item.effects {
                if eff.effect == EF_DAMAGEADD || eff.effect == EF_DAMAGE2 {
                    eff.effect = EF_DAMAGE;
                }
            }
        }
    }
}

pub(crate) fn handle_db_cnf_account_login(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    conn: usize,
    buf: &[u8],
) {
    let Some(mut msg) = DbCnfAccountLogin::decode(buf) else {
        return;
    };
    if cstr_bytes(&msg.account_name) != cstr_bytes(&ctx.world.users[conn].account_name) {
        if let Some(raw) = ctx.world.lang.get_raw(NN_TRY_RECONNECT).map(<[u8]>::to_vec) {
            ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
        }
        sink.on_flush_socket(conn);
        close_user(ctx, sink, conn);
        return;
    }

    let u_mac = ctx.session.ext[conn].mac;
    for mac in &ctx.session.blocked_macs {
        if *mac != [0; 4] && *mac == u_mac {
            if let Some(raw) = ctx.world.lang.get_raw(NN_MAC_BLOCK).map(<[u8]>::to_vec) {
                ctx.world.with_dispatch(|w| send_client_message(w, sink, conn, &raw));
            }
            sink.on_flush_socket(conn);
            close_user(ctx, sink, conn);
            // Match C++ `break;` fall-through on ProcessDBMessage.cpp:381.
            break;
        }
    }

    let ext = &mut ctx.session.ext[conn];
    ext.is_bill_connect = 0;
    ext.whisper = 0;
    ext.guild_chat = 0;
    ext.chatting = 0;
    ext.unk5_0 = 0;
    ext.last_client_tick = 0;
    ctx.world.users[conn].party_chat = 0;
    ctx.world.users[conn].king_chat = 0;
    ext.admin = 0;
    ctx.world.users[conn].unk_2728 = 0;
    ctx.world.users[conn].only_trade = 1;
    ctx.world.users[conn].mode = USER_SELCHAR;

    for it in &mut msg.cargo {
        normalize_weapon_damage(it, ctx.world.item_list);
        if ctx.session.ev_delete != 0 && (470..=500).contains(&it.index) {
            it.index = 0;
        }
    }

    let fwd = msg.encode_forward(
        buf,
        MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        ESCENE_FIELD + 2,
        ctx.world.state.current_time,
    );
    let _ = sink.send_one_message(conn, &fwd);

    ctx.world.users[conn].cargo = msg.cargo;
    ctx.world.users[conn].coin = msg.coin;
    ctx.session.ext[conn].unk_1816 = 0;
    ctx.session.ext[conn].sel_char = msg.sel.clone();

    if ctx.session.billing > 0 && is_free(&msg.sel, ctx.world.state.free_exp) != 0 {
        let code = if ctx.session.charsel_bill == 0 { 8 } else { 1 };
        let _ = sink.on_send_billing(conn, &msg.account_name, code, 1);
        ctx.session.ext[conn].unk_2732 = ctx.session.sec_counter;
    }

    let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
    sink.on_user_log(
        &format!(
            "CNFAccountLogin Mac: {}.{}.{}.{}",
            u_mac[0], u_mac[1], u_mac[2], u_mac[3]
        ),
        &acc,
        ctx.world.users[conn].ip,
    );
    if ctx.session.transper_character != 0 {
        let sm = encode_standard_parm2(
            MSG_TRANSPER_CHARACTER_OPCODE,
            ESCENE_FIELD + 1,
            ctx.world.state.current_time,
            0,
            0,
        );
        let _ = sink.send_one_message(conn, &sm);
    }
    if let Some(soa) = ctx.soa.as_deref_mut() {
        soa.update_slot_from_world(conn, ctx.world.users, ctx.world.mobs, &ctx.session.ext);
    }
}

pub(crate) fn handle_db_cnf_character_login(
    ctx: &mut SessionContext<'_, '_>,
    sink: &mut dyn SessionSink,
    conn: usize,
    buf: &[u8],
) {
    let Some(mut msg) = DbCnfCharacterLogin::decode(buf) else {
        return;
    };
    for it in &mut msg.mob.equip[..MAX_EQUIP] {
        normalize_weapon_damage(it, ctx.world.item_list);
    }
    for it in &mut msg.mob.carry[..MAX_CARRY - 1] {
        normalize_weapon_damage(it, ctx.world.item_list);
        if ctx.session.ev_delete != 0 && (470..=500).contains(&it.index) {
            it.index = 0;
        }
    }

    let cm = msg.mob_extra.class_master;
    if cm == CLASS_MASTER_MORTAL || cm == CLASS_MASTER_ARCH {
        msg.mob.equip[0].effects[1].effect = 98;
        msg.mob.equip[0].effects[1].value = 0;
        msg.mob.equip[0].effects[2].effect = 106;
        msg.mob.equip[0].effects[2].value = msg.mob.equip[0].index as u8;
    } else if matches!(
        cm,
        CLASS_MASTER_CELESTIAL | CLASS_MASTER_SCELESTIAL | CLASS_MASTER_CELESTIAL_CS
    ) {
        msg.mob.equip[0].effects[1].effect = 98;
        msg.mob.equip[0].effects[1].value = 3;
        msg.mob.equip[0].effects[2].effect = 106;
        msg.mob.equip[0].effects[2].value = msg.mob.equip[0].index as u8;
    }
    if msg.mob.current_score.hp <= 0 {
        msg.mob.current_score.hp = 2;
    }

    let mob_guild = msg.mob.guild;
    ctx.world.mobs[conn].mob = msg.mob;
    ctx.world.mobs[conn].extra = msg.mob_extra;
    ctx.world.mobs[conn].affect = msg.affect;
    ctx.world.mobs[conn].tab.fill(0);
    ctx.world.mobs[conn].snd.fill(0);
    ctx.world.mobs[conn].mob.base_score.merchant = 0;
    ctx.world.mobs[conn].quest_flag = 0;
    ctx.world.mobs[conn].mode = MOB_USER;
    ctx.world.mobs[conn].last_time = ctx.world.state.current_time as i32;

    {
        let ext = &mut ctx.session.ext[conn];
        ext.donate = msg.donate;
        ext.message = 0;
        ext.use_item_time = 0;
        ext.potion_time = 0;
        ext.last_req_party = 0;
        ext.processor_counter = 1;
        ext.short_skill = msg.short_skill;
        ext.slot = i32::from(msg.slot);
        ext.handoff_count = 0;
        ext.unk9.fill(-1);
        ext.trade_carry_pos.fill(-1);
        ext.trade_opponent_id = 0;
        ext.last_move = 0;
        ext.last_action = MSG_ACTION_OPCODE as i32;
        ext.last_action_tick = SKIPCHECKTICK;
        ext.last_attack = 0;
        ext.last_attack_tick = SKIPCHECKTICK;
        ext.last_illusion_tick = SKIPCHECKTICK;
        ext.last_qol_tp_tick = None;
        ext.last_combat_time = None;
        ext.ranking_target = 0;
        ext.ranking_type = 0;
        ext.unk_2708 = 0;
        ext.unk_2628 = 0;
        ext.unk_2632 = 0;
    }
    ctx.world.users[conn].loot_filter = crate::systems::qol_loot_filter::QolLootFilterState::default();
    ctx.world.users[conn].market_op_inflight = false;
    ctx.world.users[conn].market_op_since_sec = 0;
    if mob_guild != 0 && usize::from(mob_guild) < ctx.world.guild_info.len() {
        ctx.world.mobs[conn].extra.citizen = ctx.world.guild_info[usize::from(mob_guild)].citizen;
    }
    let mslot = ctx.world.mobs[conn].extra.arch_quests[0];
    ctx.world.mobs[conn].extra.arch_quests[1] = if cm == CLASS_MASTER_ARCH && (0..3).contains(&mslot) {
        (i32::from(ctx.session.ext[conn].sel_char.score[mslot as usize].level) - 299) as i8
    } else {
        99
    };

    get_hp_mp(&mut ctx.world.mobs[conn].mob, &ctx.world.mobs[conn].extra);
    compute_mob_current_score(
        &mut ctx.world.mobs[conn],
        conn,
        ctx.world.users,
        &[],
        ctx.world.item_list,
        ctx.world.use_soa,
    );
    // C++ `GetGuild(conn)` (`GetFunc.cpp:1877-1882`) is a no-op stub.
    get_bonus_skill_point(&mut ctx.world.mobs[conn].mob, &ctx.world.mobs[conn].extra, ctx.spells);
    get_bonus_score_point(&mut ctx.world.mobs[conn].mob, &ctx.world.mobs[conn].extra);
    let mut sm_mob = ctx.world.mobs[conn].mob.clone();

    if ctx.world.mobs[conn].mob.carry[KILL_MARK].index == 0 {
        let mut km = Item::new(547, Default::default());
        km.effects[0].effect = EF_CURKILL;
        km.effects[1].effect = EF_LTOTKILL;
        km.effects[2].effect = EF_HTOTKILL;
        ctx.world.mobs[conn].mob.carry[KILL_MARK] = km;
    }
    ctx.world.users[conn].auto_trade_carry_pos.fill(-1);
    ctx.world.users[conn].trade_mode = 0;
    ctx.world.users[conn].pk_mode = 0;

    let cls = i32::from(ctx.world.mobs[conn].mob.class);
    if cls < 0 || cls >= MAX_CLASS as i32 {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        sink.on_user_log("err,login Undefined class", &acc, ctx.world.users[conn].ip);
        close_user(ctx, sink, conn);
        return;
    }

    let city_id = usize::from((ctx.world.mobs[conn].mob.merchant & 0xC0) >> 6).min(MAX_GUILDZONE - 1);
    let mut tx = ctx.world.state.guild_zones[city_id].start_x + i32::from(ctx.world.rng.next_u16() % 15);
    let mut ty = ctx.world.state.guild_zones[city_id].start_y + i32::from(ctx.world.rng.next_u16() % 15);
    for zone in &ctx.world.state.guild_zones {
        if mob_guild != 0 && i32::from(mob_guild) == zone.charge_guild {
            tx = zone.guild_start_x;
            ty = zone.guild_start_y;
            break;
        }
    }
    if i32::from(ctx.world.mobs[conn].mob.base_score.level) < ctx.world.state.free_exp && cm == CLASS_MASTER_MORTAL {
        tx = 2112 + i32::from(ctx.world.rng.next_u16() % 5) - 2;
        ty = 2042 + i32::from(ctx.world.rng.next_u16() % 5) - 2;
    }
    let found = if ctx.world.use_soa {
        ctx.world
            .mob_grid
            .find_empty_soa(conn as u16, &mut tx, &mut ty, ctx.world.heights)
    } else {
        ctx.world
            .mob_grid
            .find_empty(conn as u16, &mut tx, &mut ty, ctx.world.heights)
    };
    if !found {
        let acc = String::from_utf8_lossy(cstr_bytes(&ctx.world.users[conn].account_name)).into_owned();
        sink.on_user_log("Can't start can't get mobgrid", &acc, ctx.world.users[conn].ip);
        close_user(ctx, sink, conn);
        return;
    }

    db_message_login_spawn::complete_character_world_entry(
        ctx,
        sink,
        conn,
        msg.slot,
        &msg.short_skill,
        &mut sm_mob,
        tx,
        ty,
        mob_guild,
        cm,
    );
}
