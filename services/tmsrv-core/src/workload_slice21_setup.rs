//! Deterministic world & 17 Kingdom/Special NPC setup matching `legacy_tmsrv_slice21_bench.cpp`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::quest_ext_soa::QuestExtSoA;
use crate::systems::quest_ext_state::{QuestExtConfig, QuestExtContext};
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::world_event_state::{WorldEventContext, WorldEventState};
use crate::systems::world_quest_soa::WorldQuestSoA;
use crate::systems::world_quest_state::{WorldQuestContext, WorldQuestRuntimeState};
use crate::tables::effects::EF_GRADE0;
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, USER_PLAY};
use crate::workload_slice20_setup::fmt_two_digits;
use crate::workload_slice21_data::Slice21GameData;
use crate::workload_slice21_sink::Slice21BenchSink;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 20;
pub(crate) const NPC_SLOTS: usize = 32;

pub(crate) struct Slice21WorldBuffers {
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
    pub ext_cfg: QuestExtConfig,
    pub session_soa: Option<SessionSoA>,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub wq_soa: Option<WorldQuestSoA>,
    pub ext_soa: Option<QuestExtSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice21WorldBuffers {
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
            ext_cfg: QuestExtConfig::default(),
            session_soa: use_soa.then(|| SessionSoA::with_capacity(MAX_USER)),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            wq_soa: use_soa.then(WorldQuestSoA::new),
            ext_soa: use_soa.then(QuestExtSoA::new),
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn init_quest_npc(
        &mut self,
        offset: usize,
        merc: u8,
        grade: u8,
        with_grade: bool,
        clan: i8,
        cls: u8,
        x: i32,
        y: i32,
    ) {
        let idx = MAX_USER + offset;
        let m = &mut self.mobs[idx];
        m.mode = MOB_PEACE;
        m.mob.merchant = merc;
        m.mob.clan = clan;
        m.mob.class = cls;
        if with_grade {
            m.mob.equip[0].index = 100;
            m.mob.equip[0].effects[0].effect = EF_GRADE0;
            m.mob.equip[0].effects[0].value = grade;
        }
        m.target_x = x;
        m.target_y = y;
        self.mob_grid.set(x, y, idx as u16);
        let mut nbuf = [0u8; 8];
        fmt_two_digits(&mut nbuf, b"KNpc", offset);
        m.mob.mob_name[..6].copy_from_slice(&nbuf[..6]);
    }

    #[inline(never)]
    pub fn setup_seed(&mut self, _sink: &mut Slice21BenchSink, data: &Slice21GameData, seed: u32, use_soa: bool) {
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
        for (g, info) in self.guild_info.iter_mut().enumerate().take(11).skip(1) {
            *info = GuildInfo {
                clan: if g.is_multiple_of(2) { 7 } else { 8 },
                fame: 100,
                ..GuildInfo::default()
            };
        }
        self.pista = [PistaRoom::default(); 7];
        self.ws = WorldEventState::default();
        self.ws.current_time = 100_000;
        self.rejects = TmRejects::default();
        self.ext_cfg = QuestExtConfig {
            sapphire: if seed.is_multiple_of(2) { 8 } else { 16 },
            stat_sapphire: 30,
            kibita_soul: false,
            wall_unix_secs: 1_700_000_000 + i64::from(seed) * 86_400,
            tz_offset_secs: 0,
            treasure: data.treasure,
        };

        let mut acc = [0u8; 8];
        let mut hname = [0u8; 8];
        for c in 1..=PLAYER_COUNT {
            let (px, py) = (2100 + (c % 5) as i32, 2100 + (c / 5) as i32);
            let u = &mut self.users[c];
            u.mode = USER_PLAY;
            u.sock_fd = 100 + c as i32;
            u.sock_active = true;
            fmt_two_digits(&mut acc, b"QK", c);
            u.account_name[..4].copy_from_slice(&acc[..4]);
            u.ip = 0x7f00_0000 + c as u32;
            self.session_state.ext[c].slot = (c % 4) as i32;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut hname, b"Hero", c);
            m.mob.mob_name[..6].copy_from_slice(&hname[..6]);
            m.mob.class = (c % 4) as u8;
            m.mob.clan = if c.is_multiple_of(2) { 7 } else { 8 };
            m.mob.coin = 100_000_000;
            m.mob.guild = ((c % 10) + 1) as u16;
            m.mob.guild_level = 9;
            m.mob.base_score.level = 320;
            m.mob.base_score.str_stat = 120;
            m.mob.base_score.int_stat = 120;
            m.mob.base_score.dex_stat = 120;
            m.mob.base_score.con_stat = 120;
            m.mob.base_score.special = [60; 4];
            m.mob.current_score = m.mob.base_score;
            m.mob.current_score.hp = 2000;
            m.mob.current_score.max_hp = 2000;
            m.extra.class_master = CLASS_MASTER_MORTAL;
            m.extra.mortal_face = (c % 4) as i16;
        }

        self.init_quest_npc(0, 14, 0, false, 7, 0, 2101, 2101);
        self.init_quest_npc(1, 15, 0, false, 8, 0, 2102, 2101);
        self.init_quest_npc(2, 26, 0, false, 0, 0, 2103, 2101);
        self.init_quest_npc(3, 76, 0, false, 0, 0, 2104, 2101);
        self.init_quest_npc(4, 72, 0, false, 0, 0, 2105, 2101);
        self.init_quest_npc(5, 62, 0, false, 0, 0, 2101, 2102);
        self.init_quest_npc(6, 4, 0, false, 0, 0, 2102, 2102);
        self.init_quest_npc(7, 11, 0, false, 0, 0, 2103, 2102);
        self.init_quest_npc(8, 68, 0, false, 0, 0, 2104, 2102);
        self.init_quest_npc(9, 31, 0, false, 0, 0, 2105, 2102);
        self.init_quest_npc(10, 19, 0, false, 0, 2, 2101, 2103);
        self.init_quest_npc(11, 78, 0, false, 0, 0, 2102, 2103);
        self.init_quest_npc(12, 120, 0, false, 0, 0, 2103, 2103);
        self.mobs[MAX_USER + 12].mob.short_skill = [44, 45, 255, 255];
        self.init_quest_npc(13, 100, 8, true, 0, 0, 2104, 2103);
        self.mobs[MAX_USER + 13].mob.carry[0].index = 4110;
        self.mobs[MAX_USER + 13].mob.carry[1].index = 3989;
        self.init_quest_npc(14, 74, 0, false, 0, 0, 2105, 2103);
        self.init_quest_npc(15, 100, 22, true, 0, 0, 2101, 2104);
        self.init_quest_npc(16, 100, 30, true, 0, 0, 2102, 2104);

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
            if let Some(esoa) = self.ext_soa.as_mut() {
                for (c, mob) in self.mobs.iter().enumerate().take(PLAYER_COUNT + 1).skip(1) {
                    esoa.sync_carry(c, &mob.mob.carry);
                }
            }
        }
    }
}

#[inline]
pub(crate) fn with_ext_ctx<R>(
    w: &mut Slice21WorldBuffers,
    data: &Slice21GameData,
    use_soa: bool,
    f: impl FnOnce(&mut QuestExtContext<'_, '_, '_, '_>) -> R,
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
    let mut ext_ctx = QuestExtContext {
        wq: &mut qc,
        cfg: &w.ext_cfg,
        ext_soa: if use_soa { w.ext_soa.as_mut() } else { None },
    };
    f(&mut ext_ctx)
}
