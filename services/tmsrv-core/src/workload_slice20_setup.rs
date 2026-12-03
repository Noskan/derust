//! Deterministic world & quest NPC setup matching `legacy_tmsrv_slice20_bench.cpp`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::world_event_state::{WorldEventContext, WorldEventState};
use crate::systems::world_quest_soa::WorldQuestSoA;
use crate::systems::world_quest_state::{WorldQuestContext, WorldQuestRuntimeState};
use crate::tables::effects::EF_GRADE0;
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, USER_PLAY};
use crate::workload_slice20_data::Slice20GameData;
use crate::workload_slice20_sink::Slice20BenchSink;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;
pub(crate) const NPC_SLOTS: usize = 32;

#[inline]
pub(crate) fn xorshift32(s: &mut u32) -> u32 {
    let mut x = *s;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *s = x;
    x
}

#[inline]
pub(crate) fn fmt_two_digits(dst: &mut [u8], prefix: &[u8], val: usize) {
    dst.fill(0);
    let n = prefix.len();
    dst[..n].copy_from_slice(prefix);
    dst[n] = b'0' + (val / 10) as u8;
    dst[n + 1] = b'0' + (val % 10) as u8;
}

pub(crate) struct Slice20WorldBuffers {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub rejects: TmRejects,
    pub guild_names: GuildNameTable,
    pub guild_info: Vec<GuildInfo>,
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
    pub pista: [PistaRoom; 7],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub ws: WorldEventState,
    pub session_state: SessionRuntimeState,
    pub wq_state: WorldQuestRuntimeState,
    pub session_soa: Option<SessionSoA>,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub wq_soa: Option<WorldQuestSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice20WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        Self {
            mobs: vec![ServerMob::default(); MAX_USER + NPC_SLOTS],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0u16; 65536],
            guild_ally: vec![0u16; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            wq_state: WorldQuestRuntimeState::default(),
            session_soa: use_soa.then(|| SessionSoA::with_capacity(MAX_USER)),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            wq_soa: use_soa.then(WorldQuestSoA::new),
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn init_quest_npc(&mut self, offset: usize, merc: u8, grade: u8, with_grade: bool, x: i32, y: i32) {
        let idx = MAX_USER + offset;
        let m = &mut self.mobs[idx];
        m.mode = MOB_PEACE;
        m.mob.merchant = merc;
        if with_grade {
            m.mob.equip[0].index = 100;
            m.mob.equip[0].effects[0].effect = EF_GRADE0;
            m.mob.equip[0].effects[0].value = grade;
        }
        m.target_x = x;
        m.target_y = y;
        self.mob_grid.set(x, y, idx as u16);
        let mut nbuf = [0u8; 8];
        fmt_two_digits(&mut nbuf, b"QNpc", offset);
        m.mob.mob_name[..6].copy_from_slice(&nbuf[..6]);
    }

    #[inline(never)]
    pub fn setup_seed(&mut self, _sink: &mut Slice20BenchSink, seed: u32, use_soa: bool) {
        self.seed_rng = seed.wrapping_add(0x9e37_79b9);
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));

        for c in 1..=PLAYER_COUNT {
            let (ox, oy) = (self.mobs[c].target_x, self.mobs[c].target_y);
            if ox > 0 || oy > 0 {
                self.mob_grid.set(ox, oy, 0);
            }
            self.mobs[c] = ServerMob::default();
            self.users[c] = UserSessionView::default();
            self.session_state.ext[c] = UserSessionExt::default();
        }
        for i in 0..NPC_SLOTS {
            let idx = MAX_USER + i;
            let (ox, oy) = (self.mobs[idx].target_x, self.mobs[idx].target_y);
            if ox > 0 || oy > 0 {
                self.mob_grid.set(ox, oy, 0);
            }
            self.mobs[idx] = ServerMob::default();
        }
        self.ws = WorldEventState::default();
        self.ws.current_time = 100_000;
        self.wq_state.kefra_live = 1;
        for gz in &mut self.ws.guild_zones {
            *gz = Default::default();
        }
        self.ws.guild_zones[4].charge_guild = 10;
        self.ws.guild_zones[4].charge_clan = 7;
        self.wq_state.guild_imposto_id = [0; MAX_GUILDZONE];
        self.wq_state.guild_imposto_id[4] = (MAX_USER + 22) as i32;
        self.wq_state.free_exp = 35;
        self.rejects = TmRejects::default();

        let mut acc = [0u8; 8];
        let mut hname = [0u8; 8];
        for c in 1..=PLAYER_COUNT {
            let px = 2100 + (c % 6) as i32;
            let py = 2100 + (c / 6) as i32;
            let u = &mut self.users[c];
            u.mode = USER_PLAY;
            u.sock_fd = 100 + c as i32;
            u.sock_active = true;
            fmt_two_digits(&mut acc, b"WQ", c);
            u.account_name[..4].copy_from_slice(&acc[..4]);
            u.ip = 0x7f00_0000 + c as u32;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut hname, b"Hero", c);
            m.mob.mob_name[..6].copy_from_slice(&hname[..6]);
            m.mob.class = (c % 4) as u8;
            m.mob.clan = if c.is_multiple_of(2) { 7 } else { 8 };
            m.mob.coin = 50_000_000;
            m.mob.base_score.level = 120;
            m.mob.base_score.str_stat = 20;
            m.mob.base_score.int_stat = 20;
            m.mob.base_score.dex_stat = 20;
            m.mob.base_score.con_stat = 20;
            m.mob.base_score.special = [60, 60, 60, 60];
            m.mob.current_score = m.mob.base_score;
            m.mob.current_score.hp = 2000;
            m.mob.current_score.max_hp = 2000;
            m.extra.class_master = CLASS_MASTER_MORTAL;
            m.mob.learned_skill[0] = 0x00FF_FFFF;
            m.mob.equip[6].index = 801;
            m.mob.equip[1].index = 1101;
            m.mob.equip[2].index = 1102;
        }
        self.mob_grid.set(2100 + 23 % 6, 2100 + 23 / 6, 0);
        self.mobs[23].target_x = 2200;
        self.mobs[23].target_y = 1200;
        self.mob_grid.set(2200, 1200, 23);

        self.init_quest_npc(0, 58, 0, false, 2101, 2101);
        self.init_quest_npc(1, 30, 0, false, 2102, 2101);
        self.init_quest_npc(2, 10, 0, false, 2103, 2101);
        self.init_quest_npc(3, 100, 0, true, 2104, 2101);
        self.init_quest_npc(4, 100, 1, true, 2105, 2101);
        self.init_quest_npc(5, 100, 2, true, 2101, 2102);
        self.init_quest_npc(6, 100, 3, true, 2102, 2102);
        self.init_quest_npc(7, 100, 4, true, 2103, 2102);
        self.init_quest_npc(8, 12, 0, false, 2104, 2102);
        self.init_quest_npc(9, 13, 0, false, 2105, 2102);
        self.init_quest_npc(10, 36, 0, false, 2101, 2103);
        self.init_quest_npc(11, 40, 0, false, 2102, 2103);
        self.init_quest_npc(12, 41, 0, false, 2103, 2103);
        self.init_quest_npc(13, 100, 16, true, 2104, 2103);
        self.init_quest_npc(14, 100, 14, true, 2105, 2103);
        self.init_quest_npc(15, 8, 0, false, 2101, 2104);
        self.init_quest_npc(16, 100, 15, true, 2102, 2104);
        self.init_quest_npc(17, 100, 13, true, 2103, 2104);
        self.init_quest_npc(18, 100, 5, true, 2104, 2104);
        self.init_quest_npc(19, 14, 0, false, 2105, 2104);
        self.init_quest_npc(20, 31, 0, false, 2101, 2105);
        self.init_quest_npc(21, 100, 0, false, 2102, 2105);

        self.mobs[MAX_USER + 22].mode = MOB_PEACE;
        self.mobs[MAX_USER + 22].mob.guild = 10;
        self.mobs[MAX_USER + 22].mob.exp = 1000;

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
            if let Some(wsoa) = self.wq_soa.as_mut() {
                wsoa.sync_from_world(&self.mobs[..=PLAYER_COUNT]);
            }
        }
    }
}

#[inline]
pub(crate) fn with_ctx<R>(
    w: &mut Slice20WorldBuffers,
    data: &Slice20GameData,
    use_soa: bool,
    f: impl FnOnce(&mut WorldQuestContext<'_, '_, '_>) -> R,
) -> R {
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
        guild_info: &mut w.guild_info,
        guild_war: &mut w.guild_war,
        guild_ally: &mut w.guild_ally,
        pista: &mut w.pista,
        charged_guild_list: &w.charged_guild_list,
        tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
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
    let mut qc = WorldQuestContext {
        sess: &mut sess,
        state: &mut w.wq_state,
        wq_soa: if use_soa { w.wq_soa.as_mut() } else { None },
    };
    f(&mut qc)
}
