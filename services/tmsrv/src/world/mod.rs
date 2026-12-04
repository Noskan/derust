//! Unified live `TmWorld` state wrapping all `tmsrv-core` domain tables, entities, and OS metadata.

pub mod actions;
pub mod actions_sim;
pub mod contexts;
pub mod dispatch;
pub mod dispatch_ext;
pub mod loader;
pub mod loader_files;

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use chrono::{Datelike, Timelike};
use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use tmsrv_core::dispatch::BroadcastSoA;
use tmsrv_core::entities::{GroundItem, ServerMob, UserSessionView};
use tmsrv_core::items::date::ItemDate;
use tmsrv_core::loaders::guild_names::GuildNameTable;
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::world_tables::{ServerListTable, SummonTable};
use tmsrv_core::metrics::TmMetricId;
use tmsrv_core::metrics::rejects::TmRejects;
use tmsrv_core::strings::EnglishTable;
use tmsrv_core::systems::attack_state::AttackRuntimeState;
use tmsrv_core::systems::client_state::ClientRuntimeState;
use tmsrv_core::systems::combine_state::CombineRuntimeState;
use tmsrv_core::systems::imple_state::{ImpleNpcMobEntry, ImpleRuntimeState};
use tmsrv_core::systems::item_handlers_state::{ItemHandlerRuntimeState, MobMercSoA};
use tmsrv_core::systems::mob_killed_state::MobKilledWorldState;
use tmsrv_core::systems::quest_ext_state::QuestExtConfig;
use tmsrv_core::systems::runtime_state::ServerRuntimeState;
use tmsrv_core::systems::sec_timer_state::SecTimerState;
use tmsrv_core::systems::session_state::{SessionRuntimeState, SessionSoA};
use tmsrv_core::systems::social_state::SocialRuntimeState;
use tmsrv_core::systems::spawn_soa::{CastleZakumState, NpcGenRuntime, WarTowerState};
use tmsrv_core::systems::trade_state::TradeRuntimeState;
use tmsrv_core::systems::use_item_state::UseItemConfig;
use tmsrv_core::systems::whisper_state::WhisperRuntimeState;
use tmsrv_core::systems::world_event_state::WorldEventState;
use tmsrv_core::systems::world_quest_state::WorldQuestRuntimeState;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::item_spawn_tables::LevelItemTable as SpawnLevelItemTable;
use tmsrv_core::tables::mob_killed_tables::PistaRoom;
use tmsrv_core::tables::sec_timer_tables::USER_EMPTY;
use tmsrv_core::tables::spell::SpellTable;
use tmsrv_core::tables::{HitRateTable, MAX_GRIDX, MAX_GRIDY, MAX_ITEM, MAX_MOB, MAX_USER, USER_PLAY};
use tmsrv_core::world::grid::{ItemGrid, MobGrid};
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

use crate::sink::LiveSink;

/// Authoritative live world state for the `TMSrv` daemon.
pub struct TmWorld {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub attr: AttributeMap,
    pub item_list: Arc<ItemList>,
    pub spells: SpellTable,
    pub hit_rates: HitRateTable,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
    pub english: EnglishTable,
    pub summon_table: SummonTable,
    pub server_list: ServerListTable,
    pub spawn_level_items: SpawnLevelItemTable,
    pub world_state: WorldEventState,
    pub session: SessionRuntimeState,
    pub client: ClientRuntimeState,
    pub sec_timer: SecTimerState,
    pub runtime: ServerRuntimeState,
    pub attack: AttackRuntimeState,
    pub trade: TradeRuntimeState,
    pub social: SocialRuntimeState,
    pub whisper: WhisperRuntimeState,
    pub combine: CombineRuntimeState,
    pub item_handlers: ItemHandlerRuntimeState,
    pub world_quest: WorldQuestRuntimeState,
    pub quest_ext_cfg: QuestExtConfig,
    pub use_item_cfg: UseItemConfig,
    pub imple: ImpleRuntimeState,
    pub mob_killed: MobKilledWorldState,
    pub war_tower: WarTowerState,
    pub castle_zakum: CastleZakumState,
    pub npc_gen_runtime: Vec<NpcGenRuntime>,
    pub npc_gen_resists: Vec<[u8; 4]>,
    pub summon_max_hp: Vec<i32>,
    pub guild_info: Vec<GuildInfo>,
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
    pub pista: [PistaRoom; 7],
    pub pista6_mob_count: i32,
    pub rejects: TmRejects,
    pub broadcast_soa: BroadcastSoA,
    pub session_soa: SessionSoA,
    pub mob_merc_soa: MobMercSoA,
    pub last_play_pos: Vec<(i32, i32)>,
    pub use_item_msg_vec: Vec<u8>,
    pub use_item_log_buf: Box<[u8; 512]>,
    pub empty_mob_cursor: usize,
    pub rng: W2Rng,
    pub run_dir: PathBuf,
    pub start_instant: Instant,
    pub start_unix: i64,
    pub local_ip: Ipv4Addr,
    pub db_server_addr: String,
    pub db_server_port: u16,
    pub game_port: u16,
    pub active_connections: usize,
}

impl TmWorld {
    /// Allocates zeroed world buffers sized to legacy capacities (`MAX_MOB`, `MAX_USER`, `4096x4096`).
    #[must_use]
    pub fn new_empty(run_dir: PathBuf, start_instant: Instant) -> Self {
        let mut client = ClientRuntimeState::default();
        client.server_down = -1000;
        let imple = ImpleRuntimeState {
            server_down: -1000,
            ..Default::default()
        };
        let mut trade = TradeRuntimeState::default();
        trade.cfg.enable_test_hooks = cfg!(feature = "test-hooks");
        let mut whisper = WhisperRuntimeState::default();
        whisper.cfg.enable_test_hooks = cfg!(feature = "test-hooks");
        let use_item_cfg = UseItemConfig {
            enable_quests: true,
            ..Default::default()
        };
        let mob_killed = MobKilledWorldState {
            live_tower: [0; 3],
            ..Default::default()
        };
        let world_state = WorldEventState {
            live_tower: [0; 3],
            ..Default::default()
        };

        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights: HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            attr: AttributeMap::new(),
            item_list: Arc::new(ItemList::new()),
            spells: SpellTable::default(),
            hit_rates: HitRateTable::new(),
            lang: LanguageTable::new(),
            guild_names: GuildNameTable::new(),
            english: EnglishTable::new(),
            summon_table: SummonTable::new(),
            server_list: ServerListTable::new(),
            spawn_level_items: SpawnLevelItemTable::default(),
            world_state,
            session: SessionRuntimeState::default(),
            client,
            sec_timer: SecTimerState::default(),
            runtime: ServerRuntimeState::default(),
            attack: AttackRuntimeState::default(),
            trade,
            social: SocialRuntimeState::default(),
            whisper,
            combine: CombineRuntimeState::default(),
            item_handlers: ItemHandlerRuntimeState::default(),
            world_quest: WorldQuestRuntimeState::default(),
            quest_ext_cfg: QuestExtConfig::default(),
            use_item_cfg,
            imple,
            mob_killed,
            war_tower: WarTowerState::default(),
            castle_zakum: CastleZakumState::default(),
            npc_gen_runtime: Vec::new(),
            npc_gen_resists: Vec::new(),
            summon_max_hp: vec![0; 50],
            guild_info: vec![GuildInfo::default(); 65_536],
            guild_war: vec![0u16; 65_536],
            guild_ally: vec![0u16; 65_536],
            pista: [PistaRoom::default(); 7],
            pista6_mob_count: 0,
            rejects: TmRejects::new(),
            broadcast_soa: BroadcastSoA::with_capacity(MAX_USER),
            session_soa: SessionSoA::with_capacity(MAX_USER),
            mob_merc_soa: MobMercSoA::new(),
            last_play_pos: vec![(0, 0); MAX_USER],
            use_item_msg_vec: Vec::with_capacity(256),
            use_item_log_buf: Box::new([0u8; 512]),
            empty_mob_cursor: MAX_USER,
            rng: W2Rng::new(0x1357_2468),
            run_dir,
            start_instant,
            start_unix: chrono::Utc::now().timestamp(),
            local_ip: Ipv4Addr::LOCALHOST,
            db_server_addr: "127.0.0.1".to_owned(),
            db_server_port: 7514,
            game_port: 8281,
            active_connections: 0,
        }
    }

    /// Updates monotonic clock, local calendar, and shared subsystem scalar copies.
    pub fn refresh_clock(&mut self, sink: &LiveSink) {
        let tick = sink.tick_ms();
        let now = sink.wall_datetime();
        let epoch = now.timestamp();
        let tz_offset = i64::from(now.offset().local_minus_utc());
        self.world_state.current_time = tick;
        self.world_state.now_secs = epoch;
        self.runtime.current_time = tick;
        self.session.sec_counter = self.sec_timer.sec_counter;
        self.client.g_hour = now.hour() as i32;
        self.sec_timer.g_hour = now.hour() as i32;
        self.trade.cfg.today = ItemDate {
            year: now.year(),
            month: now.month() as i32,
            day: now.day() as i32,
        };
        self.social.cfg.wday = now.weekday().num_days_from_sunday() as i32;
        self.whisper.tick_count = tick;
        self.whisper.wall_time = epoch;
        self.whisper.tz_offset_secs = tz_offset;
        self.use_item_cfg.current_tick_ms = tick;
        self.use_item_cfg.wall_unix_secs = epoch;
        self.use_item_cfg.tz_offset_secs = tz_offset;
        self.quest_ext_cfg.wall_unix_secs = epoch;
        self.quest_ext_cfg.tz_offset_secs = tz_offset;
    }

    /// Synchronizes config/group scalars across `runtime`, `world_state`, `session`, `sec_timer`, and handlers.
    pub fn sync_shared_scalars(&mut self) {
        let cfg = &self.runtime.config;
        self.world_state.server_group = self.runtime.server_group;
        self.world_state.server_index = self.runtime.server_index;
        self.world_state.num_server_in_group = self.runtime.num_server_in_group.max(1);
        self.world_state.test_server = self.runtime.test_server;
        self.world_state.local_server = self.runtime.local_server;
        self.world_state.free_exp = cfg.free_exp;
        self.world_state.br_item = cfg.br_item;
        self.world_state.br_hour = cfg.br_hour;

        self.session.ev_delete = cfg.ev_delete;
        self.session.billing = cfg.billing;
        self.session.charsel_bill = cfg.char_sel_bill;
        self.session.kefra_live = cfg.kefra_live;
        self.sec_timer.kefra_live = cfg.kefra_live;
        self.sec_timer.billing = cfg.billing;
        self.sec_timer.dungeon_event = cfg.dungeon_event;
        self.sec_timer.server_down = self.runtime.server_down;
        self.client.server_down = self.runtime.server_down;
        self.imple.server_down = self.runtime.server_down;
        self.imple.config = cfg.clone();

        self.item_handlers.cfg.is_drop_item = cfg.is_drop_item;
        self.item_handlers.cfg.potion_count = cfg.potion_count;
        self.item_handlers.cfg.free_exp = cfg.free_exp;
        self.item_handlers.cfg.guild_counter = self.whisper.guild_counter;
        self.social.cfg.party_dif = cfg.party_dif;
        self.whisper.cfg.newbie_event_server = self.world_state.newbie_event_server;
        self.whisper.cfg.castle_state = self.world_state.castle_state;
        self.whisper.cfg.g_torre_state = self.war_tower.gtorre_state;
        self.whisper.cfg.num_server_in_group = self.world_state.num_server_in_group;
        self.trade.cfg.g_week = self.world_state.week_mode;
        self.trade.cfg.g_torre_state = self.war_tower.gtorre_state;
        self.attack.cfg.g_torre_state = self.war_tower.gtorre_state;
        self.attack.cfg.current_weather = self.session.current_weather;
        self.attack.cfg.double_mode = cfg.double_mode;
        self.attack.cfg.local_server = self.runtime.local_server;
        self.combine.cfg.local_server = self.runtime.local_server != 0;
        self.world_quest.free_exp = cfg.free_exp;
        self.world_quest.kefra_live = cfg.kefra_live;
        self.use_item_cfg.potion_delay_ms = cfg.potion_delay.max(50);
        self.use_item_cfg.guild_board = cfg.guild_board;
        self.use_item_cfg.local_server = self.runtime.local_server != 0;
        self.use_item_cfg.castle_state = self.world_state.castle_state;
        self.use_item_cfg.free_exp = cfg.free_exp;
        self.use_item_cfg.max_nightmare = cfg.max_nightmare;
        self.quest_ext_cfg.sapphire = self.session.sapphire;
        self.quest_ext_cfg.stat_sapphire = cfg.stat_sapphire;
        for (dst, src) in self.quest_ext_cfg.treasure.iter_mut().zip(cfg.treasures.iter()) {
            dst.source = src.source;
            dst.target = src.targets;
            dst.rate = src.rates;
        }
        self.mob_killed.free_exp = cfg.free_exp;
        self.mob_killed.double_mode = cfg.double_mode;
        self.mob_killed.dead_point = cfg.dead_point;
        self.mob_killed.drop_bonus = cfg.drop_bonus;
        self.mob_killed.test_server = self.runtime.test_server;
        self.mob_killed.local_server = self.runtime.local_server;
        self.mob_killed.ev.enabled = cfg.ev_on;
        self.mob_killed.ev.item = cfg.ev_item;
        self.mob_killed.ev.rate = cfg.ev_rate;
        self.mob_killed.ev.start_index = cfg.ev_start_index;
        self.mob_killed.ev.current_index = cfg.ev_current_index;
        self.mob_killed.ev.end_index = cfg.ev_end_index;
        self.mob_killed.ev.notice = cfg.ev_notice;
        self.war_tower.newbie_event_server = self.world_state.newbie_event_server;
    }

    /// Synchronizes slot `conn` into `BroadcastSoA` and `SessionSoA`.
    pub fn sync_user_slot(&mut self, conn: usize) {
        if conn > 0 && conn < MAX_USER {
            if self.users[conn].mode == USER_PLAY {
                self.last_play_pos[conn] = (self.mobs[conn].target_x, self.mobs[conn].target_y);
            }
            self.broadcast_soa
                .update_slot(conn, &self.users[conn], &self.mobs[conn]);
            self.session_soa
                .update_slot_from_world(conn, &self.users, &self.mobs, &self.session.ext);
        }
    }

    /// Rebuilds compact `ImpleNpcMobEntry` slice when needed by admin `+waterexp`/`+svexp` commands.
    pub fn sync_imple_npc_mobs(&mut self) {
        self.imple.npc_gen_num_list = self.npc_gen_runtime.len();
        self.imple.npc_gen_mobs = self
            .npc_gen_runtime
            .iter()
            .map(|rt| ImpleNpcMobEntry {
                leader: rt.leader.clone(),
                follower: rt.follower.clone(),
            })
            .collect();
        self.imple.guild_imposto_id = self.sec_timer.guild_imposto_id;
    }

    /// Refreshes gauges (`w2_tmsrv_users_online`, `w2_tmsrv_connections`, `w2_tmsrv_dbsrv_connected`).
    pub fn update_metrics_gauges(&mut self, db_connected: bool) {
        let mut conns = 0usize;
        let mut online = 0usize;
        for u in self.users.iter().skip(1) {
            if u.mode != USER_EMPTY {
                conns += 1;
                if u.mode == USER_PLAY {
                    online += 1;
                }
            }
        }
        self.active_connections = conns;
        self.client.metrics.set(TmMetricId::Connections, conns as f64);
        self.client.metrics.set(TmMetricId::UsersOnline, online as f64);
        self.client
            .metrics
            .set(TmMetricId::DbSrvConnected, f64::from(u8::from(db_connected)));
    }
}
