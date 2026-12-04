//! Deterministic world & 24-player setup matching `legacy_tmsrv_slice22_bench.cpp`.

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::use_item_soa::UseItemSoA;
use crate::systems::use_item_state::{UseItemConfig, UseItemContext};
use crate::systems::world_event_state::{WorldEventContext, WorldEventState};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_USER, USER_PLAY};
use crate::workload_slice20_setup::fmt_two_digits;
use crate::workload_slice22_data::Slice22GameData;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;

pub(crate) struct Slice22WorldBuffers {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub rejects: TmRejects,
    pub guild_names: GuildNameTable,
    pub pista: [PistaRoom; 7],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub ws: WorldEventState,
    pub session_state: SessionRuntimeState,
    pub use_cfg: UseItemConfig,
    pub session_soa: Option<SessionSoA>,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub use_soa: Option<UseItemSoA>,
    pub msg_vec: Vec<u8>,
    pub log_buf: [u8; 512],
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice22WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        Self {
            mobs: vec![ServerMob::default(); MAX_USER + 8],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0i32; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            use_cfg: UseItemConfig::default(),
            session_soa: use_soa.then(|| SessionSoA::with_capacity(MAX_USER)),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            use_soa: use_soa.then(UseItemSoA::new),
            msg_vec: Vec::with_capacity(128),
            log_buf: [0u8; 512],
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    pub fn setup_seed_world(&mut self, seed: u32, use_soa: bool) {
        self.seed_rng = seed.wrapping_add(0x9e37_79b9);
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.ws.current_time = 100_000;
        self.ws.water_clear1 = [[0; 10]; 3];
        self.use_cfg = UseItemConfig {
            current_tick_ms: 100_000,
            wall_unix_secs: 1_700_000_000 + i64::from(seed) * 86_400,
            castle_state: (seed % 2) as i32,
            enable_quests: false,
            ..UseItemConfig::default()
        };

        self.mob_grid.clear_rect(1950, 1760, 2200, 2190);
        for c in 0..=PLAYER_COUNT + 4 {
            let (ox, oy) = (self.mobs[c].target_x, self.mobs[c].target_y);
            if ox != 0 || oy != 0 {
                self.mob_grid.set(ox, oy, 0);
            }
            self.mobs[c] = ServerMob::default();
            self.users[c] = UserSessionView::default();
            self.session_state.ext[c] = UserSessionExt::default();
        }

        for c in 1..=PLAYER_COUNT {
            let px = 2100 + (c as i32 % 6);
            let py = 2100 + (c as i32 / 6);
            self.users[c].mode = USER_PLAY;
            self.users[c].sock_active = true;
            self.users[c].ip = 0x7f00_0000u32 + c as u32;
            fmt_two_digits(&mut self.users[c].account_name, b"UI", c);
            self.users[c].req_hp = 1500;
            self.users[c].req_mp = 800;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut m.mob.mob_name, b"Hero", c);
            m.mob.class = (c % 4) as u8;
            m.mob.clan = if c % 2 == 0 { 7 } else { 8 };
            m.mob.base_score.level = 120;
            m.mob.base_score.hp = 2000;
            m.mob.base_score.max_hp = 2000;
            m.mob.base_score.mp = 1200;
            m.mob.base_score.max_mp = 1200;
            m.mob.current_score = m.mob.base_score;
            m.mob.current_score.hp = 1500;
            m.extra.class_master = CLASS_MASTER_MORTAL;
            m.party_list[0] = if c < PLAYER_COUNT { (c + 1) as i16 } else { 1 };
        }

        if use_soa {
            if let Some(ssoa) = self.session_soa.as_mut() {
                ssoa.sync_from_world(
                    &self.users[..=PLAYER_COUNT],
                    &self.mobs[..=PLAYER_COUNT],
                    &self.session_state.ext[..=PLAYER_COUNT],
                );
            }
            if let Some(bsoa) = self.broadcast_soa.as_mut() {
                bsoa.sync_from_world(&self.users[..=PLAYER_COUNT], &self.mobs[..=PLAYER_COUNT]);
            }
            if let Some(usoa) = self.use_soa.as_mut() {
                usoa.sync_from_world(&self.users[..=PLAYER_COUNT], &self.mobs[..=PLAYER_COUNT]);
            }
        }
    }
}

#[inline]
pub(crate) fn with_use_ctx<R>(
    w: &mut Slice22WorldBuffers,
    data: &Slice22GameData,
    use_soa: bool,
    f: impl FnOnce(&mut UseItemContext<'_, '_, '_>) -> R,
) -> R {
    let mut guild_info = [];
    let mut guild_war = [];
    let mut guild_ally = [];
    let mut world = WorldEventContext {
        mobs: &mut w.mobs,
        users: &mut w.users,
        ground_items: &mut w.ground_items,
        mob_grid: &mut w.mob_grid,
        item_grid: &mut w.item_grid,
        heights: &w.heights,
        item_list: &data.items,
        lang: &data.lang,
        guild_names: &mut w.guild_names,
        rejects: &mut w.rejects,
        guild_info: &mut guild_info,
        guild_war: &mut guild_war,
        guild_ally: &mut guild_ally,
        pista: &mut w.pista,
        charged_guild_list: &w.charged_guild_list,
        tax_charge_scratch: [(0, 0, 0); crate::tables::MAX_GUILDZONE],
        state: &mut w.ws,
        broadcast_soa: w.broadcast_soa.as_mut(),
        event_soa: None,
        rng: &mut w.rng,
        use_soa,
    };
    let mut sess = SessionContext {
        world: &mut world,
        attr: &data.attr,
        spells: &data.spells,
        session: &mut w.session_state,
        soa: if use_soa { w.session_soa.as_mut() } else { None },
    };
    let mut uctx = UseItemContext {
        sess: &mut sess,
        cfg: &w.use_cfg,
        use_soa: if use_soa { w.use_soa.as_mut() } else { None },
        msg_vec: &mut w.msg_vec,
        log_buf: &mut w.log_buf,
    };
    f(&mut uctx)
}
