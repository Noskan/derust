//! Pre-allocated workspace and per-seed setup for `workload_slice11`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::npc_gen::NpcGenEntry;
use crate::loaders::runtime_files::MobMercEntry;
use crate::loaders::world_tables::InitItemEntry;
use crate::metrics::rejects::TmRejects;
use crate::systems::sec_timer_state::{SecTimerContext, SecTimerSoA, SecTimerState};
use crate::systems::world_event_state::{WorldEventContext, WorldEventSoA, WorldEventState};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::sec_timer_tables::USER_ACCEPT;
use crate::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use crate::tables::{
    MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_INITITEM, MAX_ITEM, MAX_MOB, MAX_MOB_MERC, MAX_SERVER, MAX_USER,
    MOB_COMBAT, MOB_USER, STATE_OPEN, USER_PLAY,
};
use crate::workload_slice10_data::set_cstr;
use crate::workload_slice11_data::Slice11GameData;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

const K_COORDS: [[i32; 2]; 16] = [
    [3350, 1622],
    [3362, 1574],
    [3385, 1555],
    [3414, 1575],
    [3428, 1196],
    [3380, 1176],
    [3360, 1224],
    [3400, 1236],
    [1180, 200],
    [1050, 300],
    [1300, 300],
    [2400, 2100],
    [2615, 1710],
    [1060, 2120],
    [1220, 1955],
    [3440, 1290],
];

pub(crate) struct Slice11Workspace {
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
    pub timer_state: SecTimerState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub event_soa: Option<WorldEventSoA>,
    pub timer_soa: Option<SecTimerSoA>,
    pub sock_active: [bool; MAX_USER],
    pub player_slots: [usize; 48],
    pub npc_slots: [usize; 40],
    pub rng: W2Rng,
}

impl Slice11Workspace {
    pub fn new(use_soa: bool) -> Self {
        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        heights.cells_mut().fill(2);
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
            world_state: WorldEventState::default(),
            timer_state: SecTimerState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            event_soa: use_soa.then(|| WorldEventSoA::with_capacity(64)),
            timer_soa: use_soa.then(|| SecTimerSoA::with_capacity(64, 32)),
            sock_active: [false; MAX_USER],
            player_slots: std::array::from_fn(|k| 1 + k * 17),
            npc_slots: std::array::from_fn(|k| MAX_USER + k * 29),
            rng: W2Rng::new(1),
        }
    }

    pub fn setup_seed_world(&mut self, seed: u32, use_soa: bool) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.rejects = TmRejects::default();
        self.sock_active.fill(false);

        self.mob_grid.clear();
        self.item_grid.clear();
        for &i in &self.player_slots {
            self.users[i] = UserSessionView::default();
            self.mobs[i] = ServerMob::default();
        }
        for &id in &self.npc_slots {
            self.mobs[id] = ServerMob::default();
        }
        self.ground_items[17..26].fill(GroundItem::default());
        self.pista = [PistaRoom::default(); 7];

        self.world_state = WorldEventState {
            guild_zones: DEFAULT_GUILD_ZONES,
            castle_server: 0,
            br_state: 2,
            br_mod: if seed.is_multiple_of(2) { 7 } else { 10 },
            br_item: 412,
            colo_state: 0,
            week_mode: 0,
            force_week_mode: -1,
            ranking_time: 12,
            ranking_progress: 1,
            ranking1: 1,
            ranking2: 11,
            num_server_in_group: 2,
            current_time: 100_000,
            ..WorldEventState::default()
        };

        self.timer_state = SecTimerState {
            bill_server_addr: "127.0.0.1".to_owned(),
            bill_server_port: 18_000,
            local_ip: 0x0100_007F,
            db_sock_active: true,
            db_sock_pending_send: true,
            g_hour: 10,
            last_log_day: 1,
            last_chat_log_day: 1,
            last_item_log_day: 1,
            dungeon_event: 1,
            kefra_live: 1,
            pista_rune: [
                [401, 402, 403, 404, 405, 0, 0, 0, 0, 0],
                [411, 412, 413, 414, 415, 0, 0, 0, 0, 0],
                [421, 422, 423, 424, 425, 0, 0, 0, 0, 0],
                [431, 432, 433, 434, 435, 0, 0, 0, 0, 0],
                [441, 442, 443, 444, 445, 0, 0, 0, 0, 0],
                [451, 452, 453, 454, 455, 0, 0, 0, 0, 0],
                [461, 462, 463, 464, 465, 0, 0, 0, 0, 0],
            ],
            mob_merc: vec![MobMercEntry::default(); MAX_MOB_MERC],
            npc_gen: vec![NpcGenEntry::default(); 24],
            init_items: vec![InitItemEntry::default(); MAX_INITITEM],
            dw_init_item: 26,
            ..SecTimerState::default()
        };

        for (k, &i) in self.player_slots.iter().enumerate() {
            let u = &mut self.users[i];
            u.mode = if k == 46 { USER_ACCEPT } else { USER_PLAY };
            u.sock_active = true;
            self.sock_active[i] = true;
            u.sock_fd = 100 + i as i32;
            u.send_pos = if k % 3 == 0 { 32 } else { 0 };
            u.req_hp = 2800;
            u.req_mp = 1900;
            u.last_receive_time = if k == 45 { -800 } else { 0 };
            u.accept_sec = 0;
            u.trade_mode = i32::from(k % 5 == 0);
            u.unk_2728 = i32::from(k % 4 == 0);
            set_cstr(&mut u.account_name, format!("s11_{k:02}").as_bytes());
            set_cstr(&mut self.mobs[i].mob.mob_name, format!("Tick{k:02}").as_bytes());

            let m = &mut self.mobs[i];
            m.mode = MOB_USER;
            m.extra.class_master = if k % 3 == 0 {
                CLASS_MASTER_CELESTIAL
            } else {
                CLASS_MASTER_MORTAL
            };
            m.mob.base_score.level = 50 + (((k as u32 * 17 + seed) % 200) as i16);
            m.mob.current_score.level = m.mob.base_score.level;
            m.mob.current_score.max_hp = 3000;
            m.mob.current_score.hp = if k % 6 == 0 { 400 } else { 2500 };
            m.mob.current_score.max_mp = 2000;
            m.mob.current_score.mp = 300;
            m.quest_flag = (k % 2) as i32;
            m.mob.guild = 1 + (k % 4) as u16;
            m.mob.equip[14].index = 3981;
            m.mob.equip[14].effects[0].value = 1;
            m.mob.equip[14].effects[1].value = 1;
            m.mob.equip[14].effects[2].value = 25;
            m.mob.equip[13].index = 3901;
            m.mob.equip[13].effects[2].value = 2;
            if k < 10 {
                m.mob.carry[0].index = 4032;
            }
            let (cx, cy) = if k < 16 {
                (K_COORDS[k][0], K_COORDS[k][1])
            } else {
                (3400 + ((k as i32) % 12) * 4, 1500 + ((k as i32) % 8) * 16)
            };
            m.target_x = cx;
            m.target_y = cy;
            self.mob_grid.set(cx, cy, i as u16);
        }

        let (p0, p1, p4) = (self.player_slots[0], self.player_slots[1], self.player_slots[4]);
        self.pista[1].party[0].leader_id = p0 as i16;
        self.pista[1].party[0].leader_name = self.mobs[p0].mob.mob_name;
        self.pista[1].party[0].mob_count = 12;
        self.pista[3].party[1].leader_id = p1 as i16;
        self.pista[3].party[1].leader_name = self.mobs[p1].mob.mob_name;
        self.pista[3].party[1].mob_count = 9;
        self.pista[5].party[0].leader_id = p4 as i16;
        self.pista[5].party[0].leader_name = self.mobs[p4].mob.mob_name;

        for (k, &id) in self.npc_slots.iter().enumerate() {
            let m = &mut self.mobs[id];
            m.mode = MOB_COMBAT;
            m.target_x = 3350 + ((k as i32) % 10) * 10;
            m.target_y = 1200 + ((k as i32) % 4) * 30;
            self.mob_grid.set(m.target_x, m.target_y, id as u16);
        }

        for k in 0..12usize {
            self.timer_state.mob_merc[k].generate_index = 500 + k as i32;
            self.timer_state.mob_merc[k].renew_time = 30;
            self.timer_state.mob_merc[k].reborn_time = 45;
            self.timer_state.mob_merc[k].max_stock[0] = 10 + k as i16;
        }
        for g in 17..26usize {
            self.timer_state.init_items[g].pos_x = 2100 + g as i16;
            self.timer_state.init_items[g].pos_y = 2100;
            self.item_grid.set(2100 + g as i32, 2100, g as u16);
            self.ground_items[g].item.index = 359;
            self.ground_items[g].state = STATE_OPEN;
            self.ground_items[g].delay = (g % 2) as i32;
        }
        for g in 0..24usize {
            self.timer_state.npc_gen[g].minute_generate = if g < 8 {
                2
            } else if g < 16 {
                600
            } else {
                3900
            };
        }

        if use_soa {
            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.sync_from_world(&self.users, &self.mobs[..MAX_USER]);
            }
            if let Some(es) = self.event_soa.as_mut() {
                es.sync_from_mobs(&self.mobs);
            }
            if let Some(ts) = self.timer_soa.as_mut() {
                ts.sync_from_world(
                    &self.users,
                    &self.mobs,
                    &self.timer_state.mob_merc,
                    &self.timer_state.npc_gen,
                );
            }
        }
    }

    pub fn with_ctx<R>(
        &mut self,
        data: &Slice11GameData,
        use_soa: bool,
        f: impl FnOnce(&mut SecTimerContext<'_, '_>) -> R,
    ) -> R {
        let mut wctx = WorldEventContext {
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
            broadcast_soa: if use_soa { self.broadcast_soa.as_mut() } else { None },
            event_soa: if use_soa { self.event_soa.as_mut() } else { None },
            rng: &mut self.rng,
            use_soa,
        };
        let mut sctx = SecTimerContext {
            world: &mut wctx,
            state: &mut self.timer_state,
            soa: if use_soa { self.timer_soa.as_mut() } else { None },
        };
        f(&mut sctx)
    }
}
