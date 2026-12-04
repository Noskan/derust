//! Safe Rust ports of `_MSG_Deprivate`, `_MSG_ReqTradeList`, `_MSG_QuitTrade`, `_MSG_REQShopList`.

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::{send_auto_trade, send_hp_mode, send_shop_list};
use crate::entities::soa::get_guilty;
use crate::packets::item_wire::MsgStandardParmWire as ClientParmWire;
use crate::packets::send_packets::encode_standard_parm;
use crate::packets::trade_wire::MsgReqShopListWire;
use crate::systems::session_core::add_crack_error;
use crate::systems::trade_state::{
    NN_HE_IS_NOT_MERCHANT, TradeContext, TradeHandlerSink, emit_trade_log, remove_trade_full, send_lang_msg,
};
use crate::systems::world_social::do_deprivate;
use crate::tables::{MAX_MOB, MAX_USER, MSG_PK_INFO_OPCODE, USER_PLAY, VIEWGRIDX, VIEWGRIDY};

/// Executes `_MSG_Deprivate` by forwarding `Parm` target to [`do_deprivate`].
pub fn exec_msg_deprivate(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    let Some(pkt) = ClientParmWire::decode(raw) else {
        return;
    };
    do_deprivate(ctx.sess.world, sink, conn, pkt.parm as usize);
}

/// Executes `_MSG_ReqTradeList` (`_MSG_ReqTradeList.cpp`).
pub fn exec_msg_req_trade_list(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = ClientParmWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 87);
        return;
    }
    if pkt.parm <= 0 || pkt.parm >= MAX_USER as i32 {
        return;
    }
    let auto_id = pkt.parm as usize;
    if auto_id >= ctx.sess.world.users.len() || ctx.sess.world.users[auto_id].trade_mode == 0 {
        return;
    }
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let (ax, ay) = (
        ctx.sess.world.mobs[auto_id].target_x,
        ctx.sess.world.mobs[auto_id].target_y,
    );
    if cx >= ax - VIEWGRIDX && cx <= ax + VIEWGRIDX && cy >= ay - VIEWGRIDY && cy <= ay + VIEWGRIDY {
        ctx.sess
            .world
            .with_dispatch(|w| send_auto_trade(w, sink, conn, auto_id));
    } else {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_trade_log(b"err,too far from autotrade - _MSG_ReqTradeList", &acc, ip, false, sink);
    }
}

/// Executes `_MSG_QuitTrade` (`_MSG_QuitTrade.cpp`).
pub fn exec_msg_quit_trade(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    _raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    if ctx.sess.world.mobs[conn].mob.current_score.hp <= 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 17);
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id as usize;
    remove_trade_full(ctx, sink, opp);
    remove_trade_full(ctx, sink, conn);

    let (tx, ty) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let state = if ctx.sess.world.state.newbie_event_server == 0 {
        let guilty = get_guilty(ctx.sess.world.mobs, conn) != 0;
        let pkm = ctx.sess.world.users[conn].pk_mode != 0;
        let rvr = ctx.sess.world.state.rvr_state != 0 && (1023..=1280).contains(&tx) && (1919..=2179).contains(&ty);
        let castle =
            ctx.sess.world.state.castle_state != 0 && (1024..=1153).contains(&tx) && (1664..=1793).contains(&ty);
        let tor = ctx.state.cfg.g_torre_state != 0 && (2430..=2560).contains(&tx) && (1825..=1925).contains(&ty);
        i32::from(guilty || pkm || rvr || castle || tor)
    } else {
        1
    };
    let mut pkt = encode_standard_parm(MSG_PK_INFO_OPCODE, conn as i16, 0, state);
    ctx.sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, &mut pkt, 0));
}

/// Executes `_MSG_REQShopList` (`_MSG_REQShopList.cpp`).
pub fn exec_msg_req_shop_list(
    ctx: &mut TradeContext<'_, '_, '_>,
    sink: &mut dyn TradeHandlerSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return;
    }
    let Some(pkt) = MsgReqShopListWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 || ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        let _ = add_crack_error(ctx.sess, sink, conn, 10, 22);
        return;
    }
    let target = usize::from(pkt.target_id);
    if !(MAX_USER..MAX_MOB).contains(&target) || target >= ctx.sess.world.mobs.len() {
        let acc = ctx.sess.world.users[conn].account_name;
        let ip = ctx.sess.world.users[conn].ip;
        emit_trade_log(b"err,MSG_ReqShopList target range", &acc, ip, false, sink);
        return;
    }
    let merchant = ctx.sess.world.mobs[target].mob.merchant;
    if merchant == 0 {
        send_lang_msg(ctx, sink, conn, NN_HE_IS_NOT_MERCHANT);
        return;
    }
    let (cx, cy) = (ctx.sess.world.mobs[conn].target_x, ctx.sess.world.mobs[conn].target_y);
    let (nx, ny) = (
        ctx.sess.world.mobs[target].target_x,
        ctx.sess.world.mobs[target].target_y,
    );
    if !crate::world::item_grid::in_view(cx, cy, nx, ny) {
        return;
    }
    if merchant == 1 {
        ctx.sess
            .world
            .with_dispatch(|w| send_shop_list(w, sink, conn, target, 1));
    } else if merchant == 19 {
        ctx.sess
            .world
            .with_dispatch(|w| send_shop_list(w, sink, conn, target, 3));
    }
}
