//! Deterministic world, 24-player, party, and 64-NPC setup matching `legacy_tmsrv_slice24_bench.cpp`.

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
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER, USER_PLAY};
use crate::workload_slice20_setup::fmt_two_digits;
use crate::workload_slice24_data::Slice24GameData;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;

pub(crate) struct Slice24WorldBuffers {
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

impl Slice24WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        Self {
            mobs: vec![ServerMob::default(); MAX_USER + 72],
            users: vec![UserSessionView::default(); 32],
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
        self.ws.party_pesa = [0; 3];
        self.ws.carta_time = 0;
        self.ws.carta_sala = 0;
        self.use_cfg = UseItemConfig {
            current_tick_ms: 100_000,
            wall_unix_secs: 1_700_002_800 + i64::from(seed) * 86_400,
            ..UseItemConfig::default()
        };

        self.mob_grid.clear_rect(765, 3580, 905, 3715);
        self.mob_grid.clear_rect(2095, 2095, 2145, 2126);
        for c in 0..=PLAYER_COUNT + 4 {
            self.mobs[c] = ServerMob::default();
            self.users[c] = UserSessionView::default();
            self.session_state.ext[c] = UserSessionExt::default();
        }
        for i in 0..72 {
            self.mobs[MAX_USER + i] = ServerMob::default();
        }

        for c in 1..=PLAYER_COUNT {
            let px = 2100 + (c as i32 % 6);
            let py = 2100 + (c as i32 / 6);
            self.users[c].mode = USER_PLAY;
            self.users[c].sock_active = true;
            self.users[c].ip = 0x7f00_0000u32 + c as u32;
            fmt_two_digits(&mut self.users[c].account_name, b"U4_", c);
            self.users[c].req_hp = 2000;
            self.users[c].req_mp = 1200;
            self.session_state.ext[c].slot = (c % 4) as i32;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            m.leader = -1;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut m.mob.mob_name, b"QHero", c);
            m.mob.class = (c % 4) as u8;
            m.mob.clan = if c.is_multiple_of(3) {
                7
            } else if c % 3 == 1 {
                8
            } else {
                9
            };
            m.mob.base_score.level = 120;
            m.mob.base_score.hp = 2000;
            m.mob.base_score.max_hp = 2000;
            m.mob.base_score.mp = 1200;
            m.mob.base_score.max_mp = 1200;
            m.mob.current_score = m.mob.base_score;
            m.mob.home_town_x = 2100;
            m.mob.home_town_y = 2100;
            m.extra.class_master = CLASS_MASTER_MORTAL;
            m.extra.mortal_face = 6 + (c % 4) as i16;
            m.extra.fame = 5000;
            m.extra.nt = 20;

            for b in 0..4 {
                m.mob.short_skill[b] = (10 + b + c) as u8;
                m.extra.save_celestial[0].skill_bar1[b] = (20 + b) as u8;
                m.extra.save_celestial[1].skill_bar1[b] = (30 + b) as u8;
            }
            for b in 0..16 {
                self.session_state.ext[c].short_skill[b] = (40 + b) as u8;
                m.extra.save_celestial[0].skill_bar2[b] = (60 + b) as u8;
                m.extra.save_celestial[1].skill_bar2[b] = (80 + b) as u8;
            }
            m.extra.save_celestial[0].base_score = m.mob.base_score;
            m.extra.save_celestial[0].class = 1;
            m.extra.save_celestial[1].base_score = m.mob.base_score;
            m.extra.save_celestial[1].class = 2;
        }

        self.mobs[1].party_list[0] = 2;
        self.mobs[1].party_list[1] = 3;
        self.mobs[1].party_list[2] = 4;
        self.mobs[2].leader = 1;
        self.mobs[3].leader = 1;
        self.mobs[4].leader = 1;

        self.mobs[5].party_list[0] = 6;
        self.mobs[5].party_list[1] = 7;
        self.mobs[6].leader = 5;
        self.mobs[7].leader = 5;

        for i in 0..48 {
            let mid = MAX_USER + i;
            let nx = 770 + (i as i32 % 8) * 15;
            let ny = 3585 + (i as i32 / 8) * 20;
            self.mobs[mid].mode = MOB_COMBAT;
            self.mobs[mid].target_x = nx;
            self.mobs[mid].target_y = ny;
            self.mob_grid.set(nx, ny, mid as u16);
        }
        for i in 48..64 {
            let mid = MAX_USER + i;
            let nx = 2120 + (i - 48) as i32;
            let ny = 2120;
            self.mobs[mid].mode = MOB_COMBAT;
            self.mobs[mid].target_x = nx;
            self.mobs[mid].target_y = ny;
            self.mob_grid.set(nx, ny, mid as u16);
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
                usoa.sync_from_world(&self.users[..=PLAYER_COUNT], &self.mobs);
            }
        }
    }
}

#[inline]
pub(crate) fn with_use_ctx<R>(
    w: &mut Slice24WorldBuffers,
    data: &Slice24GameData,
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
        tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
        state: &mut w.ws,
        broadcast_soa: if use_soa { w.broadcast_soa.as_mut() } else { None },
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
    let mut ctx = UseItemContext {
        sess: &mut sess,
        cfg: &w.use_cfg,
        use_soa: if use_soa { w.use_soa.as_mut() } else { None },
        msg_vec: &mut w.msg_vec,
        log_buf: &mut w.log_buf,
    };
    f(&mut ctx)
}
