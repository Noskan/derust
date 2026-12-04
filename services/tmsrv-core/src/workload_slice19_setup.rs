//! Deterministic world setup matching `legacy_tmsrv_slice19_bench.cpp` bit-for-bit.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::{CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::systems::session_state::{SessionContext, SessionRuntimeState, SessionSoA, UserSessionExt};
use crate::systems::whisper_soa::WhisperSoA;
use crate::systems::whisper_state::{WhisperContext, WhisperRuntimeState, WhisperSink};
use crate::systems::world_event_state::{WorldEventContext, WorldEventSink, WorldEventState};
use crate::tables::effects::EF_AMOUNT;
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::{MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MAX_USER, MOB_USER, USER_PLAY};
use crate::workload_slice19_data::Slice19GameData;
use crate::workload_slice19_sink::Slice19BenchSink;
use crate::world::grid::MobGrid;
use crate::world::item_grid::ItemGrid;
use crate::world::terrain::HeightMap;

pub(crate) const PLAYER_COUNT: usize = 24;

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
pub(crate) fn fmt_two_digits(dst: &mut [u8], prefix: &[u8], val: usize) {
    dst.fill(0);
    let n = prefix.len();
    dst[..n].copy_from_slice(prefix);
    dst[n] = b'0' + (val / 10) as u8;
    dst[n + 1] = b'0' + (val % 10) as u8;
}

pub(crate) struct Slice19WorldBuffers {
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
    pub whisper_state: WhisperRuntimeState,
    pub session_soa: Option<SessionSoA>,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub whisper_soa: Option<WhisperSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice19WorldBuffers {
    pub fn new(use_soa: bool) -> Self {
        Self {
            mobs: vec![ServerMob::default(); MAX_USER],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); MAX_ITEM],
            mob_grid: MobGrid::new(0, 0, 4096, 4096),
            item_grid: ItemGrid::new(0, 0, 4096, 4096),
            heights: HeightMap::new(0, 0, 4096, 4096),
            rejects: TmRejects::default(),
            guild_names: GuildNameTable::new(),
            guild_info: vec![GuildInfo::default(); 65536],
            guild_war: vec![0u16; 65536],
            guild_ally: vec![0u16; 65536],
            pista: [PistaRoom::default(); 7],
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            whisper_state: WhisperRuntimeState::default(),
            session_soa: use_soa.then(|| SessionSoA::with_capacity(MAX_USER)),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(MAX_USER)),
            whisper_soa: use_soa.then(WhisperSoA::new),
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    #[inline(never)]
    pub fn setup_seed(&mut self, sink: &mut Slice19BenchSink, seed: u32, use_soa: bool) {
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
            self.whisper_state.mute_chat[c] = 0;
            self.whisper_state.last_chat[c].fill(0);
        }
        for (g, info) in self.guild_info.iter_mut().enumerate().take(21).skip(10) {
            *info = GuildInfo::default();
            info.fame = (400 + g) as i16;
            info.clan = (7 + (g % 2)) as i8;
        }
        let gc_end = (self.whisper_state.guild_counter as usize).clamp(2048, 65536);
        for info in &mut self.guild_info[2048..gc_end] {
            *info = GuildInfo::default();
        }
        self.guild_ally[10] = 11;
        self.guild_ally[11] = 10;

        self.ws.current_time = 100_000;
        self.ws.server_index = 0;
        self.ws.server_group = 0;
        self.ws.newbie_event_server = 0;
        self.whisper_state.cfg.newbie_event_server = 0;
        self.whisper_state.cfg.num_server_in_group = 4;
        self.whisper_state.guild_counter = 2048;
        self.whisper_state.tick_count = 100_000;
        self.whisper_state.wall_time = 1_773_662_400;
        self.rejects = TmRejects::default();

        sink.guild_entries.clear();
        let mut gname = [0u8; 8];
        for g in 10..=20 {
            fmt_two_digits(&mut gname, b"Guild", g);
            sink.on_append_guild_file(0, 0, g as i32, &gname[..7]);
        }
        sink.on_initialize_guild_names(&mut self.guild_names);

        let mut acc = [0u8; 8];
        let mut hname = [0u8; 8];
        let mut afk = [0u8; 8];
        for c in 1..=PLAYER_COUNT {
            let px = 2100 + (c % 6) as i32;
            let py = 2100 + (c / 6) as i32;
            let u = &mut self.users[c];
            u.mode = USER_PLAY;
            u.sock_fd = 100 + c as i32;
            u.sock_active = true;
            fmt_two_digits(&mut acc, b"WH", c);
            u.account_name[..4].copy_from_slice(&acc[..4]);
            u.ip = 0x7f00_0000 + c as u32;
            self.session_state.ext[c].slot = (c % 4) as i32;
            self.session_state.ext[c].donate = (250 + c) as i32;

            let m = &mut self.mobs[c];
            m.mode = MOB_USER;
            m.target_x = px;
            m.target_y = py;
            self.mob_grid.set(px, py, c as u16);
            fmt_two_digits(&mut hname, b"Hero", c);
            m.mob.mob_name[..6].copy_from_slice(&hname[..6]);
            m.mob.class = u8::from(c.is_multiple_of(2));
            m.mob.learned_skill[0] = if c.is_multiple_of(2) { 0x40000 } else { 0 };
            m.mob.clan = (7 + (c % 2)) as i8;
            m.mob.coin = 300_000_000;
            m.mob.carry[0].index = 3330;
            m.mob.carry[0].effects[0].effect = EF_AMOUNT;
            m.mob.carry[0].effects[0].value = 50;
            m.mob.carry[60].index = 3467;
            m.mob.carry[61].index = 3467;
            m.mob.equip[12].index = 522;
            m.mob.equip[15].index = 508;
            m.extra.citizen = 1;
            m.extra.fame = (50 + c) as i32;
            m.extra.nt = 3;
            m.extra.class_master = if c % 3 == 0 {
                CLASS_MASTER_CELESTIAL
            } else {
                CLASS_MASTER_MORTAL
            };
            m.mob.base_score.level = if c == 1 { 1005 } else { 220 };
            m.mob.current_score.level = m.mob.base_score.level;
            m.mob.current_score.hp = 3000;
            m.mob.current_score.max_hp = 3000;
            m.mob.current_score.special[3] = 200;
            m.extra.arch_quests[4] = (c % 5) as i8;
            m.mob.guild = if c <= 16 { (10 + (c % 6)) as u16 } else { 0 };
            m.mob.guild_level = if c <= 6 {
                9
            } else if c <= 16 {
                1
            } else {
                0
            };
            if c <= 6 {
                fmt_two_digits(&mut afk, b"AFK-", c);
                m.snd[..6].copy_from_slice(&afk[..6]);
            }
        }
        self.mobs[17].party_list[0] = 18;
        self.mobs[18].leader = 17;

        if use_soa {
            if let Some(ssoa) = self.session_soa.as_mut() {
                ssoa.sync_from_world(
                    &self.users[..=PLAYER_COUNT],
                    &self.mobs[..=PLAYER_COUNT],
                    &self.session_state.ext[..=PLAYER_COUNT],
                );
            }
            if let Some(bsoa) = self.broadcast_soa.as_mut() {
                bsoa.sync_from_world(&self.users[..=PLAYER_COUNT], &self.mobs[..=PLAYER_COUNT]);
            }
            if let Some(wsoa) = self.whisper_soa.as_mut() {
                wsoa.sync_from_world(
                    &self.users[..=PLAYER_COUNT],
                    &self.mobs[..=PLAYER_COUNT],
                    &self.session_state.ext[..=PLAYER_COUNT],
                );
            }
        }
    }
}

#[inline]
pub(crate) fn with_ctx<R>(
    w: &mut Slice19WorldBuffers,
    data: &Slice19GameData,
    use_soa: bool,
    f: impl FnOnce(&mut WhisperContext<'_, '_, '_>) -> R,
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
        soa: if use_soa { w.session_soa.as_mut() } else { None },
    };
    let mut wc = WhisperContext {
        sess: &mut sess,
        state: &mut w.whisper_state,
        whisper_soa: if use_soa { w.whisper_soa.as_mut() } else { None },
    };
    f(&mut wc)
}
