//! Stat/special/skill bonus, PK mode, motion, and short-skill handlers (`_MSG_*.cpp`).

use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_etc, send_score};
use crate::entities::get_guilty;
use crate::entities::progression::compute_mob_current_score;
use crate::loaders::language::LangArg;
use crate::packets::client_packets::{MsgApplyBonus, MsgMotionWire, MsgSetShortSkill, rd_i32};
use crate::packets::send_packets::encode_standard_parm;
use crate::systems::client_state::{
    ClientMessageContext, ClientMessageSink, cstr_cow, log_fmt, send_client_msg_fmt, send_client_msg_id,
    send_hp_mode_ctx,
};
use crate::systems::session_core::add_crack_error;
use crate::systems::session_lifecycle::remove_trade;
use crate::tables::client_message_tables::{
    DN_D_COST, NN_ALREADY_LEARNED_IT, NN_BEFOR_LEARN_SKILL, NN_CANT_LEARN_OTHER_CLASS_SKILL, NN_CANT_TRADE_PKMODE,
    NN_MAXIMUM_POINT_200_NOW, NN_MAXIMUM_POINT_NOW, NN_NEED_MORE_LEVEL_TO_LEARN, NN_NEED_MORE_MASTERY_TO_LEARN,
    NN_NOT_ENOUGH_SKILL_POINT, NN_ONLY_ONE_SKILL_LEARN,
};
use crate::tables::item_tables::{
    CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_CELESTIAL_CS, CLASS_MASTER_SCELESTIAL,
};
use crate::tables::{MAX_MOB, MAX_USER, MSG_PK_INFO_OPCODE, USER_PLAY};

fn recompute_and_send(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    score_first: bool,
) {
    let use_soa = ctx.sess.world.use_soa;
    compute_mob_current_score(
        &mut ctx.sess.world.mobs[conn],
        conn,
        ctx.sess.world.users,
        &[],
        ctx.sess.world.item_list,
        use_soa,
    );
    ctx.sess.world.with_dispatch(|w| {
        if score_first {
            send_score(w, sink, conn);
            send_etc(w, sink, conn);
        } else {
            send_etc(w, sink, conn);
            send_score(w, sink, conn);
        }
    });
}

fn apply_stat_bonus(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    detail: i16,
    acc: &str,
    ip: u32,
) {
    if ctx.sess.world.mobs[conn].mob.score_bonus == 0 {
        ctx.sess.world.with_dispatch(|w| send_score(w, sink, conn));
        return;
    }
    if !(0..=3).contains(&detail) {
        sink.on_user_log("err,applybonus skill out of bound", acc, ip);
        return;
    }
    let pontos = if ctx.sess.world.mobs[conn].mob.score_bonus >= 300 {
        100
    } else {
        1
    };
    let mob = &mut ctx.sess.world.mobs[conn].mob;
    mob.score_bonus = mob.score_bonus.saturating_sub(pontos as u16);
    match detail {
        0 => mob.base_score.str_stat = mob.base_score.str_stat.wrapping_add(pontos as i16),
        1 => {
            mob.base_score.int_stat = mob.base_score.int_stat.wrapping_add(pontos as i16);
            mob.base_score.max_mp += 2 * pontos;
            mob.current_score.max_mp += 2 * pontos;
        }
        2 => mob.base_score.dex_stat = mob.base_score.dex_stat.wrapping_add(pontos as i16),
        _ => {
            mob.base_score.con_stat = mob.base_score.con_stat.wrapping_add(pontos as i16);
            mob.base_score.max_hp += 2 * pontos;
            mob.current_score.max_hp += 2 * pontos;
        }
    }
    let mob_name = mob.mob_name;
    let mname = cstr_cow(&mob_name);
    let acc_bytes = ctx.sess.world.users[conn].account_name;
    let mut line = crate::systems::client_state::StackLog::<256>::new();
    let _ = core::fmt::Write::write_fmt(
        &mut line,
        format_args!("etc,applybonus name:{mname} bonustype:0 detail:{detail} pontos:{pontos}"),
    );
    recompute_and_send(ctx, sink, conn, false);
    let acc_cow = cstr_cow(&acc_bytes);
    sink.on_user_log(line.as_str(), &acc_cow, 0);
}

fn apply_special_bonus(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    detail: i16,
    acc: &str,
    ip: u32,
) {
    if ctx.sess.world.mobs[conn].mob.special_bonus == 0 {
        ctx.sess.world.with_dispatch(|w| send_etc(w, sink, conn));
        return;
    }
    if !(0..=3).contains(&detail) {
        sink.on_user_log("err,applybonus Special, out of boundary", acc, ip);
        return;
    }
    let learned = ctx.sess.world.mobs[conn].mob.learned_skill[0];
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    let base_lvl = i32::from(ctx.sess.world.mobs[conn].mob.base_score.level);
    let mut max_special_level = 3 * (base_lvl + 1);
    let mut max_special = 200i16;
    if ((learned & (1 << 7)) != 0 && detail == 1)
        || ((learned & (1 << 15)) != 0 && detail == 2)
        || ((learned & (1 << 23)) != 0 && detail == 3)
    {
        max_special = 255;
    }
    if cm == CLASS_MASTER_CELESTIAL || cm == CLASS_MASTER_CELESTIAL_CS || cm == CLASS_MASTER_SCELESTIAL {
        max_special_level += 1200;
    }
    let cur_sp = ctx.sess.world.mobs[conn].mob.base_score.special[detail as usize];
    if i32::from(cur_sp) >= (max_special_level >> 1) {
        send_client_msg_id(ctx, sink, conn, NN_MAXIMUM_POINT_NOW);
        return;
    }
    if cur_sp >= max_special {
        send_client_msg_id(ctx, sink, conn, NN_MAXIMUM_POINT_200_NOW);
        return;
    }
    ctx.sess.world.mobs[conn].mob.special_bonus -= 1;
    ctx.sess.world.mobs[conn].mob.base_score.special[detail as usize] += 1;
    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let mname = cstr_cow(&mob_name);
    let acc_bytes = ctx.sess.world.users[conn].account_name;
    let mut line = crate::systems::client_state::StackLog::<256>::new();
    let _ = core::fmt::Write::write_fmt(
        &mut line,
        format_args!("etc,applybonus name:{mname} bonustype:1 special{detail}"),
    );
    recompute_and_send(ctx, sink, conn, true);
    let acc_cow = cstr_cow(&acc_bytes);
    sink.on_user_log(line.as_str(), &acc_cow, 0);
}

fn apply_skill_learn(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    pkt: MsgApplyBonus,
    acc: &str,
    ip: u32,
) {
    if !(5000..=5095).contains(&pkt.detail) {
        sink.on_user_log("err,MSG_ApplyBonus, request skill out of bound", acc, ip);
        return;
    }
    let target = usize::from(pkt.target_id);
    if !(MAX_USER..MAX_MOB).contains(&target) {
        sink.on_user_log("err,MSG_ApplyBonus, request target id is  out of bound", acc, ip);
        return;
    }
    let skill_class = i32::from(pkt.detail - 5000) / 24;
    let skill_pos = i32::from(pkt.detail - 5000) % 24;
    if i32::from(ctx.sess.world.mobs[conn].mob.class) != skill_class {
        send_client_msg_id(ctx, sink, conn, NN_CANT_LEARN_OTHER_CLASS_SKILL);
        return;
    }
    let spell_idx = skill_pos + 24 * skill_class;
    let skill_bonus = ctx.sess.spells.get(spell_idx).map_or(0, |s| s.skill_point);
    let cm = ctx.sess.world.mobs[conn].extra.class_master;
    let mut my_sb = i32::from(ctx.sess.world.mobs[conn].mob.skill_bonus);
    if cm == CLASS_MASTER_CELESTIAL || cm == CLASS_MASTER_CELESTIAL_CS || cm == CLASS_MASTER_SCELESTIAL {
        my_sb = 1500;
    }
    if skill_bonus > my_sb {
        send_client_msg_id(ctx, sink, conn, NN_NOT_ENOUGH_SKILL_POINT);
        return;
    }
    let learn = 1u32 << (skill_pos as u32);
    let learned0 = ctx.sess.world.mobs[conn].mob.learned_skill[0];
    let is_eighth = skill_pos == 7 || skill_pos == 15 || skill_pos == 23;
    if is_eighth {
        if (learned0 & ((1 << 7) | (1 << 15) | (1 << 23))) != 0 {
            send_client_msg_id(ctx, sink, conn, NN_ONLY_ONE_SKILL_LEARN);
            return;
        }
        let mut skill_in = 0;
        for i in 0..8 {
            if (learned0 & (1u32 << ((skill_pos - i) as u32))) != 0 {
                skill_in += 1;
            }
        }
        if skill_in != 7 {
            send_client_msg_id(ctx, sink, conn, NN_BEFOR_LEARN_SKILL);
            return;
        }
        let coin = 50_000_000i32;
        if ctx.sess.world.mobs[conn].mob.coin < coin {
            send_client_msg_fmt(ctx, sink, conn, DN_D_COST, &[LangArg::Int(coin)]);
            return;
        }
    }
    if (learned0 & learn) != 0 {
        send_client_msg_id(ctx, sink, conn, NN_ALREADY_LEARNED_IT);
        return;
    }
    let item = ctx.sess.world.item_list.get(i32::from(pkt.detail));
    let req_lv = if cm == CLASS_MASTER_MORTAL || cm == CLASS_MASTER_ARCH {
        i32::from(item.map_or(0, |e| e.req_lvl))
    } else {
        0
    };
    let cs = &ctx.sess.world.mobs[conn].mob.current_score;
    if i32::from(cs.level) < req_lv {
        send_client_msg_id(ctx, sink, conn, NN_NEED_MORE_LEVEL_TO_LEARN);
        return;
    }
    let (r_int, r_dex, r_con) = item.map_or((0, 0, 0), |e| (e.req_int, e.req_dex, e.req_con));
    if cs.special[1] < r_int || cs.special[2] < r_dex || cs.special[3] < r_con {
        send_client_msg_id(ctx, sink, conn, NN_NEED_MORE_MASTERY_TO_LEARN);
        return;
    }
    if is_eighth {
        ctx.sess.world.mobs[conn].mob.coin -= 50_000_000;
    }
    ctx.sess.world.mobs[conn].mob.learned_skill[0] |= learn;
    ctx.sess.world.mobs[conn].mob.skill_bonus = ctx.sess.world.mobs[conn]
        .mob
        .skill_bonus
        .wrapping_sub(skill_bonus as u16);
    let mob_name = ctx.sess.world.mobs[conn].mob.mob_name;
    let mname = cstr_cow(&mob_name);
    let acc_bytes = ctx.sess.world.users[conn].account_name;
    let mut line = crate::systems::client_state::StackLog::<256>::new();
    let _ = core::fmt::Write::write_fmt(
        &mut line,
        format_args!("etc,applybonus name:{mname} bonustype:2 skillpos:{skill_pos}"),
    );
    recompute_and_send(ctx, sink, conn, true);
    let acc_cow = cstr_cow(&acc_bytes);
    sink.on_user_log(line.as_str(), &acc_cow, 0);
}

/// `_MSG_ApplyBonus.cpp`: applies base stat points, mastery points, or skill learning.
pub fn exec_msg_apply_bonus(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    let Some(pkt) = MsgApplyBonus::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        send_hp_mode_ctx(ctx, sink, conn);
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 20);
        return;
    }
    let acc_bytes = ctx.sess.world.users[conn].account_name;
    let acc = cstr_cow(&acc_bytes);
    let ip = ctx.sess.world.users[conn].ip;
    match pkt.bonus_type {
        0 => apply_stat_bonus(ctx, sink, conn, pkt.detail, &acc, ip),
        1 => apply_special_bonus(ctx, sink, conn, pkt.detail, &acc, ip),
        2 => apply_skill_learn(ctx, sink, conn, pkt, &acc, ip),
        _ => {}
    }
}

/// `_MSG_PKMode.cpp`: toggles PK flag, aborts active trades safely, and multicasts `_MSG_PKInfo`.
pub fn exec_msg_pk_mode(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.users.len() || raw.len() < 16 {
        return;
    }
    let parm = rd_i32(raw, 12);
    ctx.sess.world.users[conn].pk_mode = i32::from(parm != 0);
    let opp = ctx.sess.session.ext[conn].trade_opponent_id;
    if opp > 0
        && (opp as usize) < MAX_USER
        && ctx.sess.world.users[opp as usize].mode == USER_PLAY
        && ctx.sess.session.ext[opp as usize].trade_opponent_id == conn as i32
    {
        send_client_msg_id(ctx, sink, conn, NN_CANT_TRADE_PKMODE);
        send_client_msg_id(ctx, sink, opp as usize, NN_CANT_TRADE_PKMODE);
        remove_trade(ctx.sess, sink, opp as usize);
        remove_trade(ctx.sess, sink, conn);
    }
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let pk_parm = if ctx.sess.world.state.newbie_event_server == 0 {
        let guilty = get_guilty(ctx.sess.world.mobs, conn) != 0;
        let pk_mode = ctx.sess.world.users[conn].pk_mode != 0;
        let rvr = ctx.sess.world.state.rvr_state != 0 && (1023..=1280).contains(&tx) && (1919..=2179).contains(&ty);
        let castle =
            ctx.sess.world.state.castle_state != 0 && (1024..=1153).contains(&tx) && (1664..=1793).contains(&ty);
        let gtorre = ctx.client.g_torre_state != 0 && (2430..=2560).contains(&tx) && (1825..=1925).contains(&ty);
        i32::from(guilty || pk_mode || rvr || castle || gtorre)
    } else {
        1
    };
    let mut sm = encode_standard_parm(
        MSG_PK_INFO_OPCODE,
        conn as i16,
        ctx.sess.world.state.current_time,
        pk_parm,
    );
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut sm, 0));
    let pk_val = ctx.sess.world.users[conn].pk_mode;
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    log_fmt(sink, &acc, ip, format_args!("etc,pkmode {pk_val}"));
}

/// `_MSG_Motion.cpp`: logs animation state and multicasts incoming motion frame around AOI.
pub fn exec_msg_motion(
    ctx: &mut ClientMessageContext<'_, '_, '_>,
    sink: &mut dyn ClientMessageSink,
    conn: usize,
    raw: &[u8],
) {
    if conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    let Some(pkt) = MsgMotionWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        send_hp_mode_ctx(ctx, sink, conn);
        let _ = add_crack_error(ctx.sess, sink, conn, 4, 6);
        return;
    }
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    log_fmt(
        sink,
        &acc,
        ip,
        format_args!(
            "etc,motion motion:{} parm:{} notused:{}",
            pkt.motion, pkt.parm, pkt.direction
        ),
    );
    let mut fwd = [0u8; 20];
    fwd.copy_from_slice(&raw[..20]);
    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut fwd, 0));
}

/// `_MSG_SetShortSkill.cpp`: stores 4 quickbar + 16 extended shortcut skill IDs.
pub fn exec_msg_set_short_skill(ctx: &mut ClientMessageContext<'_, '_, '_>, conn: usize, raw: &[u8]) {
    if conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    if let Some(pkt) = MsgSetShortSkill::decode(raw) {
        ctx.sess.world.mobs[conn]
            .mob
            .short_skill
            .copy_from_slice(&pkt.skill[..4]);
        ctx.sess.session.ext[conn]
            .short_skill
            .copy_from_slice(&pkt.skill[4..20]);
    }
}
