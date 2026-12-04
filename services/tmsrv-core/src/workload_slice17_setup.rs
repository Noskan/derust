//! Deterministic world setup matching `legacy_tmsrv_slice17_bench.cpp` bit-for-bit.

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::Item;

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::metrics::rejects::TmRejects;
use crate::packets::combine_wire::MsgCombineItemWire;
use crate::systems::combine_soa::CombineSoA;
use crate::systems::combine_state::{CombineContext, CombineRuntimeState};
use crate::systems::session_state::{SessionContext, SessionRuntimeState, UserSessionExt};
use crate::systems::world_event_state::{WorldEventContext, WorldEventState};
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL};
use crate::tables::mob_killed_tables::PistaRoom;
use crate::tables::world_tables::NEXT_LEVEL_CELESTIAL;
use crate::tables::{MAX_COMBINE, MAX_GUILDZONE, MAX_ITEM, MAX_SERVER, MOB_USER, USER_PLAY};
use crate::workload_slice17_data::Slice17GameData;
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
pub(crate) fn mk_item(idx: i16, e0: u8, v0: u8) -> Item {
    let mut it = Item {
        index: idx,
        ..Item::default()
    };
    it.effects[0].effect = e0;
    it.effects[0].value = v0;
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

pub(crate) struct Slice17WorldBuffers {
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
    pub combine_state: CombineRuntimeState,
    pub broadcast_soa: Option<BroadcastSoA>,
    pub combine_soa: Option<CombineSoA>,
    pub rng: W2Rng,
    pub seed_rng: u32,
}

impl Slice17WorldBuffers {
    pub fn new(data: &Slice17GameData, use_soa: bool) -> Self {
        let hm = HeightMap::new(0, 0, 4096, 4096);
        let user_cap = 36;
        let combine_soa = if use_soa {
            let mut s = CombineSoA::with_capacity(user_cap);
            s.init_ability_lut(&data.items);
            Some(s)
        } else {
            None
        };
        Self {
            mobs: vec![ServerMob::default(); user_cap],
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
            ws: WorldEventState::default(),
            session_state: SessionRuntimeState::default(),
            combine_state: CombineRuntimeState::default(),
            broadcast_soa: use_soa.then(|| BroadcastSoA::with_capacity(user_cap)),
            combine_soa,
            rng: W2Rng::new(1),
            seed_rng: 1,
        }
    }

    pub fn setup_seed(&mut self, seed: u32) {
        self.seed_rng = seed.wrapping_add(0x9e37_79b9);
        self.rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
        self.ws.current_time = 100_000;
        self.combine_state.cfg.local_server = false;

        for u in &mut self.users[..36] {
            *u = UserSessionView::default();
        }
        for m in &mut self.mobs[..36] {
            *m = ServerMob::default();
        }
        for ext in &mut self.session_state.ext[..36] {
            *ext = UserSessionExt::default();
        }

        for c in 1..=PLAYER_COUNT {
            {
                let u = &mut self.users[c];
                u.mode = USER_PLAY;
                u.sock_active = true;
                fmt_two_digits(&mut u.account_name, b"CMB", c);
                u.ip = 0x7f00_0000u32 + c as u32;
            }
            {
                let m = &mut self.mobs[c];
                m.mode = MOB_USER;
                m.target_x = 2100 + c as i32;
                m.target_y = 2100;
                fmt_two_digits(&mut m.mob.mob_name, b"Crafter", c);
                m.mob.class = (c % 4) as u8;
                m.mob.clan = (7 + (c % 2)) as i8;
                m.mob.coin = 1_000_000_000;
                m.mob.equip[0] = mk_item(1, 0, 0);
                m.mob.equip[15] = mk_item(3191, 0, 0);
                m.mob.carry[60] = mk_item(3467, 0, 0);
                m.mob.carry[61] = mk_item(3467, 0, 0);

                if c.is_multiple_of(3) {
                    m.extra.class_master = CLASS_MASTER_CELESTIAL;
                    m.mob.base_score.level = 175;
                    m.mob.current_score.level = 175;
                    m.mob.exp = NEXT_LEVEL_CELESTIAL[175] + 6_000_000;
                } else if c % 3 == 1 {
                    m.extra.class_master = CLASS_MASTER_ARCH;
                    let lv = if c.is_multiple_of(2) { 369 } else { 354 };
                    m.mob.base_score.level = lv;
                    m.mob.current_score.level = lv;
                    m.extra.fame = 10;
                } else {
                    m.extra.class_master = CLASS_MASTER_MORTAL;
                    m.mob.base_score.level = 250;
                    m.mob.current_score.level = 250;
                }
                m.mob.base_score.hp = 5000;
                m.mob.base_score.max_hp = 5000;
                m.mob.current_score.hp = 5000;
                m.mob.current_score.max_hp = 5000;
                m.mob.current_score.special[2] = 255;
                m.mob.base_score.special[2] = 255;
            }
            if let Some(soa) = self.broadcast_soa.as_mut() {
                soa.update_slot(c, &self.users[c], &self.mobs[c]);
            }
            if let Some(soa) = self.combine_soa.as_mut() {
                soa.sync_carry_masks(c, &self.mobs[c].mob.carry);
            }
        }
    }
}

#[inline]
pub(crate) fn with_ctx(
    w: &mut Slice17WorldBuffers,
    data: &Slice17GameData,
    use_soa: bool,
    f: impl FnOnce(&mut CombineContext<'_, '_, '_>),
) {
    let mut wctx = WorldEventContext {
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
    let mut sctx = SessionContext {
        world: &mut wctx,
        attr: &data.attr,
        spells: &data.spells,
        session: &mut w.session_state,
        soa: None,
    };
    let mut cctx = CombineContext {
        sess: &mut sctx,
        state: &mut w.combine_state,
        combine_soa: w.combine_soa.as_mut(),
    };
    f(&mut cctx);
}

#[inline]
pub(crate) fn set_carry_slot(w: &mut Slice17WorldBuffers, conn: usize, slot: usize, it: Item) {
    w.mobs[conn].mob.carry[slot] = it;
    if let Some(soa) = w.combine_soa.as_mut() {
        soa.update_carry_slot(conn, slot, it.index);
    }
}

#[inline]
pub(crate) fn fill_combine(
    w: &mut Slice17WorldBuffers,
    conn: usize,
    base_slot: usize,
    list: &[Item],
) -> MsgCombineItemWire {
    let mut pkt = MsgCombineItemWire {
        items: [Item::empty(); MAX_COMBINE],
        inven_pos: [0; MAX_COMBINE],
    };
    for (k, &it) in list.iter().enumerate() {
        set_carry_slot(w, conn, base_slot + k, it);
        pkt.items[k] = it;
        pkt.inven_pos[k] = (base_slot + k) as i8;
    }
    pkt
}
