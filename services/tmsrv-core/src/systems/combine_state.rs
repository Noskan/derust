//! Runtime state, `CombineHandlerSink`, and zero-alloc shared helpers for Slice 17 (`handlers/combine/*.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_client_message, send_client_signal_parm, send_item};
use crate::items::inventory::{carry_usable, next_carry};
use crate::items::stack::{consume_item_amount, is_quest_stack_item, stack_item_in_carry};
use crate::items::visual::write_item_code_buf_len;
use crate::loaders::settings::CompRateConfig;
use crate::packets::combine_wire::{MSG_COMBINE_COMPLETE_OPCODE, MsgCombineItemWire};
use crate::systems::combine_soa::CombineSoA;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::session_lifecycle::remove_trade;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{ESCENE_FIELD, MAX_CARRY, MAX_COMBINE, MAX_USER, USER_PLAY};

pub const NN_CANT_REFINE_MORE: i32 = 75;
pub const NN_YOU_HAVE_NO_SPACE_TO_TRADE: i32 = 86;
pub const NN_PROCESSING_COMPLETE: i32 = 158;
pub const DN_D_COST: i32 = 204;
pub const NN_COMBINE_FAILED: i32 = 269;
pub const SS_COMBINE_SUCCEED: i32 = 270;
pub const NN_WRONG_COMBINATION: i32 = 271;
pub const SS_COMBIN_12SUCC: i32 = 462;

/// Host boundary extending `SessionSink` for Slice 17 crafting/combine audit logs.
pub trait CombineHandlerSink: SessionSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32);
}

/// C++17 `Basedef.cpp` default composition rates (`g_pEhreRate`, `g_pOdinRate`, `g_p*Base`, `g_pAnctChance`).
#[must_use]
pub fn default_combine_rates() -> CompRateConfig {
    CompRateConfig {
        ehre_rate: [0, 100, 100, 40, 10, 10, 100, 100, 100, 100],
        tiny_base: 15,
        shany_base: 35,
        ailyn_base: 10,
        agatha_base: 15,
        odin_rate: [0, 35, 100, 40, 10, 10, 100, 100, 100, 100, 100, 100],
        item_sanc_rate_12: [1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 15],
        item_sanc_rate_12_minus: [2, 3, 4, 5],
        anct_chance: [2, 4, 10],
    }
}

/// Configuration flags for Slice 17 combine handlers (`LOCALSERVER`, rates).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombineHandlerConfig {
    pub local_server: bool,
    pub comp_rates: CompRateConfig,
}

impl Default for CombineHandlerConfig {
    fn default() -> Self {
        Self {
            local_server: false,
            comp_rates: default_combine_rates(),
        }
    }
}

/// Persistent Slice 17 runtime state with reusable zero-alloc log/message scratch buffers.
#[derive(Debug, Clone)]
pub struct CombineRuntimeState {
    pub cfg: CombineHandlerConfig,
    pub log_buf: Box<[u8; 4096]>,
    pub code_buf: Box<[u8; 256]>,
    pub msg_buf: Box<[u8; 256]>,
}

impl Default for CombineRuntimeState {
    fn default() -> Self {
        Self {
            cfg: CombineHandlerConfig::default(),
            log_buf: Box::new([0u8; 4096]),
            code_buf: Box::new([0u8; 256]),
            msg_buf: Box::new([0u8; 256]),
        }
    }
}

/// Combined mutable session/world context for Slice 17 crafting handlers.
pub struct CombineContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub state: &'a mut CombineRuntimeState,
    pub combine_soa: Option<&'a mut CombineSoA>,
}

/// Validates submitted `InvenPos[0..8]` carry slots and exact item contents (`memcmp`).
pub(crate) fn validate_combine_inputs(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    raw: &[u8],
    mismatch_tag: &[u8],
) -> Option<MsgCombineItemWire> {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.mobs.len() || conn >= ctx.sess.world.users.len() {
        return None;
    }
    let pkt = MsgCombineItemWire::decode(raw)?;
    for i in 0..MAX_COMBINE {
        if pkt.items[i].index == 0 {
            continue;
        }
        let inv_pos = i32::from(pkt.inven_pos[i]);
        if !carry_usable(&ctx.sess.world.mobs[conn].mob.carry, inv_pos) {
            remove_trade(ctx.sess, sink, conn);
            return None;
        }
        if ctx.sess.world.mobs[conn].mob.carry[inv_pos as usize] != pkt.items[i] {
            let acc = ctx.sess.world.users[conn].account_name;
            let ip = ctx.sess.world.users[conn].ip;
            emit_combine_log(mismatch_tag, cstr_bytes(&acc), ip, true, sink);
            send_combine_complete(ctx, sink, conn, 0);
            return None;
        }
    }
    Some(pkt)
}

/// Clears or decrements submitted `Carry` slots starting at `start_slot`, syncing `CombineSoA` & sending `_MSG_SendItem`.
pub(crate) fn consume_combine_slots(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pkt: &MsgCombineItemWire,
    start_slot: usize,
    skip_slot1: bool,
    consume_4127_amount: bool,
) {
    for i in start_slot..MAX_COMBINE {
        if pkt.items[i].index == 0 || (skip_slot1 && i == 1) {
            continue;
        }
        let pos = i32::from(pkt.inven_pos[i]) as usize;
        if consume_4127_amount && pkt.items[i].index == 4127 {
            consume_item_amount(&mut ctx.sess.world.mobs[conn].mob.carry[pos], 1);
        } else {
            ctx.sess.world.mobs[conn].mob.carry[pos] = Item::empty();
        }
        let updated = ctx.sess.world.mobs[conn].mob.carry[pos];
        if ctx.sess.world.use_soa
            && let Some(soa) = ctx.combine_soa.as_deref_mut()
        {
            soa.update_carry_slot(conn, pos, updated.index);
        }
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, pos as i32, &updated));
    }
}

/// Updates `Carry[pos]` and `CombineSoA` bitmasks without emitting `_MSG_SendItem` yet.
#[inline]
pub(crate) fn set_carry_only(ctx: &mut CombineContext<'_, '_, '_>, conn: usize, pos: usize, item: Item) {
    ctx.sess.world.mobs[conn].mob.carry[pos] = item;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref_mut()
    {
        soa.update_carry_slot(conn, pos, item.index);
    }
}

/// Sends `_MSG_SendItem` for `Carry[pos]`.
#[inline]
pub(crate) fn send_carry_slot(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pos: usize,
) {
    let item = ctx.sess.world.mobs[conn].mob.carry[pos];
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, pos as i32, &item));
}

/// Writes an `Item` to `Carry[pos]`, updates `CombineSoA` bitmasks, and sends `_MSG_SendItem`.
#[inline]
pub(crate) fn write_carry_and_send(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pos: usize,
    item: Item,
) {
    set_carry_only(ctx, conn, pos, item);
    send_carry_slot(ctx, sink, conn, pos);
}

/// Logs banner + concatenated `BASE_GetItemCode` inputs + separator; returns `input_log_len` kept in `state.log_buf`.
pub(crate) fn log_combine_inputs(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    pkt: &MsgCombineItemWire,
    banner: &[u8],
) -> usize {
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    emit_combine_log(banner, cstr_bytes(&acc), ip, true, sink);
    let mut pos = 0usize;
    let ilist = ctx.sess.world.item_list;
    for it in pkt.items {
        if it.index != 0 {
            let clen = write_item_code_buf_len(&it, ilist, &mut *ctx.state.code_buf);
            push_b(&mut *ctx.state.log_buf, &mut pos, &ctx.state.code_buf[..clen]);
        }
    }
    emit_combine_log(&ctx.state.log_buf[..pos], cstr_bytes(&acc), ip, true, sink);
    emit_combine_log(b"*** ------------------- ***", cstr_bytes(&acc), ip, true, sink);
    pos
}

/// Logs `"{AccountName} {BASE_GetItemCode(&Carry[pos])}"` with `tag` and `users[conn].ip`.
pub(crate) fn log_combine_success_item(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    carry_pos: usize,
    tag: &[u8],
) {
    let item = ctx.sess.world.mobs[conn].mob.carry[carry_pos];
    let clen = write_item_code_buf_len(&item, ctx.sess.world.item_list, &mut *ctx.state.code_buf);
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    let mut pos = 0usize;
    push_b(&mut *ctx.state.log_buf, &mut pos, cstr_bytes(&acc));
    push_b(&mut *ctx.state.log_buf, &mut pos, b" ");
    push_b(&mut *ctx.state.log_buf, &mut pos, &ctx.state.code_buf[..clen]);
    emit_combine_log(&ctx.state.log_buf[..pos], tag, ip, true, sink);
}

#[inline]
pub(crate) fn roll_combine_115(ctx: &mut CombineContext<'_, '_, '_>) -> i32 {
    let mut r = ctx.sess.world.rng.next_i32() % 115;
    if r >= 100 {
        r -= 15;
    }
    r
}

#[inline]
pub(crate) fn send_combine_complete(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    code: i32,
) {
    ctx.sess
        .world
        .with_dispatch(|w| send_client_signal_parm(w, sink, conn, ESCENE_FIELD, MSG_COMBINE_COMPLETE_OPCODE, code));
}

#[inline]
pub(crate) fn send_combine_lang(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    lang_id: i32,
) {
    if let Some(raw) = ctx.sess.world.lang.get_raw(lang_id) {
        let mut buf = [0u8; 128];
        let n = raw.len().min(buf.len());
        buf[..n].copy_from_slice(&raw[..n]);
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, &buf[..n]));
    }
}

/// Sends formatted `"{msg}({a}/{b})"` cleanly without heap allocation.
pub(crate) fn send_combine_lang_ratio(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    lang_id: i32,
    a: i32,
    b: i32,
) {
    let Some(raw) = ctx.sess.world.lang.get_raw(lang_id) else {
        return;
    };
    let mut pos = 0usize;
    let n = raw.len().min(ctx.state.msg_buf.len());
    ctx.state.msg_buf[..n].copy_from_slice(&raw[..n]);
    pos += n;
    push_b(&mut *ctx.state.msg_buf, &mut pos, b"(");
    push_i(&mut *ctx.state.msg_buf, &mut pos, a);
    push_b(&mut *ctx.state.msg_buf, &mut pos, b"/");
    push_i(&mut *ctx.state.msg_buf, &mut pos, b);
    push_b(&mut *ctx.state.msg_buf, &mut pos, b")");
    let msg = &ctx.state.msg_buf[..pos];
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, msg));
}

/// Emits log bytes cleanly (no UTF-8 alloc for ASCII inputs).
#[inline]
pub(crate) fn emit_combine_log(
    msg_b: &[u8],
    tag_b: &[u8],
    ip: u32,
    is_item_log: bool,
    sink: &mut dyn CombineHandlerSink,
) {
    match (core::str::from_utf8(msg_b), core::str::from_utf8(tag_b)) {
        (Ok(ms), Ok(ts)) => {
            if is_item_log {
                sink.on_item_log(ms, ts, ip);
            } else {
                sink.on_user_log(ms, ts, ip);
            }
        }
        _ => {
            let ms = String::from_utf8_lossy(msg_b);
            let ts = String::from_utf8_lossy(tag_b);
            if is_item_log {
                sink.on_item_log(&ms, &ts, ip);
            } else {
                sink.on_user_log(&ms, &ts, ip);
            }
        }
    }
}

/// Inserts `reward` into usable `Carry` slots (`PutItem(..., bStack=TRUE)`) and syncs `CombineSoA`.
pub(crate) fn put_combine_reward(
    ctx: &mut CombineContext<'_, '_, '_>,
    sink: &mut dyn CombineHandlerSink,
    conn: usize,
    reward: &Item,
) {
    if conn == 0
        || conn >= MAX_USER
        || conn >= ctx.sess.world.users.len()
        || conn >= ctx.sess.world.mobs.len()
        || ctx.sess.world.users[conn].mode != USER_PLAY
        || reward.index <= 0
    {
        return;
    }
    if is_quest_stack_item(reward.index) {
        let mut modified = Vec::with_capacity(MAX_CARRY);
        let Some(count) = stack_item_in_carry(&mut ctx.sess.world.mobs[conn].mob.carry, reward, &mut modified) else {
            send_combine_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
            return;
        };
        for &slot in modified.iter().take(count) {
            let idx = ctx.sess.world.mobs[conn].mob.carry[slot].index;
            if ctx.sess.world.use_soa
                && let Some(soa) = ctx.combine_soa.as_deref_mut()
            {
                soa.update_carry_slot(conn, slot, idx);
            }
            send_carry_slot(ctx, sink, conn, slot);
        }
        return;
    }
    let pos = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.combine_soa.as_deref()
    {
        soa.first_free_carry_usable(conn, &ctx.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.sess.world.mobs[conn].mob.carry;
        let mut p = 0usize;
        while p < MAX_CARRY - 4 {
            if carry[p].index == 0 {
                break;
            }
            p = next_carry(carry, p);
        }
        p
    };
    if carry_usable(&ctx.sess.world.mobs[conn].mob.carry, pos as i32) {
        write_carry_and_send(ctx, sink, conn, pos, *reward);
    } else {
        send_combine_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
    }
}
