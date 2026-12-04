//! Deterministic arena setup matching `legacy_tmsrv_slice14_bench.cpp` for 100/100 parity.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;

use crate::dispatch::BroadcastSoA;
use crate::entities::progression::compute_mob_current_score;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::attack_state::{AttackNpcSoA, AttackRuntimeState};
use crate::systems::session_state::SessionRuntimeState;
use crate::systems::world_event_state::WorldEventState;
use crate::tables::db_message_tables::SKIPCHECKTICK;
use crate::tables::item_tables::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, RSV_CAST, RSV_DRAIN, RSV_FROST};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::{MAX_GUILDZONE, MAX_MOB, MAX_SERVER, MAX_USER, MOB_COMBAT, MOB_PEACE, MOB_USER, USER_PLAY};
use crate::workload_slice14_data::Slice14GameData;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;
pub(crate) const NPC_COUNT: usize = 960;

pub(crate) struct Slice14WorldBuffers {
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
    pub attack_state: AttackRuntimeState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub npc_soa: Option<AttackNpcSoA>,
    pub rng: W2Rng,
    pub players: [usize; PLAYER_COUNT],
    pub npcs: [usize; NPC_COUNT],
}

impl Slice14WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        let mut hm = HeightMap::new(0, 0, 4096, 4096);
        hm.cells_mut().fill(2);
        let mut guild_war = vec![0u16; 65536];
        guild_war[10] = 12;
        guild_war[12] = 10;
        let mut players = [0usize; PLAYER_COUNT];
        for (i, p) in players.iter_mut().enumerate() {
            *p = 1 + i * 11;
        }
        let mut npcs = [0usize; NPC_COUNT];
        for (n, dst) in npcs.iter_mut().enumerate() {
            *dst = MAX_USER + 1 + n * 11;
        }
        let ws = WorldEventState::default();

        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); 8],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: hm,
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war,
            guild_ally: vec![0u16; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws,
            session_state: SessionRuntimeState::default(),
            attack_state: AttackRuntimeState::default(),
            broadcast_soa: if use_soa {
                Some(BroadcastSoA::with_capacity(MAX_USER))
            } else {
                None
            },
            npc_soa: if use_soa { Some(AttackNpcSoA::new()) } else { None },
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

    pub fn setup_seed(&mut self, data: &Slice14GameData, seed: u32, use_soa: bool) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        for i in 0..PLAYER_COUNT {
            self.clear_mob(self.players[i]);
        }
        for n in 0..NPC_COUNT {
            self.clear_mob(self.npcs[n]);
        }
        self.item_grid.set(1000, 1000, 0);
        self.ground_items[1] = GroundItem::default();

        self.ws.current_time = 300_000 + seed * 1000;
        self.session_state.sec_counter = 600 + seed;
        self.attack_state.cfg.current_weather = (seed % 3) as i32;
        self.attack_state.cfg.double_mode = (seed % 2) as i32;
        self.attack_state.cfg.local_server = (seed % 2) as i32;
        self.ws.rvr_state = 0;
        self.ws.castle_state = 0;
        self.attack_state.cfg.g_torre_state = 0;
        self.ws.newbie_event_server = 0;
        self.ws.br_state = i32::from(seed.is_multiple_of(3));
        self.ws.br_item = self.ws.br_state;

        for (i, &c) in self.players.iter().enumerate() {
            let u = &mut self.users[c];
            u.mode = USER_PLAY;
            u.sock_active = true;
            u.ip = 0x0A00_0101u32.wrapping_add(i as u32);
            u.range = 12;
            u.req_hp = 2500;
            u.req_mp = 2000;
            let d1 = b'0' + (i / 10) as u8;
            let d0 = b'0' + (i % 10) as u8;
            u.account_name[..5].copy_from_slice(&[b'A', b'T', b'K', d1, d0]);
            self.session_state.ext[c].last_attack_tick = SKIPCHECKTICK;

            let m = &mut self.mobs[c];
            m.mob.mob_name[..10].copy_from_slice(&[b'A', b't', b't', b'a', b'c', b'k', b'e', b'r', d1, d0]);
            m.mode = MOB_USER;
            m.mob.class = (i % 4) as u8;
            m.mob.base_score.level = 150;
            m.mob.current_score.level = 150;
            m.mob.base_score.str_stat = 400;
            m.mob.base_score.int_stat = 400;
            m.mob.base_score.dex_stat = 300;
            m.mob.base_score.con_stat = 300;
            m.mob.base_score.special = [120; 4];
            m.mob.current_score.special = [120; 4];
            m.mob.base_score.damage = 550;
            m.mob.current_score.damage = 550;
            m.mob.base_score.ac = 200;
            m.mob.current_score.ac = 200;
            m.mob.base_score.max_hp = 5000;
            m.mob.current_score.max_hp = 5000;
            m.mob.base_score.hp = 4000;
            m.mob.current_score.hp = 4000;
            m.mob.base_score.max_mp = 4000;
            m.mob.current_score.max_mp = 4000;
            m.mob.base_score.mp = 3500;
            m.mob.current_score.mp = 3500;
            m.mob.base_score.attack_run = 0x56;
            m.mob.current_score.attack_run = 0x56;
            m.mob.critical = 25;
            m.mob.coin = 500_000;
            m.mob.learned_skill[0] = u32::MAX;
            m.mob.rsv = RSV_CAST | RSV_FROST | RSV_DRAIN | 0x40;
            m.extra.class_master = if i % 3 == 0 {
                CLASS_MASTER_CELESTIAL
            } else {
                CLASS_MASTER_MORTAL
            };
            m.extra.hold = 1234;
            m.weapon_damage = 180;
            m.force_damage = if i % 4 == 0 { 45 } else { 0 };
            m.pvp_damage = if i % 5 == 0 { 15 } else { 0 };
            m.force_mob_damage = 60;
            m.hp_abs = if i % 2 == 0 { 20 } else { 0 };
            m.parry = 120;
            m.reflect_damage = if i % 3 == 0 { 30 } else { 0 };
            m.reflect_pvp = if i % 3 == 0 { 10 } else { 0 };
            m.mob.guild = match i % 3 {
                0 => 10,
                1 => 11,
                _ => 12,
            };
            m.mob.clan = if i % 2 == 0 { 7 } else { 8 };
            if i % 4 == 1 {
                m.mob.equip[14].index = 2365;
                let hp_b = 500i16.to_le_bytes();
                m.mob.equip[14].effects[0].effect = hp_b[0];
                m.mob.equip[14].effects[0].value = hp_b[1];
                m.affect[0].kind = 18;
                m.affect[0].time = 100;
            }
            if i % 5 == 2 {
                m.mob.equip[13].index = 786;
                m.mob.equip[13].effects[0].value = 4;
            }
            if i % 6 == 0 {
                m.affect[1].kind = 28;
                m.affect[2].kind = 24;
                m.affect[3].kind = 19;
                m.affect[4].kind = 3;
            }
            let px = 1000 + (i as i32 % 6) * 2;
            let py = 1000 + (i as i32 / 6) * 2;
            m.target_x = px;
            m.target_y = py;
            m.last_x = px;
            m.last_y = py;
            self.mob_grid.set(px, py, c as u16);

            compute_mob_current_score(m, c, self.users.as_mut_slice(), &[], &data.items, use_soa);
            let m = &mut self.mobs[c];
            m.mob.current_score.hp = 4000;
            m.mob.current_score.mp = 3500;
            m.mob.current_score.max_hp = 5000;
            m.mob.current_score.max_mp = 4000;
        }

        for (n, &npc) in self.npcs.iter().enumerate() {
            let m = &mut self.mobs[npc];
            m.mode = if n % 3 == 0 { MOB_COMBAT } else { MOB_PEACE };
            if n % 3 == 0 {
                m.current_target = self.players[n % PLAYER_COUNT] as i16;
            }
            m.mob.base_score.level = 120;
            m.mob.current_score.level = 120;
            m.mob.base_score.max_hp = 6000;
            m.mob.current_score.max_hp = 6000;
            m.mob.base_score.hp = 5000;
            m.mob.current_score.hp = 5000;
            m.mob.base_score.ac = 120;
            m.mob.current_score.ac = 120;
            m.mob.clan = if n % 20 == 0 { 4 } else { 0 };
            if n == 5 {
                m.generate_index = crate::tables::spawn_tables::GTORRE as i32;
                m.mob.guild = 12;
            }
            let nx = 1001 + (n as i32 % 12);
            let ny = 1001 + ((n as i32 / 12) % 8);
            m.target_x = nx;
            m.target_y = ny;
            if self.mob_grid.get(nx, ny) == 0 {
                self.mob_grid.set(nx, ny, npc as u16);
            }
        }

        self.ground_items[1].item.index = 746;
        self.item_grid.set(1000, 1000, 1);

        if let Some(soa) = self.broadcast_soa.as_mut() {
            soa.sync_from_world(&self.users, &self.mobs);
        }
        if let Some(nsoa) = self.npc_soa.as_mut() {
            nsoa.rebuild(&self.mobs);
        }
    }
}
