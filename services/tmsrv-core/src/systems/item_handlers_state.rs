//! Runtime state, `MobMercSoA`, `get_item_pointer`, and sink boundary for Slice 15 item handlers.

use dbsrv_core::protocol::types::Item;

use crate::dispatch::DispatchWorld;
use crate::dispatch::unicast::send_client_message;
use crate::entities::{ServerMob, UserSessionView};
use crate::loaders::language::LangArg;
use crate::loaders::runtime_files::MobMercEntry;
use crate::systems::item_spawn_soa::{GroundItemSoA, ItemSpawnContext, ItemSpawnSink, ItemSpawnState};
use crate::systems::session_state::{SessionContext, SessionSink};
use crate::systems::world_event_state::cstr_bytes;
use crate::tables::item_spawn_tables::LevelItemTable;
use crate::tables::{MAX_GUILDZONE, MAX_MOB_MERC, MAX_USER};

/// Effect constants and `Language.h` IDs used by Slice 15 handlers.
pub const EF_HWORDCOIN: u8 = 36;
pub const EF_LWORDCOIN: u8 = 37;
pub const EF_DONATE: u8 = 91;

pub const NN_GET_SKILL_POINT: i32 = 1;
pub const NN_CANT_DEPOSIT_THAT_MUCH: i32 = 44;
pub const NN_CANT_WITHDRAW_THAT_MUCH: i32 = 45;
pub const NN_YOUVE_DONE_IT_ALREADY: i32 = 71;
pub const NN_CANT_DROP_HERE: i32 = 72;
pub const NN_GUILD_MEDAL_CANT_BE_DROPED: i32 = 73;
pub const NN_NO_KEY: i32 = 79;
pub const NN_ONLY_MERCHANT_SELLS: i32 = 112;
pub const NN_NOT_ENOUGH_MONEY: i32 = 113;
pub const NN_NEED_GUILD_LEVEL: i32 = 114;
pub const NN_ONLY_MERCHANT_BUY_YOURS: i32 = 116;
pub const NN_CANT_SELL_POTION: i32 = 167;
pub const NN_CANT_WHEN_AUTO_TRADE: i32 = 170;
pub const SSD_S_GET_S: i32 = 198;
pub const NN_CANT_GET_MORE_THAN_2G: i32 = 273;
pub const DN_NEED_DONATE: i32 = 521;
pub const NN_NOSTOCK: i32 = 527;

pub const MAX_COIN_CAP: i64 = 2_000_000_000;
pub const EXP_IMPOSTO_CAP_ZONE: i64 = 200_000_000_000;
pub const EXP_IMPOSTO_CAP_SELL_MAIN: i64 = 20_000_000_000_000;

/// Host callback boundary extending `SessionSink + ItemSpawnSink` for Slice 15 item handlers.
pub trait ItemHandlerSink: SessionSink + ItemSpawnSink {
    fn on_item_log(&mut self, msg: &str, tag: &str, ip: u32);
    fn on_tm_reject(&mut self, reason: &str);
    fn on_open_castle_gate(&mut self, conn: usize, gate_id: usize, raw: &[u8]) -> bool;
    fn on_item_delete_mob(&mut self, mob: usize, reason: i32);
}

/// Static/mutable server config flags consumed by `handlers/items/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemHandlerConfig {
    pub is_drop_item: i32,
    pub guild_counter: i32,
    pub potion_count: i32,
    pub free_exp: i32,
}

impl Default for ItemHandlerConfig {
    fn default() -> Self {
        Self {
            is_drop_item: 1,
            guild_counter: 2048,
            potion_count: 10,
            free_exp: 35,
        }
    }
}

/// Cache-dense `512 B` `GenerateIndex` column for 8-lane chunked special mercenary lookup (`_MSG_Buy.cpp`).
#[derive(Debug, Clone)]
pub struct MobMercSoA {
    pub generate_index: Box<[i32; MAX_MOB_MERC]>,
}

impl Default for MobMercSoA {
    fn default() -> Self {
        Self::new()
    }
}

impl MobMercSoA {
    /// Allocates zero-initialized `generate_index` table (`512` bytes).
    #[must_use]
    pub fn new() -> Self {
        Self {
            generate_index: Box::new([-1i32; MAX_MOB_MERC]),
        }
    }

    /// Rebuilds the `512 B` column from `mob_merc[0..MAX_MOB_MERC]`.
    pub fn rebuild(&mut self, mob_merc: &[MobMercEntry]) {
        self.generate_index.fill(-1);
        for (dst, entry) in self.generate_index.iter_mut().zip(mob_merc.iter()) {
            *dst = entry.generate_index;
        }
    }

    /// 8-lane chunked scan locating the first mercenary index whose `generate_index == target_gen`.
    #[must_use]
    #[inline]
    pub fn find_by_generate_index_soa(&self, target_gen: i32, len: usize) -> Option<usize> {
        let cap = len.min(MAX_MOB_MERC);
        let (chunks, rem) = self.generate_index[..cap].as_chunks::<8>();
        for (ci, chunk) in chunks.iter().enumerate() {
            let mut any = 0u8;
            for &g in chunk {
                any |= u8::from(g == target_gen);
            }
            if any != 0 {
                let base = ci * 8;
                for (k, &g) in chunk.iter().enumerate() {
                    if g == target_gen {
                        return Some(base + k);
                    }
                }
            }
        }
        let base = chunks.len() * 8;
        rem.iter()
            .enumerate()
            .find_map(|(k, &g)| (g == target_gen).then_some(base + k))
    }
}

/// Persistent Slice 15 runtime state with reusable zero-alloc log scratch buffers.
#[derive(Debug, Clone)]
pub struct ItemHandlerRuntimeState {
    pub cfg: ItemHandlerConfig,
    pub item_spawn: ItemSpawnState,
    pub log_buf: Box<[u8; 256]>,
    pub item_code_buf: Box<[u8; 256]>,
}

impl Default for ItemHandlerRuntimeState {
    fn default() -> Self {
        Self {
            cfg: ItemHandlerConfig::default(),
            item_spawn: ItemSpawnState::default(),
            log_buf: Box::new([0u8; 256]),
            item_code_buf: Box::new([0u8; 256]),
        }
    }
}

/// Combined mutable world/session/item context for Slice 15 item handlers.
pub struct ItemHandlerContext<'a, 'b, 'c> {
    pub sess: &'a mut SessionContext<'b, 'c>,
    pub mob_merc: &'a mut [MobMercEntry],
    pub level_items: &'a LevelItemTable,
    pub guild_imposto_id: &'a [usize; MAX_GUILDZONE],
    pub state: &'a mut ItemHandlerRuntimeState,
    pub item_soa: Option<&'a mut GroundItemSoA>,
    pub merc_soa: Option<&'a MobMercSoA>,
}

impl ItemHandlerContext<'_, '_, '_> {
    /// Synchronizes `GroundItemSoA` bitmasks after in-place modification of `ground_items[slot]`.
    #[inline]
    pub(crate) fn sync_ground_slot(&mut self, slot: usize) {
        if self.sess.world.use_soa
            && let Some(soa) = self.item_soa.as_deref_mut()
            && let Some(g) = self.sess.world.ground_items.get(slot)
        {
            soa.sync_slot(slot, g);
        }
    }

    /// Borrows an [`ItemSpawnContext`] cleanly to run real `item_spawn` routines.
    #[inline]
    pub(crate) fn with_item_spawn<R>(&mut self, f: impl FnOnce(&mut ItemSpawnContext<'_, '_>) -> R) -> R {
        let level_items = self.level_items;
        let state = &mut self.state.item_spawn;
        let item_soa = self.item_soa.as_deref_mut();
        let we = &mut *self.sess.world;
        we.refresh_tax_charge_scratch();
        let pista4_leaders = [
            we.pista[4].party[0].leader_id as i32,
            we.pista[4].party[1].leader_id as i32,
            we.pista[4].party[2].leader_id as i32,
        ];
        let use_soa = we.use_soa;
        let mut world = DispatchWorld {
            mobs: we.mobs,
            users: we.users,
            ground_items: we.ground_items,
            mob_grid: we.mob_grid,
            item_grid: we.item_grid,
            heights: we.heights,
            soa: if use_soa { we.broadcast_soa.as_deref_mut() } else { None },
            item_list: we.item_list,
            lang: we.lang,
            guild_names: we.guild_names,
            rejects: we.rejects,
            guild_zones_tax_charge: &we.tax_charge_scratch,
            charged_guild_list: we.charged_guild_list,
            guild_war: we.guild_war,
            guild_ally: we.guild_ally,
            pista4_leaders,
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: we.state.current_time,
            now_secs: 0,
            server_index: we.state.server_index,
            server_group: we.state.server_group,
            br_state: we.state.br_state,
            rvr_state: we.state.rvr_state,
            castle_state: we.state.castle_state,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: we.state.newbie_event_server,
        };
        let mut ictx = ItemSpawnContext {
            world: &mut world,
            level_items,
            state,
            item_soa,
            rng: we.rng,
            use_soa,
        };
        f(&mut ictx)
    }
}

/// Bounds-checked `BaseItem.cpp::GetItemPointer` equivalent returning shared reference.
#[must_use]
#[inline]
pub fn get_item_pointer<'a>(
    mobs: &'a [ServerMob],
    users: &'a [UserSessionView],
    conn: usize,
    place: i32,
    pos: i32,
) -> Option<&'a Item> {
    if pos < 0 {
        return None;
    }
    let idx = pos as usize;
    match place {
        crate::tables::ITEM_PLACE_EQUIP => mobs.get(conn)?.mob.equip.get(idx),
        crate::tables::spawn_tables::ITEM_PLACE_CARRY => mobs.get(conn)?.mob.carry.get(idx),
        crate::tables::item_spawn_tables::ITEM_PLACE_CARGO => users.get(conn)?.cargo.get(idx),
        _ => None,
    }
}

/// Bounds-checked mutable `GetItemPointer` equivalent.
#[must_use]
#[inline]
pub fn get_item_pointer_mut<'a>(
    mobs: &'a mut [ServerMob],
    users: &'a mut [UserSessionView],
    conn: usize,
    place: i32,
    pos: i32,
) -> Option<&'a mut Item> {
    if pos < 0 {
        return None;
    }
    let idx = pos as usize;
    match place {
        crate::tables::ITEM_PLACE_EQUIP => mobs.get_mut(conn).and_then(|m| m.mob.equip.get_mut(idx)),
        crate::tables::spawn_tables::ITEM_PLACE_CARRY => mobs.get_mut(conn).and_then(|m| m.mob.carry.get_mut(idx)),
        crate::tables::item_spawn_tables::ITEM_PLACE_CARGO => users.get_mut(conn).and_then(|u| u.cargo.get_mut(idx)),
        _ => None,
    }
}

#[inline]
pub(crate) fn send_lang_msg(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    msg_id: i32,
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    if let Some(raw) = ctx.sess.world.lang.get_raw(msg_id) {
        let mut buf = [0u8; 128];
        let n = raw.len().min(buf.len());
        buf[..n].copy_from_slice(&raw[..n]);
        ctx.sess
            .world
            .with_dispatch(|w| send_client_message(w, sink, conn, &buf[..n]));
    }
}

#[inline]
pub(crate) fn send_lang_fmt(
    ctx: &mut ItemHandlerContext<'_, '_, '_>,
    sink: &mut dyn ItemHandlerSink,
    conn: usize,
    msg_id: i32,
    args: &[LangArg<'_>],
) {
    if conn == 0 || conn >= MAX_USER || conn >= ctx.sess.world.users.len() {
        return;
    }
    let txt = ctx.sess.world.lang.format(msg_id, args);
    ctx.sess
        .world
        .with_dispatch(|w| send_client_message(w, sink, conn, &txt));
}

#[inline]
pub(crate) fn push_b(buf: &mut [u8], pos: &mut usize, src: &[u8]) {
    let n = src.len().min(buf.len().saturating_sub(*pos));
    buf[*pos..*pos + n].copy_from_slice(&src[..n]);
    *pos += n;
}

#[inline]
pub(crate) fn push_i(buf: &mut [u8], pos: &mut usize, v: i32) {
    if v < 0 {
        push_b(buf, pos, b"-");
    }
    let (mut u, mut tmp, mut i) = (v.unsigned_abs(), [0u8; 10], 10usize);
    loop {
        i -= 1;
        tmp[i] = b'0' + (u % 10) as u8;
        u /= 10;
        if u == 0 {
            break;
        }
    }
    push_b(buf, pos, &tmp[i..]);
}

#[cold]
fn emit_lossy_user(sink: &mut dyn ItemHandlerSink, msg: &[u8], tag: &[u8], ip: u32, is_item_log: bool) {
    let m = String::from_utf8_lossy(msg);
    let t = String::from_utf8_lossy(tag);
    if is_item_log {
        sink.on_item_log(&m, &t, ip);
    } else {
        ItemSpawnSink::on_user_log(sink, &m, &t, ip);
    }
}

#[inline]
pub(crate) fn emit_buf_log(
    buf: &[u8],
    len: usize,
    tag_raw: &[u8],
    ip: u32,
    is_item_log: bool,
    sink: &mut dyn ItemHandlerSink,
) {
    let msg_b = &buf[..len];
    let tag_b = cstr_bytes(tag_raw);
    match (core::str::from_utf8(msg_b), core::str::from_utf8(tag_b)) {
        (Ok(ms), Ok(ts)) => {
            if is_item_log {
                sink.on_item_log(ms, ts, ip);
            } else {
                ItemSpawnSink::on_user_log(sink, ms, ts, ip);
            }
        }
        _ => emit_lossy_user(sink, msg_b, tag_b, ip, is_item_log),
    }
}

/// Formats `item` using `write_item_code_buf` into `state.item_code_buf` without heap allocation.
#[inline]
pub(crate) fn format_item_code_len(ctx: &mut ItemHandlerContext<'_, '_, '_>, item: &Item) -> usize {
    let list = ctx.sess.world.item_list;
    let buf = &mut *ctx.state.item_code_buf;
    buf.fill(0);
    crate::items::visual::write_item_code_buf(item, list, buf);
    cstr_bytes(buf).len()
}
