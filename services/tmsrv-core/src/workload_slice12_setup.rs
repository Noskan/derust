//! Pre-allocated workspace and per-seed setup for `workload_slice12`.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::CLASS_MASTER_MORTAL;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::world_event_state::{WorldEventContext, WorldEventSoA, WorldEventState};
use crate::tables::db_message_tables::MAX_FAIL_ACCOUNT;
use crate::tables::effects::EF_DAMAGE2;
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use crate::tables::{
    MAX_AUTOTRADE, MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_ITEM, MAX_MOB, MAX_SERVER, MAX_TRADE, MAX_USER, MOB_USER,
    USER_PLAY,
};
use crate::workload_slice10_data::set_cstr;
use crate::workload_slice12_data::Slice12GameData;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

pub(crate) struct Slice12Workspace {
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
    pub broadcast_soa: Option<BroadcastSoA>,
    pub event_soa: Option<WorldEventSoA>,
    pub session_soa: Option<SessionSoA>,
    pub sock_active: [bool; MAX_USER],
    pub slots: [usize; 48],
    pub rng: W2Rng,
}

impl Slice12Workspace {
    pub fn new(use_soa: bool, base_names: &GuildNameTable) -> Self {
        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        heights.cells_mut().fill(2);
        let slots: [usize; 48] = std::array::from_fn(|k| 1 + k * 19);
        Self {
            mobs: vec![ServerMob::default(); MAX_MOB],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            item_grid: ItemGrid::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32),
            heights,
            rejects: TmRejects::default(),
            guild_names: base_names.clone(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0; 65536],
            guild_ally: vec![0; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            world_state: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            event_soa: use_soa.then(|| WorldEventSoA::with_capacity(64)),
            session_soa: use_soa.then(SessionSoA::default),
            sock_active: [false; MAX_USER],
            slots,
            rng: W2Rng::new(1),
        }
    }

    pub fn setup_seed(&mut self, seed: u32, use_soa: bool, _base_names: &GuildNameTable) {
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.mob_grid.clear();
        self.rejects = TmRejects::default();
        self.charged_guild_list[0][4] = 10;
        self.world_state.guild_zones = DEFAULT_GUILD_ZONES;
        self.world_state.current_time = 100_000;
        self.world_state.server_index = 0;
        self.world_state.server_group = 0;
        self.world_state.free_exp = 35;
        self.world_state.newbie_event_server = (seed % 2) as i32;
        self.world_state.castle_state = 1;

        self.session_state.fail_account = [[0; 16]; MAX_FAIL_ACCOUNT];
        self.session_state.blocked_macs[0] = [99, 88, 77, 66];
        self.session_state.sec_counter = 500;
        self.session_state.sapphire = 8;
        self.session_state.ev_delete = (seed % 2) as i32;
        self.session_state.transper_character = 1;
        self.session_state.billing = 1;
        self.session_state.charsel_bill = 0;
        self.session_state.current_weather = 1;
        self.session_state.kefra_live = 1;
        self.session_state.kefra_killer = [0; 32];
        self.session_state.kefra_killer[..11].copy_from_slice(b"LOCALSERVER");
        self.session_state.rvr_bonus = 7;
        self.session_state.charged_guild_list = self.charged_guild_list;
        self.session_state.has_charged_override = false;

        self.guild_info[10] = GuildInfo {
            clan: 7,
            citizen: 1,
            ..GuildInfo::default()
        };
        self.guild_info[11] = GuildInfo {
            clan: 8,
            citizen: 2,
            ..GuildInfo::default()
        };
        self.sock_active.fill(false);

        for k in 0..48usize {
            let i = self.slots[k];
            self.users[i] = UserSessionView::default();
            self.users[i].mode = USER_PLAY;
            self.users[i].sock_active = true;
            self.users[i].sock_fd = (1000 + i) as i32;
            self.sock_active[i] = true;
            self.users[i].ip = 0x7F00_0001u32 + k as u32;
            self.users[i].coin = 5000 + (k as i32) * 10;
            self.users[i].trade_mode = i32::from(k % 3 == 0);
            for t in 0..MAX_AUTOTRADE {
                self.users[i].auto_trade_carry_pos[t] = -1;
            }
            let mut acc_b = *b"ACC00";
            acc_b[3] = b'0' + (k / 10) as u8;
            acc_b[4] = b'0' + (k % 10) as u8;
            set_cstr(&mut self.users[i].account_name, &acc_b);

            let ext = &mut self.session_state.ext[i];
            *ext = UserSessionExt::default();
            ext.slot = (k % 3) as i32;
            ext.donate = 200 + k as i32;
            ext.is_bill_connect = (k % 2) as i32;
            ext.trade_carry_pos[..MAX_TRADE].fill(-1);
            ext.mac = [((k + 1) & 0xFF) as i32, 2, 3, 4];
            ext.sel_char.score[0].level = 320;

            let m = &mut self.mobs[i];
            *m = ServerMob::default();
            let mut mob_b = *b"Player00";
            mob_b[6] = b'0' + (k / 10) as u8;
            mob_b[7] = b'0' + (k % 10) as u8;
            set_cstr(&mut m.mob.mob_name, &mob_b);
            m.mode = MOB_USER;
            m.target_x = 2100 + ((k % 8) as i32) * 2;
            m.target_y = 2100 + ((k / 8) as i32) * 2;
            m.last_x = m.target_x;
            m.last_y = m.target_y;
            self.mob_grid.set(m.target_x, m.target_y, i as u16);
            m.mob.base_score.level = 120;
            m.mob.current_score.level = 120;
            m.mob.current_score.max_hp = 3000;
            m.mob.current_score.hp = 2200;
            m.mob.current_score.max_mp = 2000;
            m.mob.current_score.mp = 1400;
            m.mob.guild = if k.is_multiple_of(2) { 10 } else { 11 };
            m.mob.guild_level = if k == 0 { 9 } else { 1 };
            m.mob.clan = if k.is_multiple_of(2) { 7 } else { 8 };
            m.mob.equip[0].index = 1;
            m.mob.equip[15].index = 3993;
            m.mob.carry[0].index = 747;
            m.affect[0].kind = if k.is_multiple_of(2) { 28 } else { 24 };
            m.affect[0].time = 50;
            self.users[i].cargo[0].index = 3994;
            m.extra.class_master = CLASS_MASTER_MORTAL;
        }
        let s0 = self.slots[0];
        let s1 = self.slots[1];
        self.session_state.ext[s0].trade_opponent_id = s1 as i32;
        self.session_state.ext[s1].trade_opponent_id = s0 as i32;
        let _ = EF_DAMAGE2;

        if use_soa {
            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.sync_from_world(&self.users, &self.mobs[..MAX_USER]);
            }
            if let Some(es) = self.event_soa.as_mut() {
                es.active_npcs.clear();
            }
            if let Some(ss) = self.session_soa.as_mut() {
                ss.sync_from_world(&self.users, &self.mobs, &self.session_state.ext);
            }
        }
    }

    pub fn with_ctx<R>(
        &mut self,
        data: &Slice12GameData,
        use_soa: bool,
        f: impl FnOnce(&mut SessionContext<'_, '_>) -> R,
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
        let mut sctx = SessionContext {
            world: &mut wctx,
            attr: &data.attr,
            spells: &data.spells,
            session: &mut self.session_state,
            soa: if use_soa { self.session_soa.as_mut() } else { None },
        };
        f(&mut sctx)
    }
}
