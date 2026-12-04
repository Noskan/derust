//! Pre-allocated world buffers and per-seed initializer for `workload_slice9`.

use dbsrv_core::prng::W2Rng;

use crate::dispatch::{BroadcastSoA, DispatchWorld};
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::metrics::rejects::TmRejects;
use crate::systems::item_spawn_soa::{GroundItemSoA, ItemSpawnContext, ItemSpawnSink, ItemSpawnState};
use crate::tables::effects::EF_SANC;
use crate::tables::item_spawn_tables::USER_SELCHAR;
use crate::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_USER, STATE_OPEN, USER_PLAY,
};
use crate::workload_slice9_data::{Slice9GameData, mk_item, set_cstr};
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

use dbsrv_core::protocol::CLASS_MASTER_SCELESTIAL;

/// Reused world buffers across seeds to match C++ static globals' zero per-seed heap churn.
pub(crate) struct Slice9Workspace {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub rejects: TmRejects,
    pub state: ItemSpawnState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub item_soa: Option<GroundItemSoA>,
    pub sock_active: [bool; MAX_USER],
    pub player_slots: [usize; 16],
    pub guild_zones: [(i32, i32, i32); MAX_GUILDZONE],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
    pub rng: W2Rng,
}

impl Slice9Workspace {
    pub fn new(use_soa: bool) -> Self {
        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        fill_patch_i8(&mut heights, 2100, 1750, 2350, 1950, 2);
        Self {
            mobs: vec![ServerMob::default(); MAX_USER],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights,
            rejects: TmRejects::default(),
            state: ItemSpawnState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            item_soa: use_soa.then(|| GroundItemSoA::with_capacity(MAX_ITEM)),
            sock_active: [false; MAX_USER],
            player_slots: std::array::from_fn(|k| 1 + k * 10),
            guild_zones: [(0, 0, 0); MAX_GUILDZONE],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            rng: W2Rng::new(1),
        }
    }

    pub fn setup_seed_world(&mut self, seed: u32, use_soa: bool) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.rejects = TmRejects::default();
        self.sock_active.fill(false);

        // Reset mutated patches without scanning full 4096x4096 grids every seed.
        fill_patch_i8(&mut self.heights, 2100, 1750, 2350, 1950, 2);
        self.mob_grid.clear_rect(2100, 1750, 2350, 1950);
        clear_item_rect(&mut self.item_grid, 2100, 1750, 2350, 1950);
        clear_item_rect(&mut self.item_grid, 1750, 2100, 1950, 2350);

        self.ground_items[..800].fill(GroundItem::default());
        self.state = ItemSpawnState {
            item_count: 100 + (seed % 200) as i32,
            dw_init_item: 10,
            bonus_diag: Default::default(),
        };

        for (i, gi) in self.ground_items.iter_mut().enumerate().take(501).skip(1) {
            *gi = GroundItem {
                mode: 2,
                pos_x: 2110 + (i as i32 % 10),
                pos_y: 1760 + (i as i32 / 10),
                state: STATE_OPEN,
                grid_charge: i as i32 % 5,
                rotate: i as i32 % 4,
                item: mk_item(359, 0, 0, 0, 0, 0, 0),
                ..GroundItem::default()
            };
        }

        for k in 0..16 {
            let i = self.player_slots[k];
            self.users[i] = UserSessionView::default();
            self.mobs[i] = ServerMob::default();
            self.users[i].mode = if k == 15 { USER_SELCHAR } else { USER_PLAY };
            self.users[i].sock_active = true;
            self.sock_active[i] = true;
            self.users[i].ip = 0x7F00_0001u32 + k as u32;
            set_cstr(&mut self.users[i].account_name, format!("acc{k:02}").as_bytes());
            set_cstr(&mut self.mobs[i].mob.mob_name, format!("Hero{k:02}").as_bytes());

            let m = &mut self.mobs[i];
            m.mode = MOB_USER;
            m.mob.class = (k % 4) as u8;
            m.mob.base_score.level = if k < 4 {
                29
            } else if k < 8 {
                84
            } else if k < 12 {
                120
            } else {
                199
            };
            m.mob.base_score.str_stat = if k % 4 == 0 { 200 } else { 100 };
            m.mob.base_score.int_stat = if k % 4 == 1 { 200 } else { 100 };
            m.mob.base_score.dex_stat = if k % 4 == 2 { 200 } else { 100 };
            m.mob.current_score = m.mob.base_score;
            m.extra.class_master = if k >= 8 { CLASS_MASTER_SCELESTIAL } else { 0 };
            m.mob.equip[1] = mk_item(62, EF_SANC, 3, 0, 0, 0, 0);
            m.target_x = 2210 + (k as i32) * 2;
            m.target_y = 1800;
            m.last_x = m.target_x;
            m.last_y = m.target_y;
            self.mob_grid.set(m.target_x, m.target_y, i as u16);
        }

        if use_soa {
            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.sync_from_world(&self.users, &self.mobs);
            }
            if let Some(item_soa) = self.item_soa.as_mut() {
                item_soa.sync_from_world(&self.ground_items);
            }
        }
    }

    pub fn with_ctx<R>(
        &mut self,
        data: &Slice9GameData,
        use_soa: bool,
        f: impl FnOnce(&mut ItemSpawnContext<'_, '_>) -> R,
    ) -> R {
        let mut world = DispatchWorld {
            mobs: &mut self.mobs,
            users: &mut self.users,
            ground_items: &mut self.ground_items,
            mob_grid: &mut self.mob_grid,
            item_grid: &mut self.item_grid,
            heights: &self.heights,
            soa: if use_soa { self.broadcast_soa.as_mut() } else { None },
            item_list: &data.items,
            lang: &data.lang,
            guild_names: &data.guild_names,
            rejects: &mut self.rejects,
            guild_zones_tax_charge: &self.guild_zones,
            charged_guild_list: &self.charged_guild_list,
            guild_war: &self.guild_war,
            guild_ally: &self.guild_ally,
            pista4_leaders: [0; 3],
            summon_max_hp: &[],
            npc_gen_resists: &[],
            current_time: 123_456,
            now_secs: 1_735_689_600,
            server_index: 0,
            server_group: 0,
            br_state: 0,
            rvr_state: 0,
            castle_state: 0,
            g_torre_state: 0,
            current_weather: 0,
            newbie_event_server: 0,
        };
        let mut ctx = ItemSpawnContext {
            world: &mut world,
            level_items: &data.level_items,
            state: &mut self.state,
            item_soa: if use_soa { self.item_soa.as_mut() } else { None },
            rng: &mut self.rng,
            use_soa,
        };
        f(&mut ctx)
    }

    pub fn call_update_world_item(
        &mut self,
        data: &Slice9GameData,
        sink: &mut dyn ItemSpawnSink,
        gate: usize,
        state: i32,
    ) -> (i32, i32, i32) {
        let mut h = 0i32;
        let ok = crate::systems::item_spawn::update_world_item(
            &mut self.ground_items,
            &mut self.heights,
            &data.items,
            sink,
            gate,
            state,
            &mut h,
        );
        (ok, h, self.ground_items[gate].state)
    }
}

fn clear_item_rect(grid: &mut ItemGrid, x0: i32, y0: i32, x1: i32, y1: i32) {
    for y in y0..y1 {
        for x in x0..x1 {
            grid.set(x, y, 0);
        }
    }
}

fn fill_patch_i8(heights: &mut HeightMap, x0: usize, y0: usize, x1: usize, y1: usize, val: i8) {
    let width = heights.width as usize;
    let cells = heights.cells_mut();
    for y in y0..y1 {
        let row = y * width;
        cells[row + x0..row + x1].fill(val);
    }
}
