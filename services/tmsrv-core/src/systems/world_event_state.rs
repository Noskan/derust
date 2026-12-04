//! State, calendar input, SoA active-NPC index, and boundary sink for Slice 10 (`WorldEventSystem.cpp`).

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::broadcast::send_notice;
use crate::dispatch::{BroadcastSoA, DispatchSink, DispatchWorld};
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::metrics::rejects::TmRejects;
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_event_tables::{DEFAULT_GUILD_ZONES, GuildZoneFull};
use crate::tables::{MAX_GUILDZONE, MAX_MOB, MAX_SERVER, MAX_USER, MOB_EMPTY};
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

/// Wall-clock calendar fields inspected by `guild_process` (`struct tm`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WorldEventTime {
    pub mday: i32,
    pub wday: i32,
    pub hour: i32,
    pub min: i32,
}

/// Boundary callbacks invoked by Slice 10 world-event systems (`WorldEventSystem.cpp`).
pub trait WorldEventSink: DispatchSink {
    fn on_do_great_teleport(&mut self, mob: usize, x: i32, y: i32);
    fn on_generate_mob(&mut self, gen_idx: i32, pos_x: i32, pos_y: i32);
    fn on_create_mob(&mut self, name: &[u8], pos_x: i32, pos_y: i32, dir: &[u8], kind: i32);
    fn on_update_world_item(
        &mut self,
        ground_items: &mut [GroundItem],
        gate: usize,
        state: i32,
        out_height: &mut i32,
    ) -> i32;
    fn on_create_ground_item(&mut self, x: i32, y: i32, item: &Item, rotate: i32, create: i32) -> i32;
    fn on_db_send_packet(&mut self, pkt: &[u8]);
    fn on_user_log(&mut self, msg: &str, tag: &str, ip: u32);
    fn on_user_log_bytes(&mut self, msg: &[u8], tag: &str, ip: u32) {
        let lossy = String::from_utf8_lossy(msg);
        self.on_user_log(&lossy, tag, ip);
    }
    fn on_process_client_message(&mut self, conn: usize, msg: &[u8], is_server: i32);
    fn on_write_challanger(&mut self);
    fn on_write_guild(&mut self);
    fn on_initialize_guild_names(&mut self, guild_names: &mut GuildNameTable);
    fn on_war_tower_guild_process(&mut self, time: WorldEventTime);
}

/// Dense active-NPC worklist accelerating `FinishCastleWar`, `DeleteColoseum`, `DeleteMobMapa`, and `GuildProcess`.
#[derive(Debug, Clone, Default)]
pub struct WorldEventSoA {
    pub active_npcs: Vec<u16>,
}

impl WorldEventSoA {
    /// Allocates capacity for active non-empty NPC indices (`MAX_USER..MAX_MOB`).
    #[must_use]
    pub fn with_capacity(cap: usize) -> Self {
        Self {
            active_npcs: Vec::with_capacity(cap),
        }
    }

    /// Rebuilds contiguous `active_npcs` list by scanning `mobs[MAX_USER..]` once.
    pub fn sync_from_mobs(&mut self, mobs: &[ServerMob]) {
        self.active_npcs.clear();
        for (idx, m) in mobs.iter().enumerate().skip(MAX_USER) {
            if m.mode != MOB_EMPTY {
                self.active_npcs.push(idx as u16);
            }
        }
    }

    /// Removes `mob` from `active_npcs` preserving ascending order (`WorldEventSystem.cpp`).
    #[inline]
    pub fn mark_deleted(&mut self, mob: usize) {
        if let Some(pos) = self.active_npcs.iter().position(|&id| usize::from(id) == mob) {
            self.active_npcs.remove(pos);
        }
    }
}

/// Mutable global event, duel ranking, guild war, castle, Battle Royale, and Colosseum state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldEventState {
    pub guild_zones: [GuildZoneFull; MAX_GUILDZONE],
    pub challanger_money: [i32; 6],
    pub tax_changed: [i32; MAX_GUILDZONE],
    pub live_tower: [i32; 3],
    pub valid_guild: i32,
    pub server_index: i32,
    pub server_group: i32,
    pub num_server_in_group: i32,
    pub newbie_event_server: i32,
    pub castle_server: i32,
    pub castle_state: i32,
    pub br_item: i32,
    pub br_hour: i32,
    pub br_state: i32,
    pub br_mod: i32,
    pub br_grid: i32,
    pub guild_day: i32,
    pub guild_hour: i32,
    pub newbie_hour: i32,
    pub num_guild_battle: i32,
    pub colo_state: i32,
    pub colo_150_limit: i32,
    pub potion_ready: i32,
    pub week_mode: i32,
    pub force_week_mode: i32,
    pub guild_name_initialized: i32,
    pub test_server: i32,
    pub local_server: i32,
    pub rvr_on: bool,
    pub rvr_hour: i32,
    pub rvr_state: i32,
    pub rvr_blue_point: i32,
    pub rvr_red_point: i32,
    pub free_exp: i32,
    pub ranking_progress: i32,
    pub ranking1: i32,
    pub ranking2: i32,
    pub l_title1: i32,
    pub l_title2: i32,
    pub ranking_time: i32,
    pub n_ranking1: [u8; 32],
    pub n_ranking2: [u8; 32],
    pub n_title1: [u8; 32],
    pub n_title2: [u8; 32],
    pub water_clear1: [[i32; 10]; 3],
    pub party_pesa: [i32; 3],
    pub carta_time: i32,
    pub carta_sala: i32,
    pub current_time: u32,
    pub now_secs: i64,
}

impl Default for WorldEventState {
    fn default() -> Self {
        Self {
            guild_zones: DEFAULT_GUILD_ZONES,
            challanger_money: [0; 6],
            tax_changed: [0; MAX_GUILDZONE],
            live_tower: [1; 3],
            valid_guild: MAX_GUILDZONE as i32,
            server_index: 0,
            server_group: 0,
            num_server_in_group: 2,
            newbie_event_server: 0,
            castle_server: 0,
            castle_state: 0,
            br_item: 0,
            br_hour: 19,
            br_state: 0,
            br_mod: 0,
            br_grid: 0,
            guild_day: 0,
            guild_hour: 20,
            newbie_hour: 20,
            num_guild_battle: 26,
            colo_state: 8,
            colo_150_limit: 0,
            potion_ready: 0,
            week_mode: 4,
            force_week_mode: -1,
            guild_name_initialized: 0,
            test_server: 0,
            local_server: 0,
            rvr_on: false,
            rvr_hour: 22,
            rvr_state: 0,
            rvr_blue_point: 0,
            rvr_red_point: 0,
            free_exp: 35,
            ranking_progress: 0,
            ranking1: 0,
            ranking2: 0,
            l_title1: 0,
            l_title2: 0,
            ranking_time: 0,
            n_ranking1: [0; 32],
            n_ranking2: [0; 32],
            n_title1: [0; 32],
            n_title2: [0; 32],
            water_clear1: [[0; 10]; 3],
            party_pesa: [0; 3],
            carta_time: 0,
            carta_sala: 0,
            current_time: 123_456,
            now_secs: 0,
        }
    }
}

/// Mutable borrowed world context passed to Slice 10 `world_*` systems.
pub struct WorldEventContext<'a> {
    pub mobs: &'a mut [ServerMob],
    pub users: &'a mut [UserSessionView],
    pub ground_items: &'a mut [GroundItem],
    pub mob_grid: &'a mut MobGrid,
    pub item_grid: &'a mut ItemGrid,
    pub heights: &'a HeightMap,
    pub item_list: &'a crate::tables::item_list::ItemList,
    pub lang: &'a LanguageTable,
    pub guild_names: &'a mut GuildNameTable,
    pub rejects: &'a mut TmRejects,
    pub guild_info: &'a mut [GuildInfo],
    pub guild_war: &'a mut [u16],
    pub guild_ally: &'a mut [u16],
    pub pista: &'a mut [PistaRoom; 7],
    pub charged_guild_list: &'a [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub tax_charge_scratch: [(i32, i32, i32); MAX_GUILDZONE],
    pub state: &'a mut WorldEventState,
    pub broadcast_soa: Option<&'a mut BroadcastSoA>,
    pub event_soa: Option<&'a mut WorldEventSoA>,
    pub rng: &'a mut W2Rng,
    pub use_soa: bool,
}

impl WorldEventContext<'_> {
    /// Builds a [`DispatchWorld`] view over the borrowed slices (with synced guild tax table).
    #[inline]
    pub fn refresh_tax_charge_scratch(&mut self) {
        for (i, z) in self.state.guild_zones.iter().enumerate() {
            self.tax_charge_scratch[i] = (z.tax, z.charge_guild, z.charge_clan);
        }
    }

    pub fn with_dispatch<R>(&mut self, f: impl FnOnce(&mut DispatchWorld<'_>) -> R) -> R {
        self.refresh_tax_charge_scratch();
        let pista4_leaders = [
            self.pista[4].party[0].leader_id as i32,
            self.pista[4].party[1].leader_id as i32,
            self.pista[4].party[2].leader_id as i32,
        ];
        let mut world = DispatchWorld {
            mobs: self.mobs,
            users: self.users,
            ground_items: self.ground_items,
            mob_grid: self.mob_grid,
            item_grid: self.item_grid,
            heights: self.heights,
            soa: if self.use_soa {
                self.broadcast_soa.as_deref_mut()
            } else {
                None
            },
            item_list: self.item_list,
            lang: self.lang,
            guild_names: self.guild_names,
            rejects: self.rejects,
            guild_zones_tax_charge: &self.tax_charge_scratch,
            charged_guild_list: self.charged_guild_list,
            guild_war: self.guild_war,
            guild_ally: self.guild_ally,
            pista4_leaders,
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: self.state.current_time,
            now_secs: self.state.now_secs,
            server_index: self.state.server_index,
            server_group: self.state.server_group,
            br_state: self.state.br_state,
            rvr_state: self.state.rvr_state,
            castle_state: self.state.castle_state,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: self.state.newbie_event_server,
        };
        f(&mut world)
    }

    /// Safely clears an NPC slot on both world arrays and `event_soa` after invoking `sink.on_delete_mob`.
    pub fn delete_npc(&mut self, sink: &mut dyn WorldEventSink, mob: usize, reason: i32) {
        sink.on_delete_mob(mob, reason);
        if mob >= MAX_USER && mob < MAX_MOB.min(self.mobs.len()) {
            let (tx, ty) = (self.mobs[mob].target_x, self.mobs[mob].target_y);
            if self.mob_grid.get(tx, ty) == mob as u16 {
                self.mob_grid.set(tx, ty, 0);
            }
            self.mobs[mob].mode = MOB_EMPTY;
            if let Some(soa) = self.event_soa.as_deref_mut() {
                soa.mark_deleted(mob);
            }
        }
    }
}

/// Copies up to `dst.len() - 1` ASCII/raw C bytes from `src` and zero-terminates the remainder.
#[inline]
pub(crate) fn copy_cstr_truncate(dst: &mut [u8], src: &[u8]) {
    dst.fill(0);
    let end = src
        .iter()
        .position(|&b| b == 0)
        .unwrap_or(src.len())
        .min(dst.len().saturating_sub(1));
    dst[..end].copy_from_slice(&src[..end]);
}

/// Reads NUL-terminated bytes as slice for Safe Rust formatting (`LanguageTable::format`).
#[inline]
pub(crate) fn cstr_bytes(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    &bytes[..end]
}

/// Resolves guild name into a 32-byte fixed buffer (`Basedef.cpp::BASE_GetGuildName`).
#[inline]
pub(crate) fn guild_name_bytes(tbl: &GuildNameTable, server_group: i32, guild: i32) -> [u8; 32] {
    let mut buf = [0u8; 32];
    if guild >= 0 {
        tbl.get_guild_name_into(server_group, guild as u16, &mut buf);
    }
    buf
}

/// Logs `"not <msg>"` cleanly preserving raw CP949 bytes then broadcasts panel notice (`SendFunc.cpp::SendNotice`).
#[inline]
pub(crate) fn send_notice_logged(ctx: &mut WorldEventContext<'_>, sink: &mut dyn WorldEventSink, msg: &[u8]) {
    let raw = cstr_bytes(msg);
    let mut line = [0u8; 516];
    line[..4].copy_from_slice(b"not ");
    let n = raw.len().min(line.len() - 4);
    line[4..4 + n].copy_from_slice(&raw[..n]);
    sink.on_user_log_bytes(&line[..4 + n], "-system", 0);
    ctx.with_dispatch(|w| send_notice(w, sink, msg));
}

/// Visits every `USER_PLAY` user index in ascending order with zero heap allocations.
#[inline]
pub(crate) fn for_each_play_user(ctx: &WorldEventContext<'_>, mut f: impl FnMut(usize)) {
    if ctx.use_soa
        && let Some(soa) = ctx.broadcast_soa.as_deref()
    {
        for &raw in &soa.active_play_ids {
            f(usize::from(raw));
        }
        return;
    }
    let n = MAX_USER.min(ctx.users.len()).min(ctx.mobs.len());
    for (i, user) in ctx.users.iter().enumerate().take(n) {
        if user.mode == crate::tables::USER_PLAY {
            f(i);
        }
    }
}

/// Visits every `USER_PLAY` user index mutably in ascending order with zero heap allocations.
#[inline]
pub(crate) fn for_each_play_user_mut(
    ctx: &mut WorldEventContext<'_>,
    mut f: impl FnMut(&mut WorldEventContext<'_>, usize),
) {
    if ctx.use_soa
        && let Some(n) = ctx.broadcast_soa.as_deref().map(|s| s.active_play_ids.len())
    {
        for idx in 0..n {
            if let Some(id) = ctx
                .broadcast_soa
                .as_deref()
                .and_then(|s| s.active_play_ids.get(idx).copied())
            {
                f(ctx, usize::from(id));
            }
        }
        return;
    }
    let n = MAX_USER.min(ctx.users.len()).min(ctx.mobs.len());
    for i in 0..n {
        if ctx.users[i].mode == crate::tables::USER_PLAY {
            f(ctx, i);
        }
    }
}
