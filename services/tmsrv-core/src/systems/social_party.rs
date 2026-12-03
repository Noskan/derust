//! Party request, accept, and remove packet handlers (`handlers/social/_MSG_*Party.cpp`).

use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};

use crate::dispatch::unicast::{send_add_party, send_req_party};
use crate::packets::social_wire::{
    MSG_ACCEPT_PARTY_OPCODE, MsgAcceptPartyWire, MsgSendReqPartyWire, MsgStandardParmWire,
};
use crate::systems::item_handlers_state::push_b;
use crate::systems::social_state::{
    NN_DROPPED_CURRENT_PARTY_FIRST, NN_HAVE_OWN_PARTY_ALREADY, NN_NOT_CONNECTED, NN_ONLYTRADE, NN_OTHER_PARTYS_MEMBER,
    NN_PARTY_LEVEL_LIMIT, NN_PARTYS_FULL, SocialContext, SocialHandlerSink, emit_social_log, send_social_lang,
    sync_broadcast_slot,
};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_social::remove_party;
use crate::tables::{MAX_CLEVEL, MAX_PARTY, MAX_USER, USER_PLAY};

#[inline]
fn party_has_members(ctx: &SocialContext<'_, '_, '_>, conn: usize) -> bool {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref()
    {
        return soa.has_party_members(conn);
    }
    ctx.sess.world.mobs[conn].party_list.iter().any(|&p| p != 0)
}

#[inline]
fn in_br_arena(ctx: &SocialContext<'_, '_, '_>, conn: usize) -> bool {
    let br_state = ctx.sess.world.state.br_state;
    let br_item = ctx.sess.world.state.br_item;
    let tx = ctx.sess.world.mobs[conn].target_x;
    let ty = ctx.sess.world.mobs[conn].target_y;
    br_state != 0 && conn < MAX_USER && br_item > 0 && (2604..=2648).contains(&tx) && (1708..=1744).contains(&ty)
}

#[inline]
fn effective_party_level(class_master: i16, level: i16, extra_non_mortal: i32) -> i32 {
    if class_master == CLASS_MASTER_MORTAL || class_master == CLASS_MASTER_ARCH {
        i32::from(level)
    } else {
        i32::from(level) + extra_non_mortal
    }
}

/// Processes party invitation packet (`_MSG_SendReqParty.cpp`).
pub fn exec_msg_send_req_party(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgSendReqPartyWire::decode(raw) else {
        return;
    };
    let party_id = i32::from(pkt.party_id);
    if party_id <= 0 || party_id >= MAX_USER as i32 || party_id != conn as i32 {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        sink.on_user_log(
            "err,REQParty leader out of range",
            &String::from_utf8_lossy(cstr_bytes(&acc)),
            ip,
        );
        return;
    }
    if ctx.sess.world.mobs[conn].leader != 0 {
        send_social_lang(ctx, sink, conn, NN_DROPPED_CURRENT_PARTY_FIRST);
        return;
    }
    if pkt.target_id <= 0 || pkt.target_id >= MAX_USER as i32 {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        sink.on_user_log(
            "err,REQParty target out of range",
            &String::from_utf8_lossy(cstr_bytes(&acc)),
            ip,
        );
        return;
    }
    let target = pkt.target_id as usize;
    if ctx.sess.world.users[target].mode != USER_PLAY {
        send_social_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if ctx.sess.world.mobs[target].leader != 0 {
        send_social_lang(ctx, sink, conn, NN_OTHER_PARTYS_MEMBER);
        return;
    }
    if ctx.sess.world.users[conn].only_trade != 0 {
        send_social_lang(ctx, sink, conn, NN_ONLYTRADE);
        return;
    }
    if party_has_members(ctx, target) {
        send_social_lang(ctx, sink, conn, NN_HAVE_OWN_PARTY_ALREADY);
        return;
    }

    let my_cm = ctx.sess.world.mobs[conn].extra.class_master;
    let target_cm = ctx.sess.world.mobs[target].extra.class_master;
    let lvl = effective_party_level(target_cm, ctx.sess.world.mobs[target].mob.base_score.level, MAX_CLEVEL);
    let leader_lv = effective_party_level(my_cm, ctx.sess.world.mobs[conn].mob.base_score.level, MAX_CLEVEL);
    let dif = ctx.state.cfg.party_dif;
    let allowed =
        (lvl >= leader_lv - dif && lvl < leader_lv + dif) || lvl >= 1000 || leader_lv >= 1000 || target_cm == my_cm;
    if !allowed {
        send_social_lang(ctx, sink, conn, NN_PARTY_LEVEL_LIMIT);
        return;
    }
    if in_br_arena(ctx, conn) {
        return;
    }
    ctx.sess.world.mobs[target].last_req_party = conn as i32;
    ctx.sess
        .world
        .with_dispatch(|w| send_req_party(w, sink, target, conn, conn as i32));
}

/// Processes party acceptance packet (`_MSG_AcceptParty.cpp`).
#[inline(never)]
pub fn exec_msg_accept_party(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgAcceptPartyWire::decode(raw) else {
        return;
    };
    if pkt.leader_id <= 0 || pkt.leader_id >= MAX_USER as i16 {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        sink.on_user_log(
            "err,CNFParty leader out of range",
            &String::from_utf8_lossy(cstr_bytes(&acc)),
            ip,
        );
        return;
    }
    let leader = pkt.leader_id as usize;
    if pkt.msg_type == MSG_ACCEPT_PARTY_OPCODE
        && cstr_bytes(&ctx.sess.world.mobs[leader].mob.mob_name) != cstr_bytes(&pkt.mob_name)
    {
        send_social_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if i32::from(pkt.leader_id) != ctx.sess.world.mobs[conn].last_req_party {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        sink.on_user_log(
            "err,CNFParty leader no send reqparty",
            &String::from_utf8_lossy(cstr_bytes(&acc)),
            ip,
        );
        sink.on_crack_log(conn, "PARTYHACK");
        return;
    }
    if ctx.sess.world.mobs[leader].leader != 0 {
        send_social_lang(ctx, sink, conn, NN_OTHER_PARTYS_MEMBER);
        return;
    }
    if ctx.sess.world.users[leader].mode != USER_PLAY {
        send_social_lang(ctx, sink, conn, NN_NOT_CONNECTED);
        return;
    }
    if ctx.sess.world.mobs[conn].leader != 0 {
        send_social_lang(ctx, sink, conn, NN_DROPPED_CURRENT_PARTY_FIRST);
        return;
    }
    if ctx.sess.world.users[conn].only_trade != 0 {
        send_social_lang(ctx, sink, conn, NN_ONLYTRADE);
        return;
    }
    if ctx.sess.world.users[leader].only_trade != 0 {
        send_social_lang(ctx, sink, leader, NN_ONLYTRADE);
        return;
    }
    if party_has_members(ctx, conn) {
        send_social_lang(ctx, sink, conn, NN_DROPPED_CURRENT_PARTY_FIRST);
        return;
    }

    let ldr_cm = ctx.sess.world.mobs[leader].extra.class_master;
    let my_cm = ctx.sess.world.mobs[conn].extra.class_master;
    let leader_lv = effective_party_level(ldr_cm, ctx.sess.world.mobs[leader].mob.base_score.level, MAX_CLEVEL + 1);
    let my_lv = effective_party_level(my_cm, ctx.sess.world.mobs[conn].mob.base_score.level, MAX_CLEVEL);
    let dif = ctx.state.cfg.party_dif;
    let allowed =
        (my_lv >= leader_lv - dif && my_lv < leader_lv + dif) || leader_lv >= 1000 || my_lv >= 1000 || my_cm == ldr_cm;
    if !allowed {
        send_social_lang(ctx, sink, conn, NN_PARTY_LEVEL_LIMIT);
        return;
    }
    if in_br_arena(ctx, conn) {
        return;
    }

    let (slot_count, free_idx) = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref()
    {
        (soa.party_count(leader), soa.first_free_party_slot(leader))
    } else {
        let mut sc = 0usize;
        let mut first_free = MAX_PARTY;
        for (i, &p) in ctx.sess.world.mobs[leader].party_list.iter().enumerate() {
            if p != 0 {
                sc += 1;
            } else if first_free == MAX_PARTY {
                first_free = i;
            }
        }
        (sc, first_free)
    };
    if free_idx >= MAX_PARTY {
        send_social_lang(ctx, sink, conn, NN_PARTYS_FULL);
        return;
    }

    ctx.sess.world.mobs[leader].party_list[free_idx] = conn as i16;
    ctx.sess.world.mobs[conn].leader = leader as i32;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.social_soa.as_deref_mut()
    {
        let pl = ctx.sess.world.mobs[leader].party_list;
        soa.sync_party_mask(leader, &pl);
    }
    sync_broadcast_slot(ctx, conn);

    let wire_slot = (free_idx + 1) as i32;
    let plist = ctx.sess.world.mobs[leader].party_list;
    ctx.sess.world.with_dispatch(|w| {
        if slot_count == 0 {
            send_add_party(w, sink, leader, leader, 0);
            send_add_party(w, sink, conn, conn, wire_slot);
        }
        send_add_party(w, sink, conn, leader, 0);
        send_add_party(w, sink, leader, conn, wire_slot);
        for (j, &pt_i16) in plist.iter().enumerate() {
            if pt_i16 == 0 {
                continue;
            }
            let pt = pt_i16 as usize;
            if pt != conn {
                send_add_party(w, sink, conn, pt, wire_slot);
            }
            send_add_party(w, sink, pt, conn, (j + 1) as i32);
        }
    });

    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let my_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let ldr_name = ctx.sess.world.mobs[leader].mob.mob_name;
    let mut pos = 0usize;
    let buf = &mut *ctx.state.log_buf;
    push_b(buf, &mut pos, b"accept_party,");
    push_b(buf, &mut pos, cstr_bytes(&my_name));
    push_b(buf, &mut pos, b" aceitou party de ");
    push_b(buf, &mut pos, cstr_bytes(&ldr_name));
    push_b(buf, &mut pos, b".");
    emit_social_log(buf, pos, &acc, ip, false, sink);
}

/// Processes party leave/kick packet (`_MSG_RemoveParty.cpp`).
pub fn exec_msg_remove_party(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgStandardParmWire::decode(raw) else {
        return;
    };
    let mut target = if pkt.parm <= 0 || pkt.parm >= MAX_USER as i32 {
        conn
    } else {
        pkt.parm as usize
    };
    if target != conn && !ctx.sess.world.mobs[conn].party_list.contains(&(target as i16)) {
        target = conn;
    }
    let leader = ctx.sess.world.mobs[conn].leader;
    let who = if leader != -1 && leader != 0 { conn } else { target };

    let prev_leader = ctx.sess.world.mobs[who].leader;
    let prev_list = ctx.sess.world.mobs[who].party_list;
    remove_party(ctx.sess.world, sink, who);

    if ctx.sess.world.use_soa {
        if let Some(soa) = ctx.social_soa.as_deref_mut() {
            let wl = ctx.sess.world.mobs[who].party_list;
            soa.sync_party_mask(who, &wl);
            if prev_leader > 0 && (prev_leader as usize) < MAX_USER {
                let ll = ctx.sess.world.mobs[prev_leader as usize].party_list;
                soa.sync_party_mask(prev_leader as usize, &ll);
            }
        }
        sync_broadcast_slot(ctx, who);
        for &pt in &prev_list {
            if pt > 0 && (pt as usize) < MAX_USER {
                sync_broadcast_slot(ctx, pt as usize);
            }
        }
    }
}
