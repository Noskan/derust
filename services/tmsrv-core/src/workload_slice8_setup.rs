//! Reusable pre-allocated simulation state, seed reset, and helpers for `workload_slice8`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};

use crate::dispatch::{BroadcastSoA, DispatchWorld};
use crate::entities::{GroundItem, MobPosSoA, ServerMob, UserSessionView};
use crate::metrics::rejects::TmRejects;
use crate::systems::mob_killed::mob_killed;
use crate::systems::mob_killed_state::{EventDropConfig, MobKilledContext, MobKilledWorldState};
use crate::systems::sim_soa::SimTickSoA;
use crate::systems::spawn_soa::{CastleZakumState, NpcGenRuntime, SpawnContext, SpawnSoA, WarTowerState};
use crate::tables::effects::EF_KEYID;
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_tables::NEXT_LEVEL;
use crate::tables::{
    KILL_MARK, MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_USER, MOB_COMBAT, MOB_EMPTY, MOB_USER,
    USER_PLAY,
};
use crate::workload_slice8_data::{Slice8GameData, mk_item, set_cstr};
use crate::workload_slice8_sink::BenchSink;
use crate::world::grid::{ItemGrid, MobGrid};

pub(crate) struct Slice8Workspace {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub rejects: TmRejects,
    pub npc_gen: Vec<NpcGenRuntime>,
    pub guild_info: Vec<GuildInfo>,
    pub guild_war: Vec<u16>,
    pub guild_imposto_id: Vec<usize>,
    pub war_tower: WarTowerState,
    pub castle_zakum: CastleZakumState,
    pub state: MobKilledWorldState,
    pub rng: W2Rng,
    pub br_state: i32,
    pub rvr_state: i32,
    pub castle_state: i32,
    pub newbie_event_server: i32,
    pub empty_mob_cursor: usize,
    pub sock_active: [bool; MAX_USER],
    pub broadcast_soa: Option<BroadcastSoA>,
    pub mob_pos_soa: Option<MobPosSoA>,
    pub sim_soa: Option<SimTickSoA>,
    pub spawn_soa: Option<SpawnSoA>,
    pub player_slots: [usize; 16],
    pub npc_slots: [usize; 64],
}

impl Slice8Workspace {
    pub fn new(data: &Slice8GameData, use_soa: bool) -> Self {
        let castle_zakum = CastleZakumState {
            quests: data.castle_quests.clone(),
            ..Default::default()
        };
        let mobs = vec![ServerMob::default(); MAX_MOB];
        let mob_pos_soa = use_soa.then(|| MobPosSoA::from_mobs(&mobs));
        Self {
            mobs,
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            rejects: TmRejects::new(),
            npc_gen: data.base_npc_gen.clone(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_imposto_id: vec![0; MAX_GUILDZONE],
            war_tower: WarTowerState::default(),
            castle_zakum,
            state: MobKilledWorldState::default(),
            rng: W2Rng::new(0),
            br_state: 0,
            rvr_state: 0,
            castle_state: 1,
            newbie_event_server: 0,
            empty_mob_cursor: MAX_USER,
            sock_active: [false; MAX_USER],
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            mob_pos_soa,
            sim_soa: use_soa.then(|| SimTickSoA::with_capacity(MAX_MOB)),
            spawn_soa: use_soa.then(|| SpawnSoA::with_capacity(MAX_MOB)),
            player_slots: std::array::from_fn(|k| 1 + k * 10),
            npc_slots: std::array::from_fn(|k| MAX_USER + k * 37),
        }
    }

    fn reset_mob(&mut self, i: usize) {
        let (tx, ty) = (self.mobs[i].target_x, self.mobs[i].target_y);
        if (0..MAX_GRIDX as i32).contains(&tx) && (0..MAX_GRIDY as i32).contains(&ty) {
            self.mob_grid.set(tx, ty, 0);
        }
        self.mobs[i] = ServerMob::default();
        if let Some(ps) = self.mob_pos_soa.as_mut() {
            ps.sync_slot(i, &self.mobs[i]);
        }
    }

    pub fn setup_seed_world(&mut self, seed: u32, use_soa: bool) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.users.fill(UserSessionView::default());
        self.sock_active.fill(false);
        self.ground_items.fill(GroundItem::default());
        self.guild_war.fill(0);
        self.guild_imposto_id.fill(0);
        self.state.water_clear1 = [[0; 10]; 3];
        self.state.pista = [PistaRoom::default(); 7];
        self.castle_zakum.party = [0; 13];
        self.castle_zakum.leader_name = [0; 16];
        for &(x0, y0, x1, y1) in &[
            (2100, 1700, 2660, 2130),
            (2335, 3895, 2396, 3956),
            (1015, 1910, 1295, 2185),
            (1024, 128, 1408, 384),
            (190, 145, 245, 235),
            (775, 3590, 895, 3700),
            (3340, 1070, 3455, 1650),
        ] {
            self.mob_grid.clear_rect(x0, y0, x1, y1);
        }
        for x in 2200..2300 {
            self.item_grid.set(x, 1800, 0);
        }
        for &s in &self.player_slots.clone() {
            self.reset_mob(s);
        }
        for &s in &self.npc_slots.clone() {
            self.reset_mob(s);
        }
        for rt in &mut self.npc_gen {
            rt.entry.current_num_mob = 0;
        }
        if let Some(sp) = self.spawn_soa.as_ref() {
            let dirty: Vec<usize> = sp
                .active_npcs
                .iter()
                .chain(&sp.rvr_tower_slots)
                .chain(&sp.gtorre_slots)
                .map(|&id| usize::from(id))
                .collect();
            for i in dirty {
                if self.mobs[i].mode != MOB_EMPTY || self.mobs[i].generate_index != 0 {
                    self.reset_mob(i);
                }
            }
        } else {
            for i in MAX_USER..MAX_MOB {
                if self.mobs[i].mode != MOB_EMPTY
                    || self.mobs[i].generate_index != 0
                    || self.mobs[i].mob.mob_name[0] != 0
                    || self.mobs[i].target_x != 0
                {
                    self.reset_mob(i);
                }
            }
        }
        if use_soa && let Some(sp) = self.spawn_soa.as_mut() {
            sp.reset_empty(MAX_MOB);
        }
        for (g, info) in self.guild_info.iter_mut().enumerate().take(64) {
            *info = GuildInfo::default();
            info.fame = (10 + g) as i16;
        }
        self.guild_war[10] = 11;
        self.guild_war[11] = 10;

        for k in 0..16 {
            let i = self.player_slots[k];
            let u = &mut self.users[i];
            u.mode = USER_PLAY;
            u.sock_active = true;
            u.ip = 0x7F00_0001u32 + k as u32;
            set_cstr(&mut u.account_name, format!("acc{k:02}").as_bytes());
            self.sock_active[i] = true;

            let m = &mut self.mobs[i];
            set_cstr(&mut m.mob.mob_name, format!("Hero{k:02}").as_bytes());
            m.mode = MOB_USER;
            m.mob.class = (k % 4) as u8;
            m.mob.clan = if k % 2 == 0 { 7 } else { 8 };
            m.mob.guild = if k == 5 { 0 } else { (10 + (k % 4)) as u16 };
            m.mob.base_score.level = (40 + k * 20) as i16;
            m.mob.base_score.max_hp = 20_000;
            m.mob.base_score.hp = 15_000;
            m.mob.current_score = m.mob.base_score;
            m.mob.current_score.special[2] = 200;
            m.mob.rsv = 4;
            m.extra.class_master = if k % 3 == 0 {
                CLASS_MASTER_MORTAL
            } else if k % 3 == 1 {
                CLASS_MASTER_ARCH
            } else {
                CLASS_MASTER_CELESTIAL
            };
            m.extra.hold = if k % 3 == 0 { 500 } else { 0 };
            m.extra.day_log_year_day = if k % 2 == 0 { 0 } else { 5 };
            m.extra.mortal_quests[1] = 1;
            m.exp_bonus = 25;
            m.drop_bonus = 50;
            m.mob.exp = NEXT_LEVEL[m.mob.base_score.level as usize] + 50_000;
            m.mob.coin = if k == 15 { 1_999_999_900 } else { 10_000 };
            m.mob.carry[KILL_MARK].effects[0].effect = 70;
            m.target_x = 2210 + (k as i32) * 2;
            m.target_y = 1800 + (k % 4) as i32;
            m.last_x = m.target_x;
            m.last_y = m.target_y;
            self.mob_grid.set(m.target_x, m.target_y, i as u16);
        }
        let lead = self.player_slots[0];
        for slot_m in 1..=4 {
            let member = self.player_slots[slot_m];
            self.mobs[lead].party_list[slot_m - 1] = member as i16;
            self.mobs[member].leader = lead as i32;
        }
        self.mobs[lead].party_list[4] = (MAX_USER + 150) as i16;

        self.war_tower.gtorre_state = 2;
        self.war_tower.gtorre_guild = 10;
        self.war_tower.newbie_event_server = i32::from(seed.is_multiple_of(3));
        self.newbie_event_server = self.war_tower.newbie_event_server;
        self.castle_state = 1;
        self.rvr_state = 0;
        self.br_state = 0;
        self.empty_mob_cursor = MAX_USER + ((seed.wrapping_mul(137)) as usize % (MAX_MOB - MAX_USER - 400));

        self.castle_zakum.clear = 0;
        self.castle_zakum.level = 0;
        self.castle_zakum.time = 60;
        self.state.rvr_bonus = 7;
        self.state.rvr_blue_point = 0;
        self.state.rvr_red_point = 0;
        self.state.kefra_live = 0;
        self.state.dead_point = 1;
        self.state.double_mode = i32::from(seed.is_multiple_of(2));
        self.state.test_server = i32::from(seed.is_multiple_of(5));
        self.state.local_server = i32::from(seed.is_multiple_of(7));
        self.state.live_tower = [1; 3];
        self.state.kingdom1_clear = 0;
        self.state.kingdom2_clear = 0;
        self.state.carta_time = 0;
        self.state.carta_sala = 0;
        self.state.current_yday = 0;
        self.state.empty_mob = self.empty_mob_cursor as i32;
        self.state.ev = EventDropConfig {
            notice: 1,
            start_index: 1,
            end_index: 500,
            current_index: 10,
            rate: 2,
            item: 419,
            indexed: i32::from(seed.is_multiple_of(2)),
            enabled: 1,
        };
        if use_soa {
            if let Some(ps) = self.mob_pos_soa.as_mut() {
                for &i in &self.player_slots {
                    ps.sync_slot(i, &self.mobs[i]);
                }
            }
            if let Some(b) = self.broadcast_soa.as_mut() {
                b.sync_from_world(&self.users, &self.mobs);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn place_mob_with_carry(
    ws: &mut Slice8Workspace,
    slot: usize,
    gen_idx: i32,
    x: i32,
    y: i32,
    face: i16,
    hp: i32,
    level: i16,
    exp: i64,
    coin: i32,
) {
    let (ox, oy) = (ws.mobs[slot].target_x, ws.mobs[slot].target_y);
    if (0..MAX_GRIDX as i32).contains(&ox) && (0..MAX_GRIDY as i32).contains(&oy) {
        ws.mob_grid.set(ox, oy, 0);
    }
    let mut m = ServerMob {
        mode: MOB_COMBAT,
        generate_index: gen_idx,
        target_x: x,
        target_y: y,
        ..Default::default()
    };
    set_cstr(&mut m.mob.mob_name, format!("Mob{gen_idx:04}").as_bytes());
    m.mob.clan = 1;
    m.mob.exp = exp;
    m.mob.coin = coin;
    m.mob.equip[0] = mk_item(face, 0, 0, 0, 0, 0, 0);
    m.mob.base_score.level = level;
    m.mob.base_score.max_hp = hp;
    m.mob.base_score.hp = hp;
    m.mob.current_score = m.mob.base_score;
    m.mob.carry[0] = mk_item(412, 0, 0, 0, 0, 0, 0);
    m.mob.carry[8] = mk_item(419, 0, 0, 0, 0, 0, 0);
    m.mob.carry[9] = mk_item(773, EF_KEYID, 12, 0, 0, 0, 0);
    m.mob.carry[11] = mk_item(420, 0, 0, 0, 0, 0, 0);
    m.mob.carry[25] = mk_item(454, 0, 0, 0, 0, 0, 0);
    m.mob.carry[60] = mk_item(413, 0, 0, 0, 0, 0, 0);
    if let Some(ps) = ws.mob_pos_soa.as_mut() {
        ps.sync_slot(slot, &m);
    }
    ws.mobs[slot] = m;
    ws.mob_grid.set(x, y, slot as u16);
    if gen_idx >= 0 && (gen_idx as usize) < ws.npc_gen.len() {
        ws.npc_gen[gen_idx as usize].entry.current_num_mob += 1;
        if let Some(sp) = ws.spawn_soa.as_mut() {
            sp.set_gen_count(gen_idx as usize, ws.npc_gen[gen_idx as usize].entry.current_num_mob);
        }
    }
    if let Some(sp) = ws.spawn_soa.as_mut() {
        sp.mark_spawned(slot, gen_idx);
    }
}

pub(crate) fn call_mob_killed(
    ws: &mut Slice8Workspace,
    data: &Slice8GameData,
    sink: &mut BenchSink<'_>,
    target: usize,
    conn: usize,
    px: i32,
    py: i32,
) {
    let mut world = DispatchWorld {
        mobs: &mut ws.mobs,
        users: &mut ws.users,
        ground_items: &mut ws.ground_items,
        mob_grid: &mut ws.mob_grid,
        item_grid: &mut ws.item_grid,
        heights: &data.heights,
        soa: ws.broadcast_soa.as_mut(),
        item_list: &data.items,
        lang: &data.lang,
        guild_names: &data.guild_names,
        rejects: &mut ws.rejects,
        guild_zones_tax_charge: &data.guild_zones_tax_charge,
        charged_guild_list: &data.charged_guild_list,
        guild_war: &ws.guild_war,
        guild_ally: &data.guild_ally,
        pista4_leaders: [0; 3],
        summon_max_hp: &data.summon_max_hp,
        npc_gen_resists: &[],
        current_time: 123_456,
        now_secs: 1_735_689_600,
        server_index: 0,
        server_group: 0,
        br_state: ws.br_state,
        rvr_state: ws.rvr_state,
        castle_state: ws.castle_state,
        g_torre_state: ws.war_tower.gtorre_state,
        current_weather: 0,
        newbie_event_server: ws.newbie_event_server,
    };
    let mut spawn_ctx = SpawnContext {
        world: &mut world,
        attr: &data.attr,
        spells: &data.spells,
        summon_table: &data.summon_table,
        npc_gen: &mut ws.npc_gen,
        mob_merc: &data.mob_merc,
        guild_info: &mut ws.guild_info,
        guild_imposto_id: &mut ws.guild_imposto_id,
        empty_mob_cursor: &mut ws.empty_mob_cursor,
        war_tower: &mut ws.war_tower,
        castle_zakum: &mut ws.castle_zakum,
        sec_counter: 1000,
        br_state: ws.br_state,
        rvr_state: ws.rvr_state,
        mob_pos_soa: ws.mob_pos_soa.as_mut(),
        sim_soa: ws.sim_soa.as_mut(),
        spawn_soa: ws.spawn_soa.as_mut(),
        rng: &mut ws.rng,
    };
    let mut mk_ctx = MobKilledContext {
        spawn: &mut spawn_ctx,
        state: &mut ws.state,
    };
    mob_killed(&mut mk_ctx, sink, target, conn, px, py);
    ws.rvr_state = mk_ctx.spawn.rvr_state;
}
