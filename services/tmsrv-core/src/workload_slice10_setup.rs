//! Pre-allocated world buffers and per-seed initializer for `workload_slice10`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::world_event_state::{WorldEventContext, WorldEventSoA, WorldEventState};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_event_tables::{DEFAULT_GUILD_ZONES, STATE_LOCKED};
use crate::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_USER, STATE_OPEN,
    USER_PLAY,
};
use crate::workload_slice10_data::{Slice10GameData, populate_seed_guild_names, set_cstr};
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

const K_COORDS: [(i32, i32); 24] = [
    (2100, 2100),
    (2110, 2105),
    (2500, 1710),
    (2520, 1720),
    (1080, 1710),
    (1090, 1720),
    (1124, 1708),
    (1050, 1690),
    (210, 220),
    (215, 222),
    (205, 155),
    (210, 158),
    (2620, 1720),
    (2630, 1730),
    (2570, 1700),
    (2572, 1704),
    (160, 4040),
    (165, 4045),
    (155, 4035),
    (170, 4050),
    (180, 180),
    (190, 190),
    (148, 220),
    (150, 155),
];

/// Reused world buffers across seeds to match C++ static globals' zero per-seed heap churn.
pub(crate) struct Slice10Workspace {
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
    pub state: WorldEventState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub event_soa: Option<WorldEventSoA>,
    pub sock_active: [bool; MAX_USER],
    pub player_slots: [usize; 24],
    pub npc_slots: [usize; 40],
    pub rng: W2Rng,
}

impl Slice10Workspace {
    pub fn new(use_soa: bool) -> Self {
        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        for &(x0, y0, x1, y1) in &[
            (120, 120, 260, 260),
            (1030, 1670, 1150, 1770),
            (2050, 2030, 2180, 2170),
            (2560, 1680, 2665, 1770),
            (135, 4000, 200, 4090),
        ] {
            fill_patch_i8(&mut heights, x0, y0, x1, y1, 2);
        }
        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights,
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            state: WorldEventState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            event_soa: use_soa.then(|| WorldEventSoA::with_capacity(64)),
            sock_active: [false; MAX_USER],
            player_slots: std::array::from_fn(|k| 1 + k * 10),
            npc_slots: std::array::from_fn(|k| MAX_USER + k * 23),
            rng: W2Rng::new(1),
        }
    }

    pub fn setup_seed_world(&mut self, seed: u32, use_soa: bool) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.rejects = TmRejects::default();
        self.sock_active.fill(false);

        for &i in &self.player_slots {
            self.users[i] = UserSessionView::default();
            self.mobs[i] = ServerMob::default();
        }
        for &id in &self.npc_slots {
            self.mobs[id] = ServerMob::default();
        }
        self.ground_items[..45].fill(GroundItem::default());
        self.mob_grid.clear_rect(120, 120, 260, 260);
        self.mob_grid.clear_rect(1030, 1670, 1150, 1770);
        self.mob_grid.clear_rect(2050, 2030, 2180, 2170);
        self.mob_grid.clear_rect(2560, 1680, 2665, 1770);
        self.mob_grid.clear_rect(135, 4000, 200, 4090);

        self.guild_info[..20].fill(GuildInfo::default());
        self.guild_war[..20].fill(0);
        self.guild_ally[..20].fill(0);
        self.pista = [PistaRoom::default(); 7];
        populate_seed_guild_names(&mut self.guild_names);

        self.state = WorldEventState {
            guild_zones: DEFAULT_GUILD_ZONES,
            castle_server: 1,
            br_item: 412,
            guild_day: 3,
            week_mode: 0,
            colo_state: 0,
            ..WorldEventState::default()
        };
        for (g, info) in self.guild_info.iter_mut().enumerate().take(17).skip(1) {
            info.fame = 300 + (g as i16) * 50;
            info.sub1 = 10 + g as i8;
        }
        self.state.guild_zones[0].charge_guild = 1;
        self.state.guild_zones[1].charge_guild = 2;
        self.state.guild_zones[2].charge_guild = 1;
        self.state.guild_zones[4].charge_guild = 1;
        self.state.guild_zones[4].charge_clan = 7;

        for (k, &(kx, ky)) in K_COORDS.iter().enumerate() {
            let i = self.player_slots[k];
            self.users[i].mode = USER_PLAY;
            self.users[i].sock_active = true;
            self.sock_active[i] = true;
            self.users[i].ip = 0x7F00_0001u32 + k as u32;
            self.users[i].only_trade = i32::from(k == 23);
            set_cstr(&mut self.users[i].account_name, format!("acc{k:02}").as_bytes());
            set_cstr(&mut self.mobs[i].mob.mob_name, format!("Hero{k:02}").as_bytes());

            let m = &mut self.mobs[i];
            m.mode = MOB_USER;
            m.mob.guild = 1 + (k % 4) as u16;
            m.mob.guild_level = if k < 4 {
                9
            } else if k < 8 {
                6
            } else {
                1
            };
            m.extra.citizen = 1;
            m.extra.class_master = if k % 2 == 0 {
                CLASS_MASTER_MORTAL
            } else {
                CLASS_MASTER_ARCH
            };
            m.mob.current_score.level = 20 + (((k as u32 * 37 + seed) % 300) as i16);
            m.mob.current_score.max_hp = 3000;
            m.mob.current_score.hp = if k % 7 == 0 {
                500
            } else if k % 9 == 0 {
                0
            } else {
                2500
            };
            m.mob.base_score = m.mob.current_score;
            m.mob.clan = ((k % 3) + 6) as i8;
            m.mob.merchant = ((k % 3) << 6) as u8;
            m.target_x = kx;
            m.target_y = ky;
            self.mob_grid.set(kx, ky, i as u16);
        }

        let (p0, p1, p2) = (self.player_slots[0], self.player_slots[1], self.player_slots[2]);
        self.mobs[p0].party_list[0] = p1 as i16;
        self.mobs[p0].party_list[1] = p2 as i16;
        self.mobs[p1].leader = p0 as i32;
        self.mobs[p2].leader = p0 as i32;

        let (l0, l1) = (self.player_slots[16], self.player_slots[17]);
        self.pista[4].party[0].leader_id = l0 as i16;
        self.pista[4].party[0].leader_name = self.mobs[l0].mob.mob_name;
        self.pista[4].party[1].leader_id = l1 as i16;
        self.pista[4].party[1].leader_name = self.mobs[l1].mob.mob_name;

        for (g, gi) in self.ground_items.iter_mut().enumerate().take(40).skip(1) {
            *gi = GroundItem {
                mode: 2,
                state: if g % 2 == 0 { STATE_OPEN } else { STATE_LOCKED - 1 },
                pos_x: 2100 + g as i32,
                pos_y: 2100,
                ..GroundItem::default()
            };
            gi.item.index = if g == 36 { 420 } else { 359 };
        }

        for (k, &id) in self.npc_slots.iter().enumerate() {
            let m = &mut self.mobs[id];
            m.mode = MOB_COMBAT;
            m.mob.current_score.hp = 1000;
            m.generate_index = if k < 12 { (k % 8) as i32 } else { 100 + k as i32 };
            if (12..20).contains(&k) {
                m.mob.equip[0].index = 219;
            }
            m.target_x = if k >= 20 { 2060 } else { 1060 };
            m.target_y = if k >= 20 { 2060 } else { 1700 };
        }

        if use_soa {
            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.sync_from_world(&self.users, &self.mobs[..MAX_USER]);
            }
            if let Some(es) = self.event_soa.as_mut() {
                es.sync_from_mobs(&self.mobs);
            }
        }
    }

    pub fn with_ctx<R>(
        &mut self,
        data: &Slice10GameData,
        use_soa: bool,
        f: impl FnOnce(&mut WorldEventContext<'_>) -> R,
    ) -> R {
        let mut ctx = WorldEventContext {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            item_list: &data.items,
            lang: &data.lang,
            guild_names: &mut self.guild_names,
            rejects: &mut self.rejects,
            guild_info: &mut self.guild_info,
            guild_war: &mut self.guild_war,
            guild_ally: &mut self.guild_ally,
            pista: &mut self.pista,
            charged_guild_list: &self.charged_guild_list,
            tax_charge_scratch: [(0, 0, 0); MAX_GUILDZONE],
            state: &mut self.state,
            broadcast_soa: if use_soa { self.broadcast_soa.as_mut() } else { None },
            event_soa: if use_soa { self.event_soa.as_mut() } else { None },
            rng: &mut self.rng,
            use_soa,
        };
        f(&mut ctx)
    }
}

fn fill_patch_i8(heights: &mut HeightMap, x0: usize, y0: usize, x1: usize, y1: usize, val: i8) {
    let w = heights.width as usize;
    let cells = heights.cells_mut();
    for y in y0..y1 {
        let row = y * w;
        cells[row + x0..row + x1].fill(val);
    }
}
