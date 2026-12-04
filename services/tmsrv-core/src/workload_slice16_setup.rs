//! Deterministic world setup matching `legacy_tmsrv_slice16_bench.cpp` bit-for-bit.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::session_state::SessionRuntimeState;
use crate::systems::trade_state::{TradeRuntimeState, TradeSlotSoA};
use crate::systems::world_event_state::WorldEventState;
use crate::tables::effects::{EF_AMOUNT, EF_WDAY, EF_WMONTH, EF_YEAR};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, USER_PLAY};
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;
const DEFAULT_GUILD_TAX: [i32; MAX_GUILDZONE] = [10, 12, 8, 6, 15];
const DEFAULT_CHARGE_GUILD: [i32; MAX_GUILDZONE] = [10, 11, 12, 13, 10];
const ZONE_VX1: [i32; MAX_GUILDZONE] = [2052, 2432, 2448, 3605, 1036];
const ZONE_VY1: [i32; MAX_GUILDZONE] = [2052, 1672, 1966, 3090, 1700];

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
pub(crate) fn mk_item(idx: i16, e0: u8, v0: u8, e1: u8, v1: u8, e2: u8, v2: u8) -> Item {
    let mut it = Item {
        index: idx,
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

#[inline]
fn fmt_two_digits(dst: &mut [u8], prefix: &[u8], val: usize) {
    dst.fill(0);
    let n = prefix.len();
    dst[..n].copy_from_slice(prefix);
    dst[n] = b'0' + (val / 10) as u8;
    dst[n + 1] = b'0' + (val % 10) as u8;
}

pub(crate) struct Slice16WorldBuffers {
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
    pub guild_imposto_id: [usize; MAX_GUILDZONE],
    pub ws: WorldEventState,
    pub session_state: SessionRuntimeState,
    pub trade_state: TradeRuntimeState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub slot_soa: Option<TradeSlotSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice16WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        let mut hm = HeightMap::new(0, 0, 4096, 4096);
        hm.cells_mut().fill(2);
        let user_cap = 36;
        Self {
            mobs: vec![ServerMob::default(); MAX_USER + 32],
            users: vec![UserSessionView::default(); user_cap],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: hm,
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_imposto_id: [0; MAX_GUILDZONE],
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            trade_state: TradeRuntimeState::with_capacity(user_cap),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(user_cap)),
            slot_soa: use_soa.then(|| TradeSlotSoA::with_capacity(user_cap)),
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    pub fn setup_seed(&mut self, seed: u32) {
        self.seed_rng = seed.wrapping_add(0x9e37_79b9);
        self.ws.current_time = 100_000;
        self.ws.server_index = 0;
        self.ws.server_group = 0;
        self.ws.newbie_event_server = i32::from(!seed.is_multiple_of(5));
        self.trade_state.cfg.g_week = i32::from(seed.is_multiple_of(2));

        for c in 1..=PLAYER_COUNT {
            if self.mobs[c].mode != 0 {
                self.mob_grid.set(self.mobs[c].target_x, self.mobs[c].target_y, 0);
            }
        }
        for n in MAX_USER..MAX_USER + 8 {
            if self.mobs[n].mode != 0 {
                self.mob_grid.set(self.mobs[n].target_x, self.mobs[n].target_y, 0);
            }
        }
        for u in &mut self.users[..36] {
            *u = UserSessionView::default();
        }
        for m in &mut self.mobs[..36] {
            *m = ServerMob::default();
        }
        for m in &mut self.mobs[MAX_USER..MAX_USER + 32] {
            *m = ServerMob::default();
        }
        for ext in &mut self.session_state.ext[..36] {
            *ext = crate::systems::session_state::UserSessionExt::default();
        }
        for ut in &mut self.trade_state.user_trades[..36] {
            ut.reset();
        }

        for z in 0..MAX_GUILDZONE {
            self.ws.guild_zones[z].charge_guild = DEFAULT_CHARGE_GUILD[z];
            self.ws.guild_zones[z].tax = DEFAULT_GUILD_TAX[z];
            self.guild_imposto_id[z] = MAX_USER + 10 + z;
            let imp = self.guild_imposto_id[z];
            self.mobs[imp].mode = MOB_PEACE;
            self.mobs[imp].mob.guild = DEFAULT_CHARGE_GUILD[z] as u16;
            self.mobs[imp].mob.exp = 1000;
        }

        for c in 1..=PLAYER_COUNT {
            let v = (c - 1) % 5;
            let px = ZONE_VX1[v] + 8 + (c % 5) as i32;
            let py = ZONE_VY1[v] + 8 + (c / 5) as i32;
            {
                let u = &mut self.users[c];
                u.mode = USER_PLAY;
                u.sock_active = true;
                fmt_two_digits(&mut u.account_name, b"ACC", c);
                u.ip = 0x7f00_0000u32 + c as u32;
                u.coin = 50_000_000 + (xorshift32(&mut self.seed_rng) % 1_000_000) as i32;
                u.auto_trade_carry_pos.fill(-1);
            }
            self.session_state.ext[c].trade_carry_pos.fill(-1);

            {
                let m = &mut self.mobs[c];
                m.mode = MOB_USER;
                m.target_x = px;
                m.target_y = py;
                fmt_two_digits(&mut m.mob.mob_name, b"Player", c);
                m.mob.coin = 100_000_000 + (xorshift32(&mut self.seed_rng) % 500_000) as i32;
                m.mob.class = (c % 4) as u8;
                m.mob.base_score.level = 300;
                m.mob.current_score.level = 300;
                m.mob.current_score.hp = 5000;
                m.mob.current_score.max_hp = 5000;
                m.mob.current_score.mp = 2000;
                m.mob.current_score.max_mp = 2000;
                m.mob.current_score.str_stat = 1000;
                m.mob.current_score.int_stat = 1000;
                m.mob.current_score.dex_stat = 1000;
                m.mob.current_score.con_stat = 1000;
                m.mob.guild = 10 + (c % 3) as u16;
                m.mob.guild_level = if c % 6 == 1 {
                    9
                } else if c % 6 == 2 {
                    3
                } else {
                    0
                };
                m.mob.equip[0] = mk_item(1, 0, 0, 0, 0, 0, 0);
                m.mob.equip[7] = mk_item(911, 0, 0, 0, 0, 0, 0);
                m.mob.carry[60] = mk_item(3467, 0, 0, 0, 0, 0, 0);
                m.mob.carry[61] = mk_item(3467, 0, 0, 0, 0, 0, 0);

                let limit = if c.is_multiple_of(3) { 58 } else { 48 };
                for (s, carry_slot) in m.mob.carry.iter_mut().enumerate().take(limit) {
                    let id = match s % 5 {
                        0 => 413,
                        1 => 4150,
                        2 => 3980,
                        3 => 2330,
                        _ => 412,
                    };
                    *carry_slot = if id == 413 {
                        mk_item(413, EF_AMOUNT, (10 + (s % 50)) as u8, 0, 0, 0, 0)
                    } else if id == 3980 {
                        mk_item(3980, EF_WDAY, 1, EF_WMONTH, 1, EF_YEAR, 20)
                    } else {
                        mk_item(id, 0, 0, 0, 0, 0, 0)
                    };
                }
            }
            self.mob_grid.set(px, py, c as u16);

            let cargo = &mut self.users[c].cargo;
            for (s, dst) in cargo.iter_mut().enumerate().take(108) {
                let is_lac = s.is_multiple_of(4);
                *dst = mk_item(
                    if is_lac { 413 } else { 412 },
                    EF_AMOUNT,
                    if is_lac { 20 } else { 0 },
                    0,
                    0,
                    0,
                    0,
                );
            }
            cargo[126] = mk_item(412, 0, 0, 0, 0, 0, 0);
            cargo[127] = mk_item(413, EF_AMOUNT, 5, 0, 0, 0, 0);

            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.update_slot(c, &self.users[c], &self.mobs[c]);
            }
            if let Some(soa) = self.slot_soa.as_mut() {
                soa.sync_carry_slot(c, &self.mobs[c].mob.carry);
            }
        }

        for m in 0..8 {
            let npc = MAX_USER + m;
            let v = m % 5;
            let (nx, ny) = (ZONE_VX1[v] + 10, ZONE_VY1[v] + 10);
            self.mobs[npc].mode = MOB_PEACE;
            self.mobs[npc].target_x = nx;
            self.mobs[npc].target_y = ny;
            self.mobs[npc].mob.merchant = if m % 3 == 0 {
                1
            } else if m % 3 == 1 {
                2
            } else {
                19
            };
            self.mob_grid.set(nx, ny, npc as u16);
        }
        let _ = MAX_MOB;
    }
}
