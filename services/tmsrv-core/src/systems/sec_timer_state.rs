//! Shared tick state, `SecTimerSoA` active worklists, and OS boundary sink for Slice 11.

use dbsrv_core::protocol::types::Item;

use crate::entities::{ServerMob, UserSessionView};
use crate::loaders::npc_gen::NpcGenEntry;
use crate::loaders::runtime_files::MobMercEntry;
use crate::loaders::world_tables::InitItemEntry;
use crate::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventTime};
use crate::tables::mob_killed_tables::PISTA_RUNE;
use crate::tables::{MAX_GUILDZONE, MAX_MOB_MERC, MAX_USER, USER_PLAY};

/// Calendar + epoch timestamp input (`struct tm` + `W2Time()`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SecTimerTime {
    pub year: i32,
    pub month: i32,
    pub mday: i32,
    pub wday: i32,
    pub hour: i32,
    pub min: i32,
    pub sec: i32,
    pub epoch_secs: i64,
}

impl SecTimerTime {
    /// Converts into Slice 10 calendar time for `guild_process`.
    #[must_use]
    #[inline]
    pub const fn as_world_event_time(self) -> WorldEventTime {
        WorldEventTime {
            mday: self.mday,
            wday: self.wday,
            hour: self.hour,
            min: self.min,
        }
    }
}

/// Boundary callbacks extending [`WorldEventSink`] for 1-second and 1-minute tick tasks.
pub trait SecTimerSink: WorldEventSink {
    fn on_send_billing2(&mut self, hostlong: i32, auth_len: i32) -> i32;
    fn on_connect_bill_server(&mut self, addr: &str, port: i32, local_ip: u32, channel: i32) -> i32;
    fn on_loop_quit(&mut self, code: i32);
    fn on_loop_set_timer(&mut self, timer_id: i32, interval_ms: u32);
    fn on_read_macblock(&mut self);
    fn on_char_logout(&mut self, users: &mut [UserSessionView], conn: usize);
    fn on_save_user(&mut self, conn: usize, export: i32);
    fn on_remove_trade(&mut self, users: &mut [UserSessionView], conn: usize);
    fn on_flush_socket(&mut self, users: &mut [UserSessionView], conn: usize) -> bool;
    fn on_flush_db_socket(&mut self);
    fn on_start_log(&mut self, last_day: &mut i32);
    fn on_start_chat_log(&mut self, last_day: &mut i32);
    fn on_start_item_log(&mut self, last_day: &mut i32);
    fn on_put_item(&mut self, conn: usize, item: &Item, b_stack: bool) -> bool;
    fn on_set_item_bonus(&mut self, item: &mut Item, lv: i32, a: i32, b: i32);
    fn on_process_decay_item(&mut self);
    fn on_castle_zakum_sec_timer(&mut self);
    fn on_castle_zakum_min_timer(&mut self);
    fn on_regen_mob(&mut self, conn: usize);
    fn on_process_affect(&mut self, conn: usize);
    fn on_npc_movement_tick(&mut self, initial: i32);
    fn on_mob_combat_tick(&mut self, sec4: i32, sec16: i32);
    fn on_save_guild_imposto(&mut self, mob: &ServerMob, normalized_name: &[u8]) -> bool;
    fn on_tick_count(&mut self) -> u32;
}

/// Dense active worklists accelerating `ProcessSecTimer`, `ProcessMinTimer`, and `ProcessRuneQuestPortals`.
#[derive(Debug, Clone, Default)]
pub struct SecTimerSoA {
    pub active_user_ids: Vec<u16>,
    pub active_merc_ids: Vec<usize>,
    pub active_gen_ids: Vec<usize>,
}

impl SecTimerSoA {
    /// Pre-allocates dense active worklists with reasonable server capacities.
    #[must_use]
    pub fn with_capacity(user_cap: usize, gen_cap: usize) -> Self {
        Self {
            active_user_ids: Vec::with_capacity(user_cap),
            active_merc_ids: Vec::with_capacity(MAX_MOB_MERC),
            active_gen_ids: Vec::with_capacity(gen_cap),
        }
    }

    /// Rebuilds dense sorted user, mercenary, and NPC-generator index lists.
    pub fn sync_from_world(
        &mut self,
        users: &[UserSessionView],
        mobs: &[ServerMob],
        merc: &[MobMercEntry],
        npc_gen: &[NpcGenEntry],
    ) {
        self.active_user_ids.clear();
        let n = MAX_USER.min(users.len()).min(mobs.len());
        for i in 1..n {
            if users[i].mode != 0 || mobs[i].target_x != 0 || mobs[i].target_y != 0 {
                self.active_user_ids.push(i as u16);
            }
        }
        self.active_merc_ids.clear();
        for (k, m) in merc.iter().enumerate() {
            if m.renew_time != 0 && m.reborn_time != 0 && m.generate_index != 0 {
                self.active_merc_ids.push(k);
            }
        }
        self.active_gen_ids.clear();
        for (i, g) in npc_gen.iter().enumerate() {
            if !matches!(i, 0 | 1 | 2 | 5 | 6 | 7) && g.minute_generate > 0 {
                self.active_gen_ids.push(i);
            }
        }
    }
}

/// Mutable runtime state owned by TMSrv second/minute tick loops.
#[derive(Debug, Clone)]
pub struct SecTimerState {
    pub sec_counter: u32,
    pub min_counter: u32,
    pub server_down: i32,
    pub billing: i32,
    pub bill_counter: i32,
    pub bill_server_addr: String,
    pub bill_server_port: i32,
    pub bill_sock_active: bool,
    pub local_ip: u32,
    pub db_sock_active: bool,
    pub db_sock_pending_send: bool,
    pub user_count: usize,
    pub save_count: usize,
    pub g_hour: i32,
    pub last_log_day: i32,
    pub last_chat_log_day: i32,
    pub last_item_log_day: i32,
    pub dungeon_event: i32,
    pub kefra_live: i32,
    pub kingdom1_clear: i32,
    pub kingdom2_clear: i32,
    pub party_pesa: [i32; 3],
    pub water_clear1: [[i32; 10]; 3],
    pub carta_time: i32,
    pub carta_sala: i32,
    pub current_weather: i32,
    pub force_weather: i32,
    pub guild_imposto_id: [usize; MAX_GUILDZONE],
    pub fail_account: [[u8; 16]; 16],
    pub pista_rune: [[i16; 10]; 7],
    pub mob_merc: Vec<MobMercEntry>,
    pub npc_gen: Vec<NpcGenEntry>,
    pub init_items: Vec<InitItemEntry>,
    pub dw_init_item: usize,
}

impl Default for SecTimerState {
    fn default() -> Self {
        Self {
            sec_counter: 0,
            min_counter: 0,
            server_down: -1000,
            billing: 0,
            bill_counter: 0,
            bill_server_addr: "127.0.0.1".to_owned(),
            bill_server_port: 18_000,
            bill_sock_active: false,
            local_ip: 0x7F00_0001,
            db_sock_active: false,
            db_sock_pending_send: false,
            user_count: 1,
            save_count: 1,
            g_hour: 0,
            last_log_day: 0,
            last_chat_log_day: 0,
            last_item_log_day: 0,
            dungeon_event: 0,
            kefra_live: 1,
            kingdom1_clear: 0,
            kingdom2_clear: 0,
            party_pesa: [0; 3],
            water_clear1: [[0; 10]; 3],
            carta_time: 0,
            carta_sala: 0,
            current_weather: 0,
            force_weather: -1,
            guild_imposto_id: [0; MAX_GUILDZONE],
            fail_account: [[0; 16]; 16],
            pista_rune: PISTA_RUNE,
            mob_merc: vec![MobMercEntry::default(); MAX_MOB_MERC],
            npc_gen: Vec::new(),
            init_items: Vec::new(),
            dw_init_item: 0,
        }
    }
}

/// Combined mutable context passed to Slice 11 tick entrypoints.
pub struct SecTimerContext<'a, 'w> {
    pub world: &'a mut WorldEventContext<'w>,
    pub state: &'a mut SecTimerState,
    pub soa: Option<&'a mut SecTimerSoA>,
}

/// Visits active user slots in ascending order without allocating, using [`SecTimerSoA`] when enabled.
#[inline]
pub(crate) fn for_each_active_user(
    ctx: &mut SecTimerContext<'_, '_>,
    mut f: impl FnMut(&mut SecTimerContext<'_, '_>, usize),
) {
    if ctx.world.use_soa
        && let Some(n) = ctx.soa.as_deref().map(|s| s.active_user_ids.len())
    {
        for idx in 0..n {
            if let Some(raw) = ctx.soa.as_deref().and_then(|s| s.active_user_ids.get(idx).copied()) {
                f(ctx, usize::from(raw));
            }
        }
        return;
    }
    let n = MAX_USER.min(ctx.world.users.len()).min(ctx.world.mobs.len());
    for i in 1..n {
        f(ctx, i);
    }
}

/// Visits `USER_PLAY` sessions in ascending order without allocating.
#[inline]
pub(crate) fn for_each_play_user_st(
    ctx: &mut SecTimerContext<'_, '_>,
    mut f: impl FnMut(&mut SecTimerContext<'_, '_>, usize),
) {
    if ctx.world.use_soa
        && let Some(n) = ctx.world.broadcast_soa.as_deref().map(|s| s.active_play_ids.len())
    {
        for idx in 0..n {
            if let Some(raw) = ctx
                .world
                .broadcast_soa
                .as_deref()
                .and_then(|s| s.active_play_ids.get(idx).copied())
            {
                let i = usize::from(raw);
                if i > 0 && i < MAX_USER {
                    f(ctx, i);
                }
            }
        }
        return;
    }
    let n = MAX_USER.min(ctx.world.users.len()).min(ctx.world.mobs.len());
    for i in 1..n {
        if ctx.world.users[i].mode == USER_PLAY {
            f(ctx, i);
        }
    }
}

/// Closes session slot `conn`, clearing its mode and removing it from [`BroadcastSoA`].
#[inline]
pub(crate) fn close_user_slot(ctx: &mut SecTimerContext<'_, '_>, sink: &mut dyn SecTimerSink, conn: usize) {
    sink.on_close_user(conn);
    if conn < ctx.world.users.len() {
        ctx.world.users[conn].mode = crate::tables::sec_timer_tables::USER_EMPTY;
    }
    if let Some(soa) = ctx.world.broadcast_soa.as_deref_mut() {
        soa.mark_disconnected(conn);
    }
}
