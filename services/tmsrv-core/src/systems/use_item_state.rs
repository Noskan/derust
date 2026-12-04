//! Runtime config, `UseItemSink`, `UseItemContext`, `_MSG_UseItem` entrypoint, and shared helpers.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::unicast::{send_hp_mode, send_item};
use crate::entities::progression::compute_mob_current_score;
use crate::items::ability::{
    get_bonus_item_ability, get_item_ability, get_item_ability_nosanc, get_item_ability_nosanc_soa,
    get_item_ability_soa, get_static_item_ability, get_static_item_ability_soa,
};
use crate::items::stack::{get_item_amount, set_item_amount};
use crate::loaders::language::LangArg;
use crate::packets::send_packets::encode_message_panel;
use crate::packets::use_item_wire::{MSG_USE_ITEM_OPCODE, MsgUseItemWire};
use crate::systems::item_handlers_state::{get_item_pointer, get_item_pointer_mut, push_b, push_i};
use crate::systems::mount::process_adult_mount;
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::use_item_extractions::handle_use_item_extractions_and_specials;
use crate::systems::use_item_gems::handle_use_item_gems_and_mithril;
use crate::systems::use_item_quests_a::QuestItemTables;
use crate::systems::use_item_quests_c::handle_use_item_quests_and_dungeons;
use crate::systems::use_item_refine_b::handle_use_item_potions_and_refine;
use crate::systems::use_item_scrolls_b::handle_use_item_mounts_and_scrolls;
use crate::systems::use_item_soa::UseItemSoA;
use crate::systems::world_event_state::{WorldEventSink, cstr_bytes};
use crate::tables::effects::{EF_SANC, EF_VOLATILE};
use crate::tables::item_tables::SANC_RATE;
use crate::tables::world_tables::MSG_MESSAGE_PANEL_OPCODE;
use crate::tables::{MAX_GRIDX, MAX_GRIDY, MAX_SUMMONLIST, MAX_USER, MESSAGE_LENGTH, USER_PLAY};

/// Host globals/config injected cleanly into Slice 22 handlers (`PotionDelay`, `GUILDBOARD`, `g_pSancRate`, `g_pSancGrade`, clock).
#[derive(Debug, Clone)]
pub struct UseItemConfig {
    pub potion_delay_ms: i32,
    pub guild_board: i32,
    pub local_server: bool,
    pub castle_state: i32,
    pub sanc_rate: [[i32; 12]; 3],
    pub sanc_grade: [[i32; 5]; 2],
    pub free_exp: i32,
    pub current_tick_ms: u32,
    pub wall_unix_secs: i64,
    pub tz_offset_secs: i64,
    pub summon_max_hp: [i32; MAX_SUMMONLIST],
    pub enable_quests: bool,
    pub max_nightmare: i32,
    pub quest_tables: QuestItemTables,
}

impl Default for UseItemConfig {
    fn default() -> Self {
        Self {
            potion_delay_ms: 500,
            guild_board: 77,
            local_server: false,
            castle_state: 0,
            sanc_rate: SANC_RATE,
            sanc_grade: [[1; 5]; 2],
            free_exp: 35,
            current_tick_ms: 100_000,
            wall_unix_secs: 1_700_000_000,
            tz_offset_secs: 0,
            summon_max_hp: [0; MAX_SUMMONLIST],
            enable_quests: true,
            max_nightmare: 3,
            quest_tables: QuestItemTables::default(),
        }
    }
}

/// Host callback boundary for `_MSG_UseItem` (`ItemLog`, `AddCrackError`, `RemoveTrade`, `RebuildGenerator`, `CharLogOut`, Slice 24 hook).
pub trait UseItemSink: WorldEventSink + SessionSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32);
    fn on_add_crack_error(&mut self, conn: usize, val: i32, err_type: i32);
    fn on_remove_trade(&mut self, conn: usize);
    fn on_rebuild_generator(&mut self);
    fn on_char_logout(&mut self, _conn: usize) {}
    fn on_use_item_quests_dungeons(&mut self, conn: usize, vol: i32, amount: i32) -> bool;
    fn on_use_item_gems_mithril(&mut self, conn: usize, vol: i32, amount: i32) -> bool;
    fn on_use_item_extractions_specials(&mut self, conn: usize, vol: i32, amount: i32) -> bool;
}

/// Borrowed session + Slice 22 config/SoA context passed across all `UseItem_*` modules.
pub struct UseItemContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub cfg: &'a UseItemConfig,
    pub use_soa: Option<&'a mut UseItemSoA>,
    pub msg_vec: &'a mut Vec<u8>,
    pub log_buf: &'a mut [u8; 512],
}

#[inline]
pub(crate) fn item_ability(ctx: &UseItemContext<'_, '_, '_>, item: &Item, eff: u8) -> i32 {
    if ctx.sess.world.use_soa {
        get_item_ability_soa(item, eff, ctx.sess.world.item_list)
    } else {
        get_item_ability(item, eff, ctx.sess.world.item_list)
    }
}

#[inline]
pub(crate) fn item_static_ability(ctx: &UseItemContext<'_, '_, '_>, item: &Item, eff: u8) -> i32 {
    if ctx.sess.world.use_soa {
        get_static_item_ability_soa(item, eff, ctx.sess.world.item_list)
    } else {
        get_static_item_ability(item, eff, ctx.sess.world.item_list)
    }
}

#[inline]
pub(crate) fn item_bonus_ability(ctx: &UseItemContext<'_, '_, '_>, item: &Item, eff: u8) -> i32 {
    get_bonus_item_ability(item, eff, ctx.sess.world.item_list)
}

#[inline]
pub(crate) fn item_ability_nosanc(ctx: &UseItemContext<'_, '_, '_>, item: &Item, eff: u8) -> i32 {
    if ctx.sess.world.use_soa {
        get_item_ability_nosanc_soa(item, eff, ctx.sess.world.item_list)
    } else {
        get_item_ability_nosanc(item, eff, ctx.sess.world.item_list)
    }
}

/// Recomputes `mobs[conn].mob.current_score` and keeps SoA state synced (`CMob::GetCurrentScore`).
#[inline]
pub(crate) fn recompute_use_score(ctx: &mut UseItemContext<'_, '_, '_>, conn: usize) {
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

/// Invokes `ProcessAdultMount` with `UseItemConfig::summon_max_hp` bound to `DispatchWorld`.
#[inline]
pub(crate) fn call_adult_mount(ctx: &mut UseItemContext<'_, '_, '_>, sink: &mut dyn UseItemSink, conn: usize) {
    let smax = &ctx.cfg.summon_max_hp;
    let w = &mut *ctx.sess.world;
    let pista4_leaders = [
        w.pista[4].party[0].leader_id as i32,
        w.pista[4].party[1].leader_id as i32,
        w.pista[4].party[2].leader_id as i32,
    ];
    let mut dw = crate::dispatch::DispatchWorld {
        mobs: w.mobs,
        users: w.users,
        ground_items: w.ground_items,
        mob_grid: w.mob_grid,
        item_grid: w.item_grid,
        heights: w.heights,
        soa: if w.use_soa {
            w.broadcast_soa.as_deref_mut()
        } else {
            None
        },
        item_list: w.item_list,
        lang: w.lang,
        guild_names: w.guild_names,
        rejects: w.rejects,
        guild_zones_tax_charge: &w.tax_charge_scratch,
        charged_guild_list: w.charged_guild_list,
        guild_war: w.guild_war,
        guild_ally: w.guild_ally,
        pista4_leaders,
        summon_max_hp: smax,
        npc_gen_resists: &[],
        current_time: w.state.current_time,
        now_secs: w.state.now_secs,
        server_index: w.state.server_index,
        server_group: w.state.server_group,
        br_state: w.state.br_state,
        rvr_state: w.state.rvr_state,
        castle_state: w.state.castle_state,
        g_torre_state: 0,
        current_weather: 0,
        newbie_event_server: w.state.newbie_event_server,
    };
    process_adult_mount(&mut dw, sink, conn, 0);
}

/// Decrements stackable source item by 1 or clears it (`amount > 1 -> amount - 1`, else memset 0).
#[inline]
pub(crate) fn consume_source_item(
    ctx: &mut UseItemContext<'_, '_, '_>,
    conn: usize,
    sour_type: i32,
    sour_pos: i32,
    amount: i32,
) {
    if let Some(it) = get_item_pointer_mut(ctx.sess.world.mobs, ctx.sess.world.users, conn, sour_type, sour_pos) {
        if amount > 1 {
            set_item_amount(it, amount - 1);
        } else {
            *it = Item::empty();
        }
    }
}

#[inline]
pub(crate) fn send_use_item_at(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    place: i32,
    pos: i32,
) {
    if let Some(copy) = get_item_pointer(ctx.sess.world.mobs, ctx.sess.world.users, conn, place, pos).copied() {
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, place, pos, &copy));
    }
}

#[inline]
pub(crate) fn send_use_raw_msg(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    msg_bytes: &[u8],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() || !ctx.sess.world.users[conn].sock_active {
        return;
    }
    let pkt = encode_message_panel(
        MSG_MESSAGE_PANEL_OPCODE,
        0,
        ctx.sess.world.state.current_time,
        msg_bytes,
    );
    if !sink.send_message(conn, &pkt, false) {
        sink.on_close_user(conn);
    }
}

#[inline]
pub(crate) fn send_use_lang(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    lang_id: i32,
) {
    let mut stack = [0u8; MESSAGE_LENGTH];
    let bytes = ctx.sess.world.lang.get_raw(lang_id).unwrap_or(b"");
    let n = bytes.len().min(MESSAGE_LENGTH - 1);
    stack[..n].copy_from_slice(&bytes[..n]);
    send_use_raw_msg(ctx, sink, conn, &stack[..n]);
}

#[inline]
pub(crate) fn send_use_fmt(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    lang_id: i32,
    args: &[LangArg<'_>],
) {
    ctx.sess.world.lang.format_into(lang_id, args, ctx.msg_vec);
    let n = ctx.msg_vec.len().min(MESSAGE_LENGTH - 1);
    let mut stack = [0u8; MESSAGE_LENGTH];
    stack[..n].copy_from_slice(&ctx.msg_vec[..n]);
    send_use_raw_msg(ctx, sink, conn, &stack[..n]);
}

#[inline]
pub(crate) fn emit_item_log_player(
    ctx: &mut UseItemContext<'_, '_, '_>,
    sink: &mut dyn UseItemSink,
    conn: usize,
    len: usize,
) {
    let acc = ctx.sess.world.users[conn].account_name;
    let ip = ctx.sess.world.users[conn].ip;
    sink.on_item_log(
        &String::from_utf8_lossy(&ctx.log_buf[..len]),
        &String::from_utf8_lossy(cstr_bytes(&acc)),
        ip,
    );
}

#[inline]
pub(crate) fn emit_item_log_sys(sink: &mut dyn UseItemSink, buf: &[u8], len: usize) {
    sink.on_item_log(&String::from_utf8_lossy(&buf[..len]), "-system", 0);
}

/// Finds or initializes an effect slot on `dest` for `+0 -> +1` refining (`EF_SANC = 43` or tint `116..=125`).
#[inline]
pub(crate) fn ensure_refine_slot(dest: &mut Item) -> bool {
    for ef in &mut dest.effects {
        if ef.effect == 0 || ef.effect == EF_SANC || (116..=125).contains(&ef.effect) {
            ef.effect = EF_SANC;
            ef.value = 0;
            return true;
        }
    }
    false
}

/// Dispatches `_MSG_UseItem` (`36B`, opcode `0x0373`) cleanly with bounds-checked `SourPos` (`_MSG_UseItem.cpp`).
#[inline(never)]
pub fn exec_msg_use_item(ctx: &mut UseItemContext<'_, '_, '_>, sink: &mut dyn UseItemSink, conn: usize, raw: &[u8]) {
    ctx.sess.world.state.now_secs = ctx.cfg.wall_unix_secs;
    ctx.sess.world.state.castle_state = ctx.cfg.castle_state;
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() || conn >= ctx.sess.world.mobs.len() {
        return;
    }
    let Some(pkt) = MsgUseItemWire::decode(raw) else {
        return;
    };
    if ctx.sess.world.users[conn].mode != USER_PLAY {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        return;
    }
    let opp = ctx.sess.session.ext[conn].trade_opponent_id;
    if opp != 0 {
        sink.on_remove_trade(opp as usize);
        if (opp as usize) < ctx.sess.session.ext.len() {
            ctx.sess.session.ext[opp as usize].trade_opponent_id = 0;
        }
        sink.on_remove_trade(conn);
        ctx.sess.session.ext[conn].trade_opponent_id = 0;
        return;
    }
    if ctx.sess.world.users[conn].trade_mode != 0 {
        sink.on_remove_trade(conn);
        return;
    }
    if ctx.sess.world.mobs[conn].mob.current_score.hp == 0 {
        ctx.sess.world.with_dispatch(|w| send_hp_mode(w, sink, conn));
        sink.on_add_crack_error(conn, 1, 15);
        send_use_item_at(ctx, sink, conn, pkt.sour_type, pkt.sour_pos);
        return;
    }
    if usize::from(pkt.grid_x) >= MAX_GRIDX || usize::from(pkt.grid_y) >= MAX_GRIDY {
        sink.on_crack_log(conn, " Drop grid, out of range");
        return;
    }
    let Some(before) = get_item_pointer(
        ctx.sess.world.mobs,
        ctx.sess.world.users,
        conn,
        pkt.sour_type,
        pkt.sour_pos,
    )
    .copied() else {
        let mut lp = 0usize;
        let lb = &mut *ctx.log_buf;
        push_b(lb, &mut lp, b"err,use item fail source ");
        push_i(lb, &mut lp, pkt.sour_type);
        push_b(lb, &mut lp, b" ");
        push_i(lb, &mut lp, pkt.sour_pos);
        emit_item_log_sys(sink, lb, lp);
        return;
    };

    let vol = item_ability(ctx, &before, EF_VOLATILE);
    let amount = get_item_amount(&before);

    let handled = handle_use_item_potions_and_refine(ctx, sink, conn, &pkt, vol, amount)
        || handle_use_item_mounts_and_scrolls(ctx, sink, conn, &pkt, vol, amount)
        || (ctx.cfg.enable_quests && handle_use_item_quests_and_dungeons(ctx, sink, conn, &pkt, vol, amount))
        || sink.on_use_item_quests_dungeons(conn, vol, amount)
        || handle_use_item_gems_and_mithril(ctx, sink, conn, &pkt, vol, amount)
        || sink.on_use_item_gems_mithril(conn, vol, amount)
        || handle_use_item_extractions_and_specials(ctx, sink, conn, &pkt, vol, amount)
        || sink.on_use_item_extractions_specials(conn, vol, amount);
    let _ = handled;

    if ctx.sess.world.users[conn].mode == USER_PLAY
        && get_item_pointer(
            ctx.sess.world.mobs,
            ctx.sess.world.users,
            conn,
            pkt.sour_type,
            pkt.sour_pos,
        )
        .is_some_and(|cur| *cur == before)
    {
        ctx.sess
            .world
            .rejects
            .record_motivo(MSG_USE_ITEM_OPCODE as u16, "sem_efeito");
        ctx.sess
            .world
            .with_dispatch(|w| send_item(w, sink, conn, pkt.sour_type, pkt.sour_pos, &before));
    }
}
