//! Deterministic world setup matching `legacy_tmsrv_slice15_bench.cpp` bit-for-bit.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::runtime_files::MobMercEntry;
use crate::metrics::rejects::TmRejects;
use crate::packets::copy_cstr_prefix;
use crate::systems::item_handlers_state::{EF_HWORDCOIN, EF_LWORDCOIN, ItemHandlerRuntimeState, MobMercSoA};
use crate::systems::item_spawn_soa::GroundItemSoA;
use crate::systems::session_state::SessionRuntimeState;
use crate::systems::world_event_state::WorldEventState;
use crate::tables::effects::{EF_AMOUNT, EF_KEYID};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_event_tables::STATE_LOCKED;
use crate::tables::{
    MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_MOB_MERC, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, STATE_OPEN, USER_PLAY,
};
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;
pub(crate) const NPC_COUNT: usize = 32;
pub(crate) const PREOCCUPIED_GROUND: usize = 1800;

const DEFAULT_GUILD_TAX: [i32; MAX_GUILDZONE] = [10, 12, 8, 6, 15];
const DEFAULT_CHARGE_GUILD: [i32; MAX_GUILDZONE] = [10, 11, 12, 13, 10];

#[inline]
pub(crate) fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8, e2: u8, v2: u8) -> Item {
    let mut it = Item {
        index,
        ..Item::default()
    };
    it.effects[0].effect = e0;
    it.effects[0].value = v0;
    it.effects[1].effect = e1;
    it.effects[1].value = v1;
    it.effects[2].effect = e2;
    it.effects[2].value = v2;
    it
}

pub(crate) struct Slice15WorldBuffers {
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
    pub mob_merc: Vec<MobMercEntry>,
    pub guild_imposto_id: [usize; MAX_GUILDZONE],
    pub ws: WorldEventState,
    pub session_state: SessionRuntimeState,
    pub item_state: ItemHandlerRuntimeState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub item_soa: Option<GroundItemSoA>,
    pub merc_soa: Option<MobMercSoA>,
    pub rng: W2Rng,
    pub players: [usize; PLAYER_COUNT],
    pub npcs: [usize; NPC_COUNT],
}

impl Slice15WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        let mut hm = HeightMap::new(0, 0, 4096, 4096);
        hm.cells_mut().fill(2);
        let mut players = [0usize; PLAYER_COUNT];
        for (i, p) in players.iter_mut().enumerate() {
            *p = 1 + i * 11;
        }
        let mut npcs = [0usize; NPC_COUNT];
        for (n, dst) in npcs.iter_mut().enumerate() {
            *dst = MAX_USER + 1 + n * 11;
        }
        let mut guild_imposto_id = [0usize; MAX_GUILDZONE];
        for (z, dst) in guild_imposto_id.iter_mut().enumerate() {
            *dst = npcs[20 + z];
        }
        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: hm,
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0u16; 65536],
            guild_ally: vec![0u16; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            mob_merc: vec![MobMercEntry::default(); MAX_MOB_MERC],
            guild_imposto_id,
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            item_state: ItemHandlerRuntimeState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            item_soa: use_soa.then(|| GroundItemSoA::with_capacity(MAX_ITEM)),
            merc_soa: use_soa.then(MobMercSoA::new),
            rng: W2Rng::new(17),
            players,
            npcs,
        }
    }

    fn clear_mob(&mut self, id: usize) {
        if id == 0 || id >= MAX_MOB {
            return;
        }
        let (tx, ty) = (self.mobs[id].target_x, self.mobs[id].target_y);
        if self.mob_grid.get(tx, ty) == id as u16 {
            self.mob_grid.set(tx, ty, 0);
        }
        self.mobs[id] = ServerMob::default();
        if id < MAX_USER {
            self.users[id] = UserSessionView::default();
            self.session_state.ext[id] = Default::default();
        }
    }

    #[inline]
    pub fn spawn_ground_direct(&mut self, id: usize, gx: i32, gy: i32, it: Item) {
        let g = &mut self.ground_items[id];
        g.mode = 1;
        g.state = STATE_OPEN;
        g.pos_x = gx;
        g.pos_y = gy;
        g.item = it;
        self.item_grid.set(gx, gy, id as u16);
        if let Some(soa) = self.item_soa.as_mut() {
            soa.sync_slot(id, &self.ground_items[id]);
        }
    }

    pub fn setup_seed(&mut self, seed: u32, use_soa: bool) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.rejects.reset();
        for i in 0..PLAYER_COUNT {
            self.clear_mob(self.players[i]);
        }
        for i in 0..NPC_COUNT {
            self.clear_mob(self.npcs[i]);
        }
        for g in &mut self.ground_items {
            if g.mode != 0 {
                if self.item_grid.get(g.pos_x, g.pos_y) != 0 {
                    self.item_grid.set(g.pos_x, g.pos_y, 0);
                }
                *g = GroundItem::default();
            }
        }
        self.ws.current_time = 300_000 + seed * 1000;
        self.ws.server_index = 0;
        for (z, gz) in self.ws.guild_zones.iter_mut().enumerate() {
            gz.tax = DEFAULT_GUILD_TAX[z];
            gz.charge_guild = DEFAULT_CHARGE_GUILD[z];
        }
        self.item_state.cfg.is_drop_item = 1;
        self.item_state.cfg.guild_counter = 2048 + (seed % 100) as i32;
        self.item_state.cfg.potion_count = 25;
        self.item_state.cfg.free_exp = if seed.is_multiple_of(2) { -2 } else { 35 };

        for (m, merc) in self.mob_merc.iter_mut().enumerate() {
            *merc = MobMercEntry::default();
            merc.generate_index = 500 + m as i32;
            for c in 0..4 {
                merc.stock[c] = 80;
                merc.max_stock[c] = 100;
                merc.carry[c] = mk_item(911, 0, 0, 0, 0, 0, 0);
            }
            merc.stock[3] = 0;
        }
        for i in 1..=PREOCCUPIED_GROUND {
            let gx = 300 + (i % 60) as i32;
            let gy = 300 + (i / 60) as i32;
            let gi = &mut self.ground_items[i];
            gi.mode = 1;
            gi.pos_x = gx;
            gi.pos_y = gy;
            gi.item = mk_item(911, 0, 0, 0, 0, 0, 0);
            self.item_grid.set(gx, gy, i as u16);
        }
        for g in 0..4 {
            let id = 1810 + g;
            let gx = 2102 + g as i32;
            let gy = 2100;
            let gi = &mut self.ground_items[id];
            gi.mode = 1;
            gi.state = STATE_LOCKED;
            gi.pos_x = gx;
            gi.pos_y = gy;
            gi.item = mk_item(773, EF_KEYID, (1 + (g % 2)) as u8, 0, 0, 0, 0);
            self.item_grid.set(gx, gy, id as u16);
        }

        for i in 0..PLAYER_COUNT {
            let c = self.players[i];
            self.users[c].mode = USER_PLAY;
            self.users[c].sock_active = true;
            self.users[c].ip = 0x0A00_0101 + i as u32;
            self.users[c].coin = 500_000;
            self.session_state.ext[c].slot = (i % 4) as i32;
            self.session_state.ext[c].donate = 40;
            let mut acc_buf = *b"ITM00";
            acc_buf[3] = b'0' + (i / 10) as u8;
            acc_buf[4] = b'0' + (i % 10) as u8;
            let mut name_buf = *b"Trader00";
            name_buf[6] = b'0' + (i / 10) as u8;
            name_buf[7] = b'0' + (i % 10) as u8;
            copy_cstr_prefix(&mut self.users[c].account_name, &acc_buf);
            copy_cstr_prefix(&mut self.mobs[c].mob.mob_name, &name_buf);

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.mob.class = (i % 4) as u8;
            m.mob.current_score.level = if i == 0 { 1050 } else { 220 };
            m.mob.current_score.hp = 3000;
            m.mob.current_score.max_hp = 3000;
            m.mob.current_score.special[2] = 160;
            m.mob.coin = 10_000_000;
            m.mob.guild = if i % 3 == 0 { 10 } else { 12 };
            m.mob.guild_level = if i % 2 == 0 { 9 } else { 1 };
            m.mob.learned_skill[0] = 0x1800;
            m.target_x = 2100 + (i % 6) as i32;
            m.target_y = 2100 + (i / 6) as i32;
            self.mob_grid.set(m.target_x, m.target_y, c as u16);
            m.mob.equip[2] = mk_item(911, 0, 0, 0, 0, 0, 0);
            m.mob.equip[3] = mk_item(911, 0, 0, 0, 0, 0, 0);
            m.mob.carry[0] = mk_item(412, EF_AMOUNT, 50, 0, 0, 0, 0);
            m.mob.carry[1] = mk_item(773, EF_KEYID, 1, 0, 0, 0, 0);
            m.mob.carry[2] = mk_item(911, 0, 0, 0, 0, 0, 0);
            m.mob.carry[3] = mk_item(508, 0, 0, 0, 0, 0, 0);
            m.mob.carry[4] = mk_item(481, 0, 0, 0, 0, 0, 0);
            m.mob.carry[5] = mk_item(3443, EF_KEYID, 1, 0, 0, 0, 0);
            m.mob.carry[6] = mk_item(911, 0, 0, 0, 0, 0, 0);
            self.users[c].cargo[0] = mk_item(911, 0, 0, 0, 0, 0, 0);
            self.users[c].cargo[1] = mk_item(911, 0, 0, 0, 0, 0, 0);
        }

        for n in 0..NPC_COUNT {
            let npc = self.npcs[n];
            let m = &mut self.mobs[npc];
            m.mode = MOB_PEACE;
            m.mob.merchant = if n < 28 { 1 } else { 0 };
            m.mob.guild = 10;
            m.mob.exp = 1000;
            m.generate_index = if n >= 16 { (500 + 115 + (n % 12)) as i32 } else { -1 };
            m.target_x = 2101;
            m.target_y = 2101;
            let mut nbuf = *b"Merchant00";
            nbuf[8] = b'0' + (n / 10) as u8;
            nbuf[9] = b'0' + (n % 10) as u8;
            copy_cstr_prefix(&mut m.mob.mob_name, &nbuf);
            m.mob.carry[0] = mk_item(911, 0, 0, 0, 0, 0, 0);
            m.mob.carry[1] = mk_item(912, 0, 0, 0, 0, 0, 0);
            m.mob.carry[2] = mk_item(508, 0, 0, 0, 0, 0, 0);
            m.mob.carry[3] = mk_item(509, 0, 0, 0, 0, 0, 0);
            m.mob.carry[4] = mk_item(481, 0, 0, 0, 0, 0, 0);
        }

        if use_soa {
            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.sync_from_world(&self.users, &self.mobs);
            }
            if let Some(isoa) = self.item_soa.as_mut() {
                isoa.sync_from_world(&self.ground_items);
            }
            if let Some(msoa) = self.merc_soa.as_mut() {
                msoa.rebuild(&self.mob_merc);
            }
        }
        let _ = (EF_HWORDCOIN, EF_LWORDCOIN);
    }
}
