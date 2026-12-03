//! Runtime configuration, `QuestExtSink`, `QuestExtContext`, and shared helpers for Slice 21.

use crate::tables::effects::EF_GRADE0;
use crate::tables::spawn_tables::{ITEM_PLACE_CARRY, MSG_GUILD_INFO_OPCODE};
use crate::tables::{MAX_CARRY, MAX_MOB, MAX_USER};
use dbsrv_core::protocol::types::Item;

use crate::dispatch::grid_multicast::grid_multicast_pos;
use crate::dispatch::unicast::send_item;
use crate::items::ability::{get_item_ability_nosanc, get_item_ability_nosanc_soa};
use crate::items::inventory::next_carry;
use crate::packets::quest_wire::{MSG_DB_UPDATE_SAPPHIRE_OPCODE, TreasureEntry};
use crate::packets::send_packets::{
    MSG_GUILD_INFO_SIZE, MSG_STANDARD_PARM_SIZE, encode_guild_info, encode_standard_parm,
};
use crate::packets::world_wire::MsgWorldParm2Wire;
use crate::systems::item_handlers_state::{push_b, push_i};
use crate::systems::quest_ext_soa::QuestExtSoA;
use crate::systems::quest_kingdom_a::handle_quest_kingdom;
use crate::systems::quest_progression_a::handle_quest_progression_a;
use crate::systems::quest_progression_b::handle_quest_progression_b;
use crate::systems::quest_router::resolve_npc_mode;
use crate::systems::quest_special_a::handle_quest_special;
use crate::systems::whisper_state::WhisperLocalTime;
use crate::systems::world_event_state::cstr_bytes;
use crate::systems::world_quest_state::{
    NN_CANT_WHEN_AUTO_TRADE, NN_NO_HAVE_QUEST, WorldQuestContext, WorldQuestSink, emit_wq_log, put_wq_item,
    send_wq_lang,
};

/// Configuration injected from host globals (`Sapphire`, `StatSapphire`, `g_pTreasure`, clock) into Slice 21.
#[derive(Debug, Clone)]
pub struct QuestExtConfig {
    pub sapphire: i32,
    pub stat_sapphire: i32,
    pub kibita_soul: bool,
    pub wall_unix_secs: i64,
    pub tz_offset_secs: i64,
    pub treasure: [TreasureEntry; 8],
}

impl Default for QuestExtConfig {
    fn default() -> Self {
        Self {
            sapphire: 8,
            stat_sapphire: 30,
            kibita_soul: false,
            wall_unix_secs: 1_700_000_000,
            tz_offset_secs: 0,
            treasure: [TreasureEntry::default(); 8],
        }
    }
}

/// Host callback boundary extending [`WorldQuestSink`] for `CharLogOut`.
pub trait QuestExtSink: WorldQuestSink {
    fn on_char_logout(&mut self, conn: usize);
}

/// Combined borrowed world, quest-runtime, config, and Slice 21 SoA context.
pub struct QuestExtContext<'a, 'b, 'c, 'd> {
    pub wq: &'a mut WorldQuestContext<'b, 'c, 'd>,
    pub cfg: &'a QuestExtConfig,
    pub ext_soa: Option<&'a mut QuestExtSoA>,
}

/// Returns Gregorian local calendar time derived from `cfg.wall_unix_secs` and `cfg.tz_offset_secs`.
#[must_use]
#[inline]
pub fn quest_local_time(cfg: &QuestExtConfig) -> WhisperLocalTime {
    WhisperLocalTime::from_unix_local(cfg.wall_unix_secs, cfg.tz_offset_secs)
}

/// Returns weekday (`0 = Sunday .. 6 = Saturday`, `tm_wday`) derived from `wall_unix_secs + tz_offset_secs`.
#[must_use]
#[inline]
pub const fn quest_local_wday(cfg: &QuestExtConfig) -> i32 {
    let days = (cfg.wall_unix_secs + cfg.tz_offset_secs).div_euclid(86_400);
    (days + 4).rem_euclid(7) as i32
}

/// Syncs a mutated carry slot (`0..MAX_CARRY`) into both `WorldQuestSoA` and `QuestExtSoA` and sends `SendItem`.
#[inline]
pub(crate) fn sync_and_send_carry(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    slot: usize,
) {
    let copy = ctx.wq.sess.world.mobs[conn].mob.carry[slot];
    if ctx.wq.sess.world.use_soa {
        if let Some(wq) = ctx.wq.wq_soa.as_deref_mut() {
            wq.update_carry_slot(conn, slot, copy.index);
        }
        if let Some(es) = ctx.ext_soa.as_deref_mut() {
            es.update_carry_slot(conn, slot, copy.index);
        }
    }
    ctx.wq
        .sess
        .world
        .with_dispatch(|w| send_item(w, sink, conn, ITEM_PLACE_CARRY, slot as i32, &copy));
}

/// Clears `carry[slot]` and syncs SoA + client (`BASE_ClearItem` + `SendItem`).
#[inline]
pub(crate) fn clear_ext_carry_slot(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    slot: usize,
) {
    ctx.wq.sess.world.mobs[conn].mob.carry[slot] = Item::empty();
    sync_and_send_carry(ctx, sink, conn, slot);
}

/// Inserts `item` into `conn`'s carry inventory via `put_wq_item` and resyncs `QuestExtSoA`.
#[inline]
pub(crate) fn put_ext_item(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    item: &Item,
) -> bool {
    let ok = put_wq_item(ctx.wq, sink, conn, item);
    if ok
        && ctx.wq.sess.world.use_soa
        && let Some(es) = ctx.ext_soa.as_deref_mut()
    {
        es.sync_carry(conn, &ctx.wq.sess.world.mobs[conn].mob.carry);
    }
    ok
}

/// Counts usable sapphire equivalents (`697` = 1, `4131` = 10) and whether `3336` (`RetornoHab`) is carried.
#[inline]
pub(crate) fn count_sapphires_ext(ctx: &QuestExtContext<'_, '_, '_, '_>, conn: usize) -> (i32, bool) {
    let carry = &ctx.wq.sess.world.mobs[conn].mob.carry;
    if ctx.wq.sess.world.use_soa
        && let Some(es) = ctx.ext_soa.as_deref()
    {
        return es.count_sapphires(conn, carry);
    }
    let (mut total, mut ret) = (0i32, false);
    let mut i = 0usize;
    while i < MAX_CARRY - 4 {
        match carry[i].index {
            697 => total += 1,
            4131 => total += 10,
            3336 => ret = true,
            _ => {}
        }
        i = next_carry(carry, i);
    }
    (total, ret)
}

/// Consumes up to `amount` sapphire points (`697` = 1, `4131` = 10), matching either `KING`/`KINGDOM` clamp or `MESTREHAB` `>= 10`.
pub(crate) fn consume_sapphires_ext(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    mut rem: i32,
    clamp_4131: bool,
) -> i32 {
    let mut i = 0usize;
    while i < MAX_CARRY - 4 && rem > 0 {
        let idx = ctx.wq.sess.world.mobs[conn].mob.carry[i].index;
        if idx == 697 {
            clear_ext_carry_slot(ctx, sink, conn, i);
            rem -= 1;
        } else if idx == 4131 && (clamp_4131 || rem >= 10) {
            clear_ext_carry_slot(ctx, sink, conn, i);
            rem = if rem < 10 { 0 } else { rem - 10 };
        }
        i = next_carry(&ctx.wq.sess.world.mobs[conn].mob.carry, i);
    }
    rem
}

/// Sends `MSG_DBUpdateSapphire` (`16B`) via `DBServerSocket.SendOneMessage`.
#[inline]
pub(crate) fn send_update_sapphire_db(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    is_blue: bool,
) {
    let pkt: [u8; MSG_STANDARD_PARM_SIZE] = encode_standard_parm(
        MSG_DB_UPDATE_SAPPHIRE_OPCODE,
        0,
        ctx.wq.sess.world.state.current_time,
        i32::from(is_blue),
    );
    sink.on_db_send_packet(&pkt);
}

/// Sends `MSG_GuildInfo` (`24B`) for guild leader updates via `DBServerSocket.SendOneMessage`.
#[inline]
pub(crate) fn send_guild_info_db(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    guild: usize,
) {
    if guild >= ctx.wq.sess.world.guild_info.len() {
        return;
    }
    let info = ctx.wq.sess.world.guild_info[guild];
    let pkt: [u8; MSG_GUILD_INFO_SIZE] = encode_guild_info(
        MSG_GUILD_INFO_OPCODE,
        conn as i16,
        ctx.wq.sess.world.state.current_time,
        guild as i32,
        &info,
    );
    sink.on_db_send_packet(&pkt);
}

/// AOI 33x33 grid multicast using `WorldQuestSoA` fast path when `use_soa == true`.
#[inline]
pub(crate) fn multicast_ext_mob_aoi(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    mob: usize,
    raw: &mut [u8],
) {
    let (tx, ty) = (
        ctx.wq.sess.world.mobs[mob].target_x,
        ctx.wq.sess.world.mobs[mob].target_y,
    );
    if ctx.wq.sess.world.use_soa
        && let Some(soa) = ctx.wq.wq_soa.as_deref()
        && soa.multicast_aoi_in_order(
            ctx.wq.sess.world.mobs,
            ctx.wq.sess.world.mob_grid,
            sink,
            (tx, ty),
            raw,
            0,
        )
    {
        return;
    }
    ctx.wq
        .sess
        .world
        .with_dispatch(|w| grid_multicast_pos(w, sink, tx, ty, raw, 0));
}

/// Processes `_MSG_Quest` packets across progression (Slice 20) plus Kingdom & Special handlers (Slice 21).
#[inline(never)]
pub fn exec_msg_quest_ext(
    ctx: &mut QuestExtContext<'_, '_, '_, '_>,
    sink: &mut dyn QuestExtSink,
    conn: usize,
    raw: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.wq.sess.world.users.len() || conn >= ctx.wq.sess.world.mobs.len() {
        return;
    }
    let Some(pkt) = MsgWorldParm2Wire::decode(raw) else {
        return;
    };
    let (npc_index_i32, confirm) = (pkt.parm1, pkt.parm2);
    if npc_index_i32 < MAX_USER as i32
        || npc_index_i32 >= MAX_MOB as i32
        || (npc_index_i32 as usize) >= ctx.wq.sess.world.mobs.len()
    {
        return;
    }
    let npc_index = npc_index_i32 as usize;

    let opp = ctx.wq.sess.session.ext[conn].trade_opponent_id;
    if opp != 0 {
        sink.on_remove_trade(opp as usize);
        sink.on_remove_trade(conn);
        return;
    }
    if ctx.wq.sess.world.users[conn].trade_mode != 0 {
        send_wq_lang(ctx.wq, sink, conn, NN_CANT_WHEN_AUTO_TRADE);
        return;
    }

    let npc_merc = i32::from(ctx.wq.sess.world.mobs[npc_index].mob.merchant);
    let equip0 = ctx.wq.sess.world.mobs[npc_index].mob.equip[0];
    let npc_grade = if ctx.wq.sess.world.use_soa {
        get_item_ability_nosanc_soa(&equip0, EF_GRADE0, ctx.wq.sess.world.item_list)
    } else {
        get_item_ability_nosanc(&equip0, EF_GRADE0, ctx.wq.sess.world.item_list)
    };
    let npc_mode = resolve_npc_mode(npc_merc, npc_grade, &equip0);

    if npc_mode == -2 {
        let npc_name = ctx.wq.sess.world.mobs[npc_index].mob.mob_name;
        let acc = ctx.wq.sess.world.users[conn].account_name;
        let ip = ctx.wq.sess.world.users[conn].ip;
        let mut lp = 0usize;
        let lbuf = &mut *ctx.wq.state.log_buf;
        push_b(lbuf, &mut lp, b"etc,quest npc sem EF_GRADE0: ");
        push_b(lbuf, &mut lp, cstr_bytes(&npc_name));
        emit_wq_log(lbuf, lp, &acc, ip, sink);
        send_wq_lang(ctx.wq, sink, conn, NN_NO_HAVE_QUEST);
        return;
    }
    if npc_mode == -1 {
        send_wq_lang(ctx.wq, sink, conn, NN_NO_HAVE_QUEST);
        return;
    }

    if handle_quest_progression_a(ctx.wq, sink, conn, npc_index, confirm, npc_mode)
        || handle_quest_progression_b(ctx.wq, sink, conn, npc_index, confirm, npc_mode)
        || handle_quest_kingdom(ctx, sink, conn, npc_index, confirm, npc_mode)
        || handle_quest_special(ctx, sink, conn, npc_index, confirm, npc_mode)
    {
        return;
    }

    let acc = ctx.wq.sess.world.users[conn].account_name;
    let ip = ctx.wq.sess.world.users[conn].ip;
    let mut lp = 0usize;
    let lbuf = &mut *ctx.wq.state.log_buf;
    push_b(lbuf, &mut lp, b"etc,quest ");
    push_i(lbuf, &mut lp, npc_merc);
    push_b(lbuf, &mut lp, b" ");
    push_i(lbuf, &mut lp, npc_grade);
    emit_wq_log(lbuf, lp, &acc, ip, sink);
}
