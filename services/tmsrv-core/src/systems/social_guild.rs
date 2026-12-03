//! Guild challenge, tax collection, alliance/war forwarding, and invite handlers (`handlers/social/*.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_client_message, send_client_signal, send_etc};
use crate::loaders::language::LangArg;
use crate::packets::builders::build_create_mob;
use crate::packets::social_wire::{
    MSG_GUILD_ALLY_OPCODE, MSG_REQ_CHALLANGE_OPCODE, MSG_WAR_OPCODE, MsgStandardParm2Wire, MsgStandardParmWire,
};
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::social_state::{
    DS_S_CHALLANGED, I64D_TOWN_TAX, NN_CANT_GET_MORE_THAN_2G, NN_GIVE_TOWN_TAX, NN_NOTEQUIP_SATURDAY, SN_JOINGUILD,
    SN_NO_CHALLANGER, SS_CHAMPION_AND_CHALLANGER, SocialContext, SocialHandlerSink, emit_social_log, push_i64,
    put_social_reward, say_i64_lang, send_social_lang, social_multicast_pos, social_send_say, sync_broadcast_slot,
};
use crate::systems::world_event_state::{cstr_bytes, guild_name_bytes};
use crate::systems::world_guild::challange;
use crate::tables::{MAX_MOB, MAX_USER, MESSAGE_LENGTH, MSG_CREATE_MOB_OPCODE};

/// Processes guild-zone info/tax-collection request (`_MSG_Challange.cpp`).
#[inline(never)]
pub fn exec_msg_challange(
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
    if pkt.parm <= 0 || pkt.parm >= MAX_MOB as i32 {
        return;
    }
    let target = pkt.parm as usize;
    let zone = i32::from(ctx.sess.world.mobs[target].mob.base_score.level);
    let valid_guild = ctx.sess.world.state.valid_guild;
    if zone < 0 || zone >= valid_guild || zone == 5 {
        return;
    }
    let zu = zone as usize;
    let week_mode = ctx.sess.world.state.week_mode;

    if !(0..=3).contains(&week_mode) {
        if week_mode == 4 {
            let guild = i32::from(ctx.sess.world.mobs[conn].mob.guild);
            let charge_guild = ctx.sess.world.state.guild_zones[zu].charge_guild;
            if guild != 0 && guild == charge_guild && ctx.sess.world.mobs[conn].mob.guild_level == 9 {
                let imposto_id = ctx.state.guild_imposto_id[zu];
                let imp_exp = ctx.sess.world.mobs[imposto_id].mob.exp;
                if imp_exp <= 0 {
                    let t_exp = ctx.sess.world.mobs[target].mob.exp;
                    say_i64_lang(ctx, sink, target, I64D_TOWN_TAX, t_exp);
                    return;
                }
                let coin = (imp_exp + 1) / 1_000_000_000;
                if coin == 0 {
                    let b_gold = imp_exp;
                    let f_gold = imp_exp + i64::from(ctx.sess.world.mobs[conn].mob.coin);
                    if f_gold <= 2_000_000_000 {
                        send_social_lang(ctx, sink, conn, NN_GIVE_TOWN_TAX);
                        ctx.sess.world.mobs[imposto_id].mob.exp = 0;
                        ctx.sess.world.mobs[conn].mob.coin = f_gold as i32;
                        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));

                        let acc = ctx.sess.world.users[conn].account_name;
                        let ip = ctx.sess.world.users[conn].ip;
                        let mut pos = 0usize;
                        let buf = &mut *ctx.state.log_buf;
                        push_b(buf, &mut pos, b"etc,imposto recolhido(1) zone:");
                        push_i(buf, &mut pos, zone);
                        push_b(buf, &mut pos, b" coin:");
                        push_i64(buf, &mut pos, b_gold);
                        emit_social_log(buf, pos, &acc, ip, false, sink);
                    } else {
                        send_social_lang(ctx, sink, conn, NN_CANT_GET_MORE_THAN_2G);
                    }
                    return;
                }
                let item = Item {
                    index: 4011,
                    effects: Item::empty().effects,
                };
                for _ in 0..coin {
                    if !put_social_reward(ctx, sink, conn, &item) {
                        return;
                    }
                    ctx.sess.world.mobs[imposto_id].mob.exp -= 1_000_000_000;
                    let acc = ctx.sess.world.users[conn].account_name;
                    let ip = ctx.sess.world.users[conn].ip;
                    let mut pos = 0usize;
                    let buf = &mut *ctx.state.log_buf;
                    push_b(buf, &mut pos, b"etc,imposto recolhido(2) zone:");
                    push_i(buf, &mut pos, zone);
                    push_b(buf, &mut pos, b" coin:1");
                    emit_social_log(buf, pos, &acc, ip, false, sink);
                }
                send_social_lang(ctx, sink, conn, NN_GIVE_TOWN_TAX);
                return;
            }
            let t_exp = ctx.sess.world.mobs[target].mob.exp;
            say_i64_lang(ctx, sink, target, I64D_TOWN_TAX, t_exp);
        } else if week_mode == 5 {
            ctx.sess
                .world
                .with_dispatch(|w| send_client_signal(w, sink, conn, 0, MSG_REQ_CHALLANGE_OPCODE));
        }
        return;
    }

    let srv_grp = ctx.sess.world.state.server_group;
    let gz = ctx.sess.world.state.guild_zones[zu];
    let g_name = guild_name_bytes(ctx.sess.world.guild_names, srv_grp, gz.charge_guild);
    if gz.challange_guild != 0 {
        let chall_name = guild_name_bytes(ctx.sess.world.guild_names, srv_grp, gz.challange_guild);
        let bid = ctx.sess.world.state.challanger_money[zu];
        let msg1 = ctx.sess.world.lang.format(
            DS_S_CHALLANGED,
            &[LangArg::Int(bid), LangArg::Str(cstr_bytes(&chall_name))],
        );
        let msg2 = ctx.sess.world.lang.format(
            SS_CHAMPION_AND_CHALLANGER,
            &[LangArg::Str(cstr_bytes(&g_name)), LangArg::Str(cstr_bytes(&chall_name))],
        );
        social_send_say(ctx, sink, target, &msg1);
        social_send_say(ctx, sink, target, &msg2);
    } else {
        let msg = ctx
            .sess
            .world
            .lang
            .format(SN_NO_CHALLANGER, &[LangArg::Str(cstr_bytes(&g_name))]);
        social_send_say(ctx, sink, target, &msg);
    }
}

/// Processes guild-zone ownership challenge confirmation (`_MSG_ChallangeConfirm.cpp`).
pub fn exec_msg_challange_confirm(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgStandardParm2Wire::decode(raw) else {
        return;
    };
    if pkt.parm1 <= 0 || pkt.parm1 >= MAX_MOB as i32 {
        return;
    }
    let target = pkt.parm1 as usize;
    let zone = i32::from(ctx.sess.world.mobs[target].mob.merchant) - 6;
    if zone >= 0 && zone < ctx.sess.world.state.valid_guild && zone != 4 {
        challange(ctx.sess.world, sink, conn, target, 0);
    }
}

#[inline]
fn forward_guild_db_action(
    ctx: &SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
    opcode: i16,
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    let Some(pkt) = MsgStandardParm2Wire::decode(raw) else {
        return;
    };
    if !(1..=65535).contains(&pkt.parm1) || !(1..=65535).contains(&pkt.parm2) {
        return;
    }
    if i32::from(ctx.sess.world.mobs[conn].mob.guild) != pkt.parm1 || ctx.sess.world.mobs[conn].mob.guild_level != 9 {
        return;
    }
    let out = MsgStandardParm2Wire::encode(
        opcode,
        conn as i16,
        ctx.sess.world.state.current_time,
        pkt.parm1,
        pkt.parm2,
    );
    sink.on_db_send_packet(&out);
}

/// Processes guild alliance declaration forwarded to DBServer (`_MSG_GuildAlly.cpp`).
pub fn exec_msg_guild_ally(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    forward_guild_db_action(ctx, sink, conn, raw, MSG_GUILD_ALLY_OPCODE);
}

/// Processes guild war declaration forwarded to DBServer (`_MSG_War.cpp`).
pub fn exec_msg_war(ctx: &mut SocialContext<'_, '_, '_>, sink: &mut dyn SocialHandlerSink, conn: usize, raw: &[u8]) {
    forward_guild_db_action(ctx, sink, conn, raw, MSG_WAR_OPCODE);
}

/// Processes guild invitation and membership fee deduction (`_MSG_InviteGuild.cpp`).
#[inline(never)]
pub fn exec_msg_invite_guild(
    ctx: &mut SocialContext<'_, '_, '_>,
    sink: &mut dyn SocialHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgStandardParm2Wire::decode(raw) else {
        return;
    };
    let (target_i, invite_type) = (pkt.parm1, pkt.parm2);
    if target_i <= 0 || target_i >= MAX_USER as i32 || !(0..4).contains(&invite_type) {
        return;
    }
    let target = target_i as usize;
    let guild = ctx.sess.world.mobs[conn].mob.guild;
    if guild == 0
        || ctx.sess.world.mobs[target].mob.guild != 0
        || ctx.sess.world.mobs[conn].mob.clan != ctx.sess.world.mobs[target].mob.clan
        || ctx.sess.world.mobs[conn].mob.guild_level == 0
        || (invite_type != 0 && ctx.sess.world.mobs[conn].mob.guild_level != 9)
    {
        return;
    }
    if ctx.state.cfg.wday == 0 {
        send_social_lang(ctx, sink, conn, NN_NOTEQUIP_SATURDAY);
        return;
    }
    let custo = if invite_type != 0 { 100_000_000 } else { 4_000_000 };
    if ctx.sess.world.mobs[conn].mob.coin < custo {
        return;
    }
    ctx.sess.world.mobs[conn].mob.coin -= custo;
    ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));

    ctx.sess.world.mobs[target].mob.guild = guild;
    ctx.sess.world.mobs[target].mob.guild_level = 0;
    sync_broadcast_slot(ctx, target);

    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let target_name = ctx.sess.world.mobs[target].mob.mob_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut pos = 0usize;
    let buf = &mut *ctx.state.log_buf;
    push_b(buf, &mut pos, b"etc,inviteguild guild:");
    push_i(buf, &mut pos, i32::from(guild));
    push_b(buf, &mut pos, b" target_name:");
    push_b(buf, &mut pos, cstr_bytes(&target_name));
    emit_social_log(buf, pos, &mob_name, ip, false, sink);

    let grp = ctx.sess.world.state.server_group;
    let g_name = guild_name_bytes(ctx.sess.world.guild_names, grp, i32::from(guild));
    let join_msg = ctx
        .sess
        .world
        .lang
        .format(SN_JOINGUILD, &[LangArg::Str(cstr_bytes(&g_name))]);
    let mut join_buf = [0u8; MESSAGE_LENGTH];
    let n = join_msg.len().min(MESSAGE_LENGTH);
    join_buf[..n].copy_from_slice(&join_msg[..n]);
    let (tx, ty) = (
        ctx.sess.world.mobs[target].target_x,
        ctx.sess.world.mobs[target].target_y,
    );
    let ctime = ctx.sess.world.state.current_time;
    let br_state = ctx.sess.world.state.br_state;
    let (create_msg, _) = build_create_mob(ctx.sess.world.mobs, target, ctime, br_state);
    let mut create_pkt = create_msg.encode(MSG_CREATE_MOB_OPCODE);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, target, &join_buf[..n]));
    social_multicast_pos(ctx, sink, tx, ty, &mut create_pkt, 0);
}
