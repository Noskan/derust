//! Deterministic world setup matching `legacy_tmsrv_slice18_bench.cpp` bit-for-bit.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::session_state::{SessionContext, SessionRuntimeState, UserSessionExt};
use crate::systems::social_soa::SocialSoA;
use crate::systems::social_state::{SocialContext, SocialRuntimeState};
use crate::systems::world_event_state::{WorldEventContext, WorldEventState};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_PEACE, MOB_USER, USER_PLAY};
use crate::workload_slice18_data::Slice18GameData;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;
pub(crate) const IMPOSTO_BASE: usize = MAX_USER + 10;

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
fn fmt_two_digits(dst: &mut [u8], prefix: &[u8], val: usize) {
    dst.fill(0);
    let n = prefix.len();
    dst[..n].copy_from_slice(prefix);
    dst[n] = b'0' + (val / 10) as u8;
    dst[n + 1] = b'0' + (val % 10) as u8;
}

pub(crate) struct Slice18WorldBuffers {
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
    pub social_state: SocialRuntimeState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub social_soa: Option<SocialSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice18WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        let hm = HeightMap::new(0, 0, 4096, 4096);
        Self {
            mobs: vec![ServerMob::default(); MAX_USER + 32],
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
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            social_state: SocialRuntimeState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            social_soa: use_soa.then(SocialSoA::new),
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    #[inline(never)]
    pub fn setup_seed(&mut self, seed: u32, use_soa: bool) {
        self.seed_rng = seed.wrapping_add(0x9e37_79b9);
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));

        for c in 1..=PLAYER_COUNT {
            let (ox, oy) = (self.mobs[c].target_x, self.mobs[c].target_y);
            if ox > 0 || oy > 0 {
                self.mob_grid.set(ox, oy, 0);
            }
            self.mobs[c] = ServerMob::default();
            self.users[c] = UserSessionView::default();
            self.session_state.ext[c] = UserSessionExt::default();
            self.social_state.mute_chat[c] = 0;
        }
        self.mob_grid.set(2620, 1720, 0);
        for z in 0..MAX_GUILDZONE {
            let npc = IMPOSTO_BASE + z;
            self.mob_grid.set(2110 + z as i32, 2110, 0);
            self.mobs[npc] = ServerMob::default();
        }
        for g in 10..=20 {
            self.guild_names.set_server_guild_name(0, 0, g, &[]);
            self.guild_info[g] = GuildInfo::default();
        }

        self.ws.current_time = 100_000;
        self.ws.week_mode = 0;
        self.ws.br_state = 0;
        self.ws.br_item = 0;
        self.ws.valid_guild = MAX_GUILDZONE as i32;
        self.ws.server_index = 0;
        self.ws.server_group = 0;
        self.ws.guild_zones = DEFAULT_GUILD_ZONES;
        const BENCH_ZONES: [(i32, i32, i32); MAX_GUILDZONE] =
            [(10, 10, 10), (11, 12, 11), (12, 8, 12), (13, 6, 13), (10, 15, 10)];
        for (z, &(cg, tax, cc)) in BENCH_ZONES.iter().enumerate() {
            self.ws.guild_zones[z].charge_guild = cg;
            self.ws.guild_zones[z].challange_guild = 0;
            self.ws.guild_zones[z].tax = tax;
            self.ws.guild_zones[z].charge_clan = cc;
        }
        self.ws.challanger_money.fill(0);
        self.ws.tax_changed.fill(0);
        self.social_state.cfg.party_dif = 150;
        self.social_state.cfg.wday = 1;
        self.rejects = TmRejects::default();

        let mut gname = [0u8; 8];
        for g in 10..=20 {
            fmt_two_digits(&mut gname, b"Guild", g);
            self.guild_names.set_server_guild_name(0, 0, g, &gname[..7]);
            self.guild_info[g].fame = 500;
            self.guild_info[g].clan = (7 + (g % 2)) as i8;
        }

        for z in 0..MAX_GUILDZONE {
            let npc = IMPOSTO_BASE + z;
            let cg = self.ws.guild_zones[z].charge_guild;
            self.social_state.guild_imposto_id[z] = npc;
            let m = &mut self.mobs[npc];
            m.mode = MOB_PEACE;
            m.target_x = 2110 + z as i32;
            m.target_y = 2110;
            self.mob_grid.set(2110 + z as i32, 2110, npc as u16);
            m.mob.base_score.level = z as i16;
            m.mob.merchant = (6 + z) as u8;
            m.mob.exp = if z % 2 == 0 { 500_000_000 } else { 2_500_000_000 };
            m.mob.guild = cg as u16;
        }

        let mut acc = [0u8; 8];
        let mut hname = [0u8; 8];
        for c in 1..=PLAYER_COUNT {
            let px = 2100 + (c % 6) as i32;
            let py = 2100 + (c / 6) as i32;
            let u = &mut self.users[c];
            u.mode = USER_PLAY;
            u.sock_fd = 100 + c as i32;
            u.sock_active = true;
            fmt_two_digits(&mut acc, b"SOC", c);
            u.account_name[..5].copy_from_slice(&acc[..5]);
            u.ip = 0x7f00_0000 + c as u32;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut hname, b"Hero", c);
            m.mob.mob_name[..6].copy_from_slice(&hname[..6]);
            m.mob.class = (c % 4) as u8;
            m.mob.clan = (7 + (c % 2)) as i8;
            m.mob.coin = 1_000_000_000;
            m.mob.carry[60].index = 3467;
            m.mob.carry[61].index = 3467;
            m.extra.citizen = 1;
            m.extra.class_master = if c % 3 == 0 {
                CLASS_MASTER_CELESTIAL
            } else if c % 3 == 1 {
                CLASS_MASTER_ARCH
            } else {
                CLASS_MASTER_MORTAL
            };
            m.mob.base_score.level = if c % 3 == 0 { 120 } else { 280 };
            m.mob.current_score.level = m.mob.base_score.level;
            m.mob.current_score.hp = 4000;
            m.mob.current_score.max_hp = 4000;
            m.mob.guild = if c <= 16 { (10 + (c % 6)) as u16 } else { 0 };
            m.mob.guild_level = if c <= 6 {
                9
            } else if c <= 16 {
                1
            } else {
                0
            };
        }

        if use_soa {
            if let Some(bsoa) = self.broadcast_soa.as_mut() {
                bsoa.active_play_ids.clear();
                for c in 1..=PLAYER_COUNT {
                    bsoa.update_slot(c, &self.users[c], &self.mobs[c]);
                }
            }
            if let Some(ssoa) = self.social_soa.as_mut() {
                ssoa.sync_from_world(&self.mobs[..=PLAYER_COUNT], &self.ws.guild_zones);
            }
        }
    }
}

#[inline]
pub(crate) fn with_ctx<R>(
    w: &mut Slice18WorldBuffers,
    data: &Slice18GameData,
    use_soa: bool,
    f: impl FnOnce(&mut SocialContext<'_, '_, '_>) -> R,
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
        broadcast_soa: w.broadcast_soa.as_mut(),
        event_soa: None,
        rng: &mut w.rng,
        use_soa,
    };
    let mut sess = SessionContext {
        world: &mut world,
        attr: &data.attr,
        spells: &data.spells,
        session: &mut w.session_state,
        soa: None,
    };
    let mut social = SocialContext {
        sess: &mut sess,
        state: &mut w.social_state,
        social_soa: if use_soa { w.social_soa.as_mut() } else { None },
    };
    f(&mut social)
}
