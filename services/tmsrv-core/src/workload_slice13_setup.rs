//! Slot-scoped pre-allocated workspace and seed initializer for `workload_slice13`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::BroadcastSoA;
use crate::entities::progression::compute_mob_current_score;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::client_state::{ClientMessageContext, ClientRuntimeState};
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::world_event_state::{WorldEventContext, WorldEventSoA, WorldEventState};
use crate::tables::db_message_tables::{MAX_FAIL_ACCOUNT, SKIPCHECKTICK};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::sec_timer_tables::USER_ACCEPT;
use crate::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use crate::tables::{
    MAX_AUTOTRADE, MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_TRADE, MAX_USER, MOB_EMPTY,
    MOB_PEACE, MOB_USER, USER_PLAY,
};
use crate::workload_slice10_data::set_cstr;
use crate::workload_slice13_data::Slice13GameData;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

pub(crate) const SLOTS_COUNT: usize = 90;

pub(crate) struct Slice13Workspace {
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
    pub world_state: WorldEventState,
    pub session_state: SessionRuntimeState,
    pub client_state: ClientRuntimeState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub event_soa: Option<WorldEventSoA>,
    pub session_soa: Option<SessionSoA>,
    pub sock_active: [bool; MAX_USER],
    pub slots: [usize; SLOTS_COUNT],
    pub tracked: Vec<usize>,
    pub rng: W2Rng,
}

impl Slice13Workspace {
    pub fn new(use_soa: bool, base_names: &GuildNameTable) -> Self {
        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        heights.cells_mut().fill(2);
        for y in 2114..=2116 {
            for x in 2114..=2116 {
                let idx = (y as usize) * MAX_GRIDX + (x as usize);
                heights.cells_mut()[idx] = 127;
            }
        }
        let slots: [usize; SLOTS_COUNT] = std::array::from_fn(|k| {
            if k < 80 {
                1 + k * 9
            } else {
                (985 + (k - 80)).min(MAX_USER - 1)
            }
        });
        let mut guild_info = vec![GuildInfo::default(); 65536];
        guild_info[10].clan = 7;
        guild_info[10].citizen = 1;
        guild_info[11].clan = 8;
        guild_info[11].citizen = 2;
        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights,
            rejects: TmRejects::default(),
            guild_names: base_names.clone(),
            guild_info,
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            world_state: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            client_state: ClientRuntimeState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            event_soa: use_soa.then(|| WorldEventSoA::with_capacity(64)),
            session_soa: use_soa.then(SessionSoA::default),
            sock_active: [false; MAX_USER],
            slots,
            tracked: Vec::with_capacity(SLOTS_COUNT + 8),
            rng: W2Rng::new(1),
        }
    }

    pub fn clear_slot(&mut self, id: usize) {
        if id < self.mobs.len() {
            let (tx, ty) = (self.mobs[id].target_x, self.mobs[id].target_y);
            if self.mob_grid.get(tx, ty) == id as u16 {
                self.mob_grid.set(tx, ty, 0);
            }
            self.mobs[id] = ServerMob::default();
        }
        if id < self.users.len() {
            self.users[id] = UserSessionView::default();
            self.session_state.ext[id] = UserSessionExt::default();
            self.sock_active[id] = false;
        }
    }

    pub fn relocate_mob(&mut self, id: usize, nx: i32, ny: i32) {
        let (ox, oy) = (self.mobs[id].target_x, self.mobs[id].target_y);
        if self.mob_grid.get(ox, oy) == id as u16 {
            self.mob_grid.set(ox, oy, 0);
        }
        self.mobs[id].target_x = nx;
        self.mobs[id].target_y = ny;
        self.mobs[id].last_x = nx;
        self.mobs[id].last_y = ny;
        self.mob_grid.set(nx, ny, id as u16);
        if let Some(bsoa) = self.broadcast_soa.as_mut() {
            bsoa.set_pos(id, nx, ny);
        }
    }

    pub fn setup_seed(&mut self, seed: u32, use_soa: bool, data: &Slice13GameData) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        let tracked = std::mem::take(&mut self.tracked);
        for id in tracked {
            self.clear_slot(id);
        }
        self.mob_grid.clear_rect(2096, 2096, 2125, 2125);

        self.session_state.fail_account = [[0; 16]; MAX_FAIL_ACCOUNT];
        self.rejects.reset();
        self.pista = [PistaRoom::default(); 7];
        self.client_state.reset();
        self.session_state.sec_counter = 500 + seed;
        self.session_state.transper_character = 1;
        self.session_state.billing = 0;
        self.session_state.charsel_bill = 0;
        self.session_state.sapphire = 8;

        self.world_state.guild_zones = DEFAULT_GUILD_ZONES;
        self.world_state.guild_zones[0].charge_guild = 10;
        self.world_state.current_time = 200_000 + seed * 1000;
        self.world_state.server_index = 0;
        self.world_state.server_group = 0;
        self.world_state.free_exp = 35;
        self.world_state.newbie_event_server = 0;
        self.world_state.br_state = 1;
        self.world_state.br_item = 1;
        self.world_state.br_grid = (seed % 2) as i32;
        self.world_state.colo_150_limit = 1;
        self.world_state.rvr_state = 1;
        self.world_state.castle_state = 0;

        for k in 0..SLOTS_COUNT {
            self.tracked.push(self.slots[k]);
        }
        for n in 0..4 {
            let npc = MAX_USER + n;
            self.tracked.push(npc);
            self.mobs[npc].mode = MOB_PEACE;
            self.mobs[npc].target_x = 2105 + n as i32;
            self.mobs[npc].target_y = 2105;
            self.mob_grid.set(2105 + n as i32, 2105, npc as u16);
        }

        set_cstr(&mut self.session_state.fail_account[0], b"BANNEDACC");
        set_cstr(&mut self.session_state.fail_account[1], b"BANNEDACC");
        set_cstr(&mut self.session_state.fail_account[2], b"BANNEDACC");

        for k in 0..64 {
            let c = self.slots[k];
            self.users[c].mode = USER_PLAY;
            self.users[c].sock_active = true;
            self.users[c].sock_fd = 2000 + c as i32;
            self.sock_active[c] = true;
            self.users[c].ip = 0x0A00_0001u32 + k as u32;
            self.session_state.ext[c].last_action_tick = SKIPCHECKTICK;
            self.session_state.ext[c].last_illusion_tick = SKIPCHECKTICK;
            self.session_state.ext[c].last_attack_tick = SKIPCHECKTICK;
            self.session_state.ext[c].trade_opponent_id = 0;
            self.session_state.ext[c].trade_carry_pos = [-1; MAX_TRADE];
            self.users[c].auto_trade_carry_pos = [-1; MAX_AUTOTRADE];
            let d0 = b'0' + (k / 10) as u8;
            let d1 = b'0' + (k % 10) as u8;
            set_cstr(&mut self.users[c].account_name, &[b'A', b'C', b'C', d0, d1]);
            set_cstr(&mut self.mobs[c].mob.mob_name, &[b'H', b'e', b'r', b'o', d0, d1]);
            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.mob.class = (k % 4) as u8;
            m.mob.base_score.level = 150;
            m.mob.current_score.level = 150;
            m.mob.base_score.str_stat = 200;
            m.mob.base_score.int_stat = 200;
            m.mob.base_score.dex_stat = 200;
            m.mob.base_score.con_stat = 200;
            m.mob.base_score.max_hp = 3000;
            m.mob.base_score.hp = 2500;
            m.mob.current_score.max_hp = 3000;
            m.mob.current_score.hp = 2500;
            m.mob.base_score.max_mp = 2000;
            m.mob.base_score.mp = 1500;
            m.mob.current_score.max_mp = 2000;
            m.mob.current_score.mp = 1500;
            m.mob.base_score.attack_run = 0x36;
            m.mob.current_score.attack_run = 0x36;
            m.mob.home_town_x = 2100;
            m.mob.home_town_y = 2100;
            m.mob.guild = if k.is_multiple_of(2) { 10 } else { 11 };
            m.mob.clan = if k.is_multiple_of(2) { 7 } else { 8 };
            m.mob.score_bonus = 800;
            m.mob.special_bonus = 100;
            m.mob.skill_bonus = 500;
            m.mob.coin = 100_000_000;
            m.mob.learned_skill[0] = if k % 4 == 3 { 0x0000_007F } else { 0 };
            m.extra.class_master = CLASS_MASTER_MORTAL;

            let px = 2100 + ((k % 8) as i32) * 2;
            let py = 2100 + ((k / 8) as i32) * 2;
            m.target_x = px;
            m.target_y = py;
            m.last_x = px;
            m.last_y = py;
            self.mob_grid.set(px, py, c as u16);
            compute_mob_current_score(&mut self.mobs[c], c, &mut self.users, &[], &data.items, use_soa);
            self.mobs[c].mob.current_score.hp = 2500;
            self.mobs[c].mob.current_score.mp = 1500;
        }

        for k in 64..80 {
            let c = self.slots[k];
            self.users[c].sock_active = true;
            self.users[c].sock_fd = 2000 + c as i32;
            self.sock_active[c] = true;
            self.users[c].ip = 0xC0A8_0101u32 + (k - 64) as u32;
            self.users[c].mode = if k < 72 { USER_ACCEPT } else { 11 };
            self.mobs[c].mode = MOB_EMPTY;
            let d0 = b'0' + ((k - 64) / 10) as u8;
            let d1 = b'0' + ((k - 64) % 10) as u8;
            set_cstr(&mut self.users[c].account_name, &[b'L', b'O', b'G', b'I', b'N', d0, d1]);
            set_cstr(
                &mut self.mobs[c].mob.mob_name,
                &[b'S', b'e', b'l', b'M', b'o', b'b', d0, d1],
            );
            self.session_state.ext[c].sel_char.score[0].level = 120;
            self.session_state.ext[c].sel_char.score[1].level = 10;
        }

        if use_soa {
            if let Some(bsoa) = self.broadcast_soa.as_mut() {
                bsoa.active_play_ids.clear();
                for &c in &self.slots {
                    bsoa.update_slot(c, &self.users[c], &self.mobs[c]);
                }
            }
            if let Some(ssoa) = self.session_soa.as_mut() {
                for &c in &self.slots {
                    ssoa.update_slot_from_world(c, &self.users, &self.mobs, &self.session_state.ext);
                }
            }
        }
    }

    pub fn with_ctx<R>(
        &mut self,
        data: &Slice13GameData,
        use_soa: bool,
        f: impl FnOnce(&mut ClientMessageContext<'_, '_, '_>) -> R,
    ) -> R {
        let mut world = WorldEventContext {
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
            state: &mut self.world_state,
            broadcast_soa: self.broadcast_soa.as_mut(),
            event_soa: self.event_soa.as_mut(),
            rng: &mut self.rng,
            use_soa,
        };
        let mut sess = SessionContext {
            world: &mut world,
            attr: &data.attr,
            spells: &data.spells,
            session: &mut self.session_state,
            soa: self.session_soa.as_mut(),
        };
        let mut ctx = ClientMessageContext {
            sess: &mut sess,
            client: &mut self.client_state,
        };
        f(&mut ctx)
    }
}
