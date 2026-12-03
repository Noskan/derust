//! Runtime state, NPC modes, `Language.h` IDs, `WorldQuestSink`, and zero-alloc helpers for Slice 20.

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::unicast::{send_client_message, send_item, send_say};
use crate::entities::progression::compute_mob_current_score;
use crate::items::inventory::{carry_usable, next_carry};
use crate::items::stack::{is_quest_stack_item, stack_item_in_carry};
use crate::loaders::language::LangArg;
use crate::packets::send_packets::{encode_message_chat, encode_motion};
pub use crate::packets::world_wire::*;
use crate::systems::affect_tick::set_affect_world;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_soa::WorldQuestSoA;
use crate::tables::spawn_tables::ITEM_PLACE_CARRY;
use crate::tables::{
    MAX_CARRY, MAX_GUILDZONE, MAX_USER, MESSAGE_LENGTH, MOB_EMPTY, MSG_MESSAGE_CHAT_OPCODE, MSG_MOTION_OPCODE,
    USER_PLAY,
};

/// Host boundary extending `SessionSink` for Slice 20 trade-close and Slice 21 quest sub-routers.
pub trait WorldQuestSink: SessionSink {
    fn on_remove_trade(&mut self, conn: usize);
    fn on_quest_kingdom(
        &mut self,
        conn: usize,
        npc_index: usize,
        confirm: i32,
        npc_mode: i32,
        npc_merc: i32,
        npc_grade: i32,
    ) -> bool;
    fn on_quest_special(
        &mut self,
        conn: usize,
        npc_index: usize,
        confirm: i32,
        npc_mode: i32,
        npc_merc: i32,
        npc_grade: i32,
    ) -> bool;
}

/// Persistent runtime state & zero-alloc scratch buffers for Slice 20.
#[derive(Debug, Clone)]
pub struct WorldQuestRuntimeState {
    pub guild_imposto_id: [i32; MAX_GUILDZONE],
    pub free_exp: i32,
    pub kefra_live: i32,
    pub log_buf: Box<[u8; 4096]>,
    pub fmt_buf: Vec<u8>,
    pub mod_slots: Vec<usize>,
}

impl Default for WorldQuestRuntimeState {
    fn default() -> Self {
        Self {
            guild_imposto_id: [0; MAX_GUILDZONE],
            free_exp: 35,
            kefra_live: 1,
            log_buf: Box::new([0u8; 4096]),
            fmt_buf: Vec::with_capacity(256),
            mod_slots: Vec::with_capacity(MAX_CARRY),
        }
    }
}

/// Combined borrowed world/session/quest context for Slice 20 handlers.
pub struct WorldQuestContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub state: &'a mut WorldQuestRuntimeState,
    pub wq_soa: Option<&'a mut WorldQuestSoA>,
}

#[cold]
fn emit_lossy_wq(sink: &mut dyn WorldQuestSink, msg: &[u8], tag: &[u8], ip: u32) {
    sink.on_user_log(&String::from_utf8_lossy(msg), &String::from_utf8_lossy(tag), ip);
}

/// Dispatches `buf[..len]` to `on_user_log` without heap allocation on valid UTF-8.
#[inline]
pub(crate) fn emit_wq_log(buf: &[u8], len: usize, tag_raw: &[u8], ip: u32, sink: &mut dyn WorldQuestSink) {
    let msg_b = &buf[..len];
    let tag_b = cstr_bytes(tag_raw);
    match (core::str::from_utf8(msg_b), core::str::from_utf8(tag_b)) {
        (Ok(ms), Ok(ts)) => sink.on_user_log(ms, ts, ip),
        _ => emit_lossy_wq(sink, msg_b, tag_b, ip),
    }
}

#[inline]
fn copy_lang_raw(ctx: &WorldQuestContext<'_, '_, '_>, id: i32, stack: &mut [u8; MESSAGE_LENGTH]) -> usize {
    ctx.sess.world.lang.get_raw(id).map_or(0, |r| {
        let len = r.len().min(MESSAGE_LENGTH);
        stack[..len].copy_from_slice(&r[..len]);
        len
    })
}

#[inline]
fn copy_lang_fmt(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    id: i32,
    args: &[LangArg<'_>],
    stack: &mut [u8; 256],
) -> usize {
    ctx.sess.world.lang.format_into(id, args, &mut ctx.state.fmt_buf);
    let n = ctx.state.fmt_buf.len().min(256);
    stack[..n].copy_from_slice(&ctx.state.fmt_buf[..n]);
    n
}

#[inline]
pub(crate) fn send_wq_lang(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    id: i32,
) {
    let mut stack = [0u8; MESSAGE_LENGTH];
    let n = copy_lang_raw(ctx, id, &mut stack);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &stack[..n]));
}

#[inline]
pub(crate) fn send_wq_fmt_client(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    id: i32,
    args: &[LangArg<'_>],
) {
    let mut stack = [0u8; 256];
    let n = copy_lang_fmt(ctx, id, args, &mut stack);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &stack[..n]));
}

#[inline]
fn try_soa_multicast(
    ctx: &WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    mob: usize,
    raw: &mut [u8],
) -> bool {
    let Some(soa) = ctx.wq_soa.as_deref() else {
        return false;
    };
    let (tx, ty) = (ctx.sess.world.mobs[mob].target_x, ctx.sess.world.mobs[mob].target_y);
    soa.multicast_aoi_in_order(ctx.sess.world.mobs, ctx.sess.world.mob_grid, sink, (tx, ty), raw, 0)
}

#[inline]
pub(crate) fn send_wq_say(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    npc_index: usize,
    msg: &[u8],
) {
    if ctx.sess.world.use_soa && npc_index < ctx.sess.world.mobs.len() {
        let mut raw = encode_message_chat(
            MSG_MESSAGE_CHAT_OPCODE,
            npc_index as i16,
            ctx.sess.world.state.current_time,
            msg,
        );
        if try_soa_multicast(ctx, sink, npc_index, &mut raw) {
            return;
        }
    }
    ctx.sess.world.with_dispatch(|w| send_say(w, sink, npc_index, msg));
}

#[inline]
pub(crate) fn send_wq_say_lang(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    npc: usize,
    id: i32,
) {
    let mut stack = [0u8; MESSAGE_LENGTH];
    let n = copy_lang_raw(ctx, id, &mut stack);
    send_wq_say(ctx, sink, npc, &stack[..n]);
}

#[inline]
pub(crate) fn send_wq_say_fmt(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    npc: usize,
    id: i32,
    args: &[LangArg<'_>],
) {
    let mut stack = [0u8; 256];
    let n = copy_lang_fmt(ctx, id, args, &mut stack);
    send_wq_say(ctx, sink, npc, &stack[..n]);
}

#[inline]
pub(crate) fn send_wq_emotion(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    motion: i16,
    parm: i16,
) {
    if ctx.sess.world.use_soa && conn < ctx.sess.world.mobs.len() {
        let mut raw = encode_motion(
            MSG_MOTION_OPCODE,
            conn as i16,
            ctx.sess.world.state.current_time,
            motion,
            parm,
            0,
        );
        if try_soa_multicast(ctx, sink, conn, &mut raw) {
            return;
        }
    }
    ctx.sess
        .world
        .with_dispatch(|w| crate::dispatch::unicast::send_emotion(w, sink, conn, motion, parm));
}

#[inline]
pub(crate) fn find_carry_item(ctx: &WorldQuestContext<'_, '_, '_>, conn: usize, target_id: i16) -> usize {
    let carry = &ctx.sess.world.mobs[conn].mob.carry;
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.wq_soa.as_deref()
    {
        return soa.find_first_item(conn, carry, target_id);
    }
    let mut pos = 0usize;
    while pos < MAX_CARRY - 4 {
        if carry[pos].index == target_id {
            break;
        }
        pos = next_carry(carry, pos);
    }
    pos
}

#[inline]
pub(crate) fn sync_wq_carry_slot(ctx: &mut WorldQuestContext<'_, '_, '_>, conn: usize, slot: usize, idx: i16) {
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.wq_soa.as_deref_mut()
    {
        soa.update_carry_slot(conn, slot, idx);
    }
}

#[inline]
pub(crate) fn recompute_wq_score(ctx: &mut WorldQuestContext<'_, '_, '_>, conn: usize) {
    let use_soa = ctx.sess.world.use_soa;
    compute_mob_current_score(
        &mut ctx.sess.world.mobs[conn],
        conn,
        ctx.sess.world.users,
        &[],
        ctx.sess.world.item_list,
        use_soa,
    );
}

#[inline]
pub(crate) fn apply_quest_affect(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    conn: usize,
    skill_num: i32,
    time: i32,
    level: i32,
) {
    let spells = ctx.sess.spells;
    let mobs = &mut ctx.sess.world.mobs;
    if conn == 0 || conn >= mobs.len() || mobs[conn].mode == MOB_EMPTY {
        return;
    }
    let _ = ctx
        .sess
        .world
        .with_dispatch(|w| set_affect_world(w, spells, None, None, conn, skill_num, time, level));
}

#[inline]
fn emit_carry_slot(ctx: &mut WorldQuestContext<'_, '_, '_>, sink: &mut dyn WorldQuestSink, conn: usize, slot: usize) {
    let copy = ctx.sess.world.mobs[conn].mob.carry[slot];
    sync_wq_carry_slot(ctx, conn, slot, copy.index);
    ctx.sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &copy));
}

/// Inserts `item` into `conn`'s carry inventory matching `ItemSpawnSystem.cpp::PutItem` + syncs `WorldQuestSoA`.
pub(crate) fn put_wq_item(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    sink: &mut dyn WorldQuestSink,
    conn: usize,
    item: &Item,
) -> bool {
    if conn == 0 || conn >= MAX_USER || ctx.sess.world.users[conn].mode != USER_PLAY || item.index <= 0 {
        return false;
    }
    if is_quest_stack_item(item.index) {
        ctx.state.mod_slots.clear();
        let Some(count) = stack_item_in_carry(&mut ctx.sess.world.mobs[conn].mob.carry, item, &mut ctx.state.mod_slots)
        else {
            send_wq_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
            return false;
        };
        for i in 0..count {
            let slot = ctx.state.mod_slots[i];
            emit_carry_slot(ctx, sink, conn, slot);
        }
        return true;
    }
    let pos = if ctx.sess.world.use_soa
        && let Some(soa) = ctx.wq_soa.as_deref()
    {
        soa.find_first_empty_usable(conn, &ctx.sess.world.mobs[conn].mob.carry)
    } else {
        let carry = &ctx.sess.world.mobs[conn].mob.carry;
        let mut p = 0usize;
        while p < MAX_CARRY - 4 && carry[p].index != 0 {
            p = next_carry(carry, p);
        }
        p
    };
    if carry_usable(&ctx.sess.world.mobs[conn].mob.carry, pos as i32) {
        ctx.sess.world.mobs[conn].mob.carry[pos] = *item;
        emit_carry_slot(ctx, sink, conn, pos);
        true
    } else {
        send_wq_lang(ctx, sink, conn, NN_YOU_HAVE_NO_SPACE_TO_TRADE);
        false
    }
}

#[inline]
fn particle_qty(slot: &Item) -> i32 {
    if slot.effects[0].effect == 61 {
        i32::from(slot.effects[0].value)
    } else {
        1
    }
}

/// Exact `ItemSpawnSystem.cpp::Combine` parity for Jeffi Ori/Lac conversion + `WorldQuestSoA` sync.
pub(crate) fn combine_jeffi_particles(
    ctx: &mut WorldQuestContext<'_, '_, '_>,
    conn: usize,
    item_id: i32,
    prize_id: i32,
) {
    let found = ctx.sess.world.mobs[conn]
        .mob
        .carry
        .iter()
        .filter(|s| i32::from(s.index) == item_id)
        .map(particle_qty)
        .take_while(|_| true)
        .fold(0i32, |acc, q| if acc >= 10 { acc } else { acc + q });
    if found < 10 {
        return;
    }
    let mut cleared = 0i32;
    for slot in &mut ctx.sess.world.mobs[conn].mob.carry {
        if cleared >= found {
            break;
        }
        if i32::from(slot.index) != item_id {
            continue;
        }
        cleared += particle_qty(slot);
        if slot.effects[0].effect == 61 && slot.effects[0].value > 10 {
            slot.effects[0].value -= 10;
        } else {
            *slot = Item::empty();
        }
    }
    let mut eff59 = |m: u16, base: u16| ItemEffect {
        effect: 59,
        value: ((ctx.sess.world.rng.next_u16() % m) + base) as u8,
    };
    let prize = Item::new(prize_id as i16, [eff59(100, 0), eff59(100, 0), eff59(50, 50)]);
    if let Some(free) = ctx.sess.world.mobs[conn].mob.carry.iter().position(|it| it.index == 0) {
        ctx.sess.world.mobs[conn].mob.carry[free] = prize;
    }
    if ctx.sess.world.use_soa
        && let Some(soa) = ctx.wq_soa.as_deref_mut()
    {
        soa.sync_carry(conn, &ctx.sess.world.mobs[conn].mob.carry);
    }
}
