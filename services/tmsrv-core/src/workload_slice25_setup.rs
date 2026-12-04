//! Deterministic world, 24-player, 128-NPC, and gate setup matching `legacy_tmsrv_slice25_bench.cpp`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::imple_soa::ImpleSoA;
use crate::systems::imple_state::{ImpleContext, ImpleRuntimeState, KEFRA_BOSS, STATE_OPEN};
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::world_event_state::{WorldEventContext, WorldEventState};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_tables::NEXT_LEVEL;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER, USER_PLAY};
use crate::workload_slice20_setup::fmt_two_digits;
use crate::workload_slice25_data::Slice25GameData;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;

fn copy_name(dst: &mut [u8], src: &[u8]) {
    dst.fill(0);
    let n = src.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&src[..n]);
}

pub(crate) struct Slice25WorldBuffers {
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
    pub imple_state: ImpleRuntimeState,
    pub session_soa: Option<SessionSoA>,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub imple_soa: Option<ImpleSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice25WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 64],
            guild_war: vec![0; 64],
            guild_ally: vec![0; 64],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0i32; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            imple_state: ImpleRuntimeState::default(),
            session_soa: use_soa.then(|| SessionSoA::with_capacity(MAX_USER)),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            imple_soa: use_soa.then(ImpleSoA::new),
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    pub fn setup_seed_world(&mut self, seed: u32, use_soa: bool) {
        self.seed_rng = seed.wrapping_add(0x9e37_79b9);
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.ws = WorldEventState {
            current_time: 100_000,
            server_index: 1,
            server_group: 0,
            guild_day: 3,
            guild_hour: 20,
            newbie_hour: 20,
            week_mode: 4,
            force_week_mode: -1,
            rvr_hour: 20,
            ..WorldEventState::default()
        };
        self.session_state.current_weather = 0;
        self.session_state.kefra_live = 1;
        self.imple_state = ImpleRuntimeState::default();
        self.imple_state.config.billing = 0;
        self.imple_state.config.dead_point = 1;
        self.imple_state.config.guild_board = 77;
        self.imple_state.config.kefra_live = 1;
        self.imple_state.config.is_drop_item = 1;

        self.mob_grid.clear_rect(2095, 2095, 2160, 2140);
        for c in 0..32 {
            self.mobs[c] = ServerMob::default();
            self.users[c] = UserSessionView::default();
            self.session_state.ext[c] = UserSessionExt::default();
        }
        for i in 0..8 {
            self.mobs[MAX_USER + i] = ServerMob::default();
        }
        for k in 0..128usize {
            let id = MAX_USER + 20 + k * 90;
            if id < MAX_MOB {
                self.mobs[id] = ServerMob::default();
            }
        }
        self.ground_items[1] = GroundItem::default();
        self.ground_items[45] = GroundItem::default();
        self.ground_items[3712] = GroundItem::default();

        self.charged_guild_list = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        self.charged_guild_list[0][0] = 10;
        self.charged_guild_list[0][1] = 20;
        self.charged_guild_list[0][2] = 30;
        for (g, info) in self.guild_info.iter_mut().enumerate().take(33).skip(1) {
            *info = GuildInfo::default();
            info.fame = (g * 10) as i16;
        }

        for c in 1..=PLAYER_COUNT {
            let px = 2100 + (c as i32 % 6);
            let py = 2100 + (c as i32 / 6);
            self.users[c].mode = USER_PLAY;
            self.users[c].sock_active = true;
            self.users[c].ip = 0x7f00_0001u32 + c as u32;
            match c {
                1 => copy_name(&mut self.users[c].account_name, b"VERBANSKI"),
                2 => copy_name(&mut self.users[c].account_name, b"MATEUS654"),
                3 => copy_name(&mut self.users[c].account_name, b"PTR0X"),
                _ => fmt_two_digits(&mut self.users[c].account_name, b"ACC_", c),
            }
            self.users[c].req_hp = 2000;
            self.users[c].req_mp = 1200;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            m.leader = 0;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut m.mob.mob_name, b"GMPlayer", c);
            m.mob.class = (c % 4) as u8;
            m.mob.guild = if c <= 12 { (10 * ((c % 3) + 1)) as u16 } else { 0 };
            m.mob.guild_level = if c.is_multiple_of(4) && m.mob.guild > 0 { 9 } else { 0 };
            let lv = match c {
                1 => 1008,
                2 => 1003,
                3 => 1002,
                4 => 1001,
                _ => 120 + c,
            };
            m.mob.base_score.level = lv as i16;
            m.mob.base_score.hp = 2000;
            m.mob.base_score.max_hp = 2000;
            m.mob.base_score.mp = 1200;
            m.mob.base_score.max_mp = 1200;
            m.mob.base_score.str_stat = 200;
            m.mob.base_score.int_stat = 150;
            m.mob.base_score.dex_stat = 120;
            m.mob.base_score.con_stat = 180;
            m.mob.current_score = m.mob.base_score;
            m.mob.equip[0].index = 1 + (c % 4) as i16;
            m.mob.equip[1].index = 1200;
            m.mob.equip[2].index = 1201;
            m.mob.carry[0].index = 412;
            m.mob.exp = NEXT_LEVEL[lv.min(399)];
        }

        const MOB_NAMES: [&[u8]; 4] = [b"Tauron", b"Kefra Boss", b"Armia Guard", b"Shop Keeper"];
        for k in 0..128usize {
            let id = MAX_USER + 20 + k * 90;
            if id >= MAX_MOB {
                break;
            }
            let nx = 2110 + (k as i32 % 16);
            let ny = 2110 + (k as i32 / 16);
            let m = &mut self.mobs[id];
            m.mode = MOB_COMBAT;
            m.target_x = nx;
            m.target_y = ny;
            self.mob_grid.set(nx, ny, id as u16);
            copy_name(&mut m.mob.mob_name, MOB_NAMES[k % 4]);
            m.generate_index = if k < 4 { KEFRA_BOSS } else { 10 + (k % 20) as i32 };
            m.mob.base_score.level = 150;
            m.mob.base_score.hp = 5000;
            m.mob.base_score.max_hp = 5000;
            m.mob.current_score = m.mob.base_score;
            m.mob.exp = 50_000;
        }

        self.ground_items[1].mode = 1;
        self.ground_items[1].item.index = 786;
        self.ground_items[1].pos_x = 2102;
        self.ground_items[1].pos_y = 2102;
        self.ground_items[1].state = STATE_OPEN;
        self.ground_items[1].height = 10;

        self.ground_items[45].mode = 1;
        self.ground_items[45].item.index = 787;
        self.ground_items[45].pos_x = 2105;
        self.ground_items[45].pos_y = 2105;
        self.ground_items[45].state = STATE_OPEN;

        self.ground_items[3712].mode = 1;
        self.ground_items[3712].item.index = 4143;
        self.ground_items[3712].pos_x = 2101;
        self.ground_items[3712].pos_y = 2101;
        self.ground_items[3712].state = STATE_OPEN;

        if use_soa {
            if let Some(ssoa) = self.session_soa.as_mut() {
                ssoa.sync_from_world(&self.users[..32], &self.mobs[..32], &self.session_state.ext[..32]);
            }
            if let Some(bsoa) = self.broadcast_soa.as_mut() {
                bsoa.sync_from_world(&self.users[..32], &self.mobs[..32]);
            }
            if let Some(isoa) = self.imple_soa.as_mut() {
                isoa.sync_from_world(&self.users, &self.mobs, &self.ground_items);
            }
        }
    }
}

#[inline]
pub(crate) fn with_imple_ctx<R>(
    w: &mut Slice25WorldBuffers,
    data: &Slice25GameData,
    use_soa: bool,
    f: impl FnOnce(&mut ImpleContext<'_, '_, '_>) -> R,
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
    let mut ctx = ImpleContext {
        sess: &mut sess,
        imple: &mut w.imple_state,
        soa: if use_soa { w.imple_soa.as_mut() } else { None },
    };
    f(&mut ctx)
}
