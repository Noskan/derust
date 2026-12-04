//! Seed initialization, asset loading, and workspace setup for `workload_slice6`.

use std::path::Path;
use std::{fs, io};

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, MobPosSoA, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::loaders::npc_gen::NpcGenEntry;
use crate::metrics::rejects::TmRejects;
use crate::systems::sim_soa::SimTickSoA;
use crate::tables::effects::{EF_INCUDELAY, EF_SANC, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, RSV_BLOCK};
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{
    KILL_MARK, MAX_GUILDZONE, MAX_SERVER, MAX_SUMMONLIST, MAX_USER, MOB_COMBAT, MOB_IDLE, MOB_PEACE, MOB_USER,
    NAME_LENGTH, RUNEQUEST_LV6_MOB_INITIAL2, USER_PLAY,
};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::{AttributeMap, HeightMap};

const SLICE6_LANG_TXT: &[u8] = b"\
53 _NN_Level_Up\tLevel Up!\n54 _NN_3_Quarters_Bonus\t3/4 Bonus\n55 _NN_2_Quarters_Bonus\t2/4 Bonus\n\
56 _NN_1_Quarters_Bonus\t1/4 Bonus\n162 _NN_No_Guild_Members\tNo Guild Members\n\
207 _DD_PKPointPlus\tPK %d +%d\n218 _SN_Your_are_at_war\tAt war with %s\n219 _SN_War_to_S\tWar to %s\n\
220 _SN_War_from_S\tWar from %s\n262 _NN_Incu_Proceed\tIncubating...\n264 _NN_Mount_died\tMount died\n\
280 _SN_S_is_charging_castle\t%s charging castle\n281 _SN_S_charge_castle\t%s took castle\n\
283 _SN_Ally_to_S\tAlly to %s\n284 _SN_Ally_from_S\tAlly from %s\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice6::run_workload_slice6`].
pub struct Slice6GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
    pub npc_gen: Vec<NpcGenEntry>,
    pub guild_zones_tax_charge: [(i32, i32, i32); MAX_GUILDZONE],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
    pub summon_max_hp: Vec<i32>,
    pub npc_gen_resists: Vec<[u8; 4]>,
}

fn write_cstr_buf(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}

impl Slice6GameData {
    /// Loads `itemlist.csv`, `SkillData.csv`, `AttributeMap.dat`, and NPC generator templates from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let common = tree.join("Common");
        let run = tree.join("TMSRV").join("Run");
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat"))?;
        let lang = LanguageTable::from_txt_bytes(SLICE6_LANG_TXT);
        let mut guild_zones_tax_charge = [(0, 0, 0); MAX_GUILDZONE];
        let mut charged_guild_list = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        for (z, slot) in guild_zones_tax_charge.iter_mut().enumerate() {
            let zi = z as i32;
            *slot = (5 + zi, 1 + (zi % 3), 10 + zi);
            charged_guild_list[0][z] = 10 + zi;
        }
        let summon_max_hp = (0..MAX_SUMMONLIST).map(|m| 500 + (m as i32) * 20).collect();
        let mut npc_gen = Vec::with_capacity(16);
        for g in 0..16 {
            let mut e = NpcGenEntry {
                mode: 1,
                route_type: g % 5,
                formation: 1,
                ..NpcGenEntry::default()
            };
            for s in 0..4 {
                write_cstr_buf(&mut e.segment_action[s], format!("Seg {g}-{s}").as_bytes());
                write_cstr_buf(&mut e.flee_action[s], format!("Flee {g}-{s}").as_bytes());
            }
            write_cstr_buf(&mut e.segment_action[4], format!("Seg {g}-4").as_bytes());
            npc_gen.push(e);
        }
        Ok(Self {
            items,
            spells,
            attr,
            lang,
            guild_names: GuildNameTable::new(),
            npc_gen,
            guild_zones_tax_charge,
            charged_guild_list,
            guild_war: vec![0u16; 65_536],
            guild_ally: vec![0u16; 65_536],
            summon_max_hp,
            npc_gen_resists: Vec::new(),
        })
    }
}

pub(crate) struct Slice6Workspace {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub soa: BroadcastSoA,
    pub mob_pos_soa: MobPosSoA,
    pub sim_soa: SimTickSoA,
    pub rejects: TmRejects,
    pub player_slots: [usize; 60],
    pub sock_active: [bool; MAX_USER],
    pub user_play: [bool; MAX_USER],
}

impl Slice6Workspace {
    pub fn new() -> Self {
        let mobs = vec![ServerMob::default(); 3000];
        let mob_pos_soa = MobPosSoA::from_mobs(&mobs);
        Self {
            mobs,
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); 16],
            mob_grid: MobGrid::new(1024, 1664, 1280, 560),
            item_grid: ItemGrid::new(1024, 1664, 1280, 560),
            heights: HeightMap::new(1024, 1664, 1280, 560),
            soa: BroadcastSoA::with_capacity(MAX_USER),
            mob_pos_soa,
            sim_soa: SimTickSoA::with_capacity(3000),
            rejects: TmRejects::new(),
            player_slots: [0; 60],
            sock_active: [false; MAX_USER],
            user_play: [false; MAX_USER],
        }
    }
}

#[inline]
fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8, e2: u8, v2: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect { effect: e2, value: v2 },
        ],
    }
}

fn fill_heights(heights: &mut HeightMap, seed: u32) {
    let (w, h, ox, oy) = (
        heights.width as usize,
        heights.height as usize,
        heights.pos_x,
        heights.pos_y,
    );
    let cells = heights.cells_mut();
    for ly in 0..h {
        let wy = oy + ly as i32;
        for (lx, cell) in cells[ly * w..(ly + 1) * w].iter_mut().enumerate() {
            let wx = ox + lx as i32;
            *cell = ((((wx as u32).wrapping_add(wy as u32).wrapping_add(seed)) & 3) + 1) as i8;
        }
    }
}

fn fmt_hero_name(prefix: &[u8], val: usize, width: usize, out: &mut [u8; NAME_LENGTH]) {
    out.fill(0);
    let p = prefix.len().min(out.len());
    out[..p].copy_from_slice(&prefix[..p]);
    let (mut digits, mut v, mut n) = ([b'0'; 8], val, 0usize);
    loop {
        digits[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
        if v == 0 {
            break;
        }
    }
    let mut pos = p;
    for _ in n..n.max(width) {
        if pos < out.len() {
            out[pos] = b'0';
            pos += 1;
        }
    }
    for d in digits[..n].iter().rev() {
        if pos < out.len() {
            out[pos] = *d;
            pos += 1;
        }
    }
}

fn mk_aff(kind: u8, level: u8, value: u16, time: u32) -> dbsrv_core::protocol::types::Affect {
    dbsrv_core::protocol::types::Affect {
        kind,
        level,
        value,
        time,
    }
}

fn init_player(ws: &mut Slice6Workspace, k: usize) {
    let i = ws.player_slots[k];
    let u = &mut ws.users[i];
    u.mode = USER_PLAY;
    ws.user_play[i] = true;
    u.sock_active = (k % 15) != 14;
    ws.sock_active[i] = u.sock_active;
    u.coin = 50_000 + (k as i32) * 123;
    u.pk_mode = i32::from(k.is_multiple_of(3));
    u.unk_2736 = if k.is_multiple_of(5) { 448 } else { (k as i32) * 17 };
    u.castle_status = [20, 0].get(k).copied().unwrap_or((k % 5) as i32);

    let m = &mut ws.mobs[i];
    fmt_hero_name(b"Hero", k, 2, &mut m.mob.mob_name);
    m.mode = MOB_USER;
    m.mob.class = (k % 4) as u8;
    m.mob.clan = [7, 8, 4][k % 3];
    m.mob.guild = if k == 0 { 10 } else { 10 + (k % 5) as u16 };
    m.mob.guild_level = if k <= 2 { 9 } else { (k % 9) as u8 };
    m.guild_disable = i32::from(k.is_multiple_of(11));
    m.mob.rsv = if k.is_multiple_of(9) { RSV_BLOCK } else { 0 };
    m.mob.base_score.level = (120 + k * 4) as i16;
    m.mob.base_score.max_hp = 30_000 + (k as i32) * 200;
    m.mob.base_score.hp = 22_000 + (k as i32) * 150;
    m.mob.base_score.max_mp = 2000;
    m.mob.base_score.mp = 1400;
    m.mob.base_score.dex_stat = 300;
    m.mob.base_score.special = [0, 200, 200, 200];
    m.mob.current_score = m.mob.base_score;
    m.extra.class_master = if k.is_multiple_of(6) {
        CLASS_MASTER_CELESTIAL
    } else if k % 6 == 1 {
        CLASS_MASTER_ARCH
    } else {
        CLASS_MASTER_MORTAL
    };
    let eq0 = if k.is_multiple_of(7) { 219 } else { 1 + (k % 4) as i16 };
    m.mob.equip[0] = mk_item(eq0, 0, 0, 0, 0, 0, 0);
    m.mob.equip[13] = [
        mk_item(753, 0, 0, 0, 0, 0, 0),
        mk_item(769, 0, 0, 0, 0, 0, 0),
        mk_item(1726, 0, 0, 0, 0, 0, 0),
        mk_item(786, EF_SANC, 6, 0, 0, 0, 0),
    ][k % 4];
    m.mob.equip[14] = if k.is_multiple_of(5) {
        mk_item(2305, 0, 0, 0, 0, EF_INCUDELAY, 3)
    } else {
        let hp0 = if !k.is_multiple_of(2) { 60 } else { 120 };
        let feed = if k.is_multiple_of(3) { 3 } else { 20 };
        mk_item(2360 + (k % 10) as i16, hp0, 0, 40, 0, feed, 0)
    };
    m.mob.carry[KILL_MARK].effects[1].value = if k.is_multiple_of(4) { 70 } else { (40 + k) as u8 };
    m.mob.carry[KILL_MARK].effects[0].value = if k.is_multiple_of(3) { 2 } else { 0 };
    m.affect[0] = mk_aff(17, 12, 80, 40);
    m.affect[1] = mk_aff(
        if k.is_multiple_of(2) { 20 } else { 16 },
        20,
        0,
        if k.is_multiple_of(3) { 3 } else { 30 },
    );
    m.affect[2] = mk_aff([22, 23, 18][k % 3], 10, 250, 30);
    (m.target_x, m.target_y) = if k <= 1 {
        (1046, 1690)
    } else {
        (2190 + (k % 12) as i32, 2088 + ((k / 12) * 3) as i32)
    };
    m.current_target = if k.is_multiple_of(2) {
        (1000 + (k % 40)) as i16
    } else {
        ws.player_slots[(k + 3) % 60] as i16
    };
    m.leader = if k.is_multiple_of(5) {
        0
    } else {
        ws.player_slots[(k / 5) * 5] as i32
    };
    if k.is_multiple_of(5) {
        for p in 0..4 {
            if k + p + 1 < 60 {
                m.party_list[p] = ws.player_slots[k + p + 1] as i16;
            }
        }
    }
    let (tx, ty) = (m.target_x, m.target_y);
    ws.mob_grid.set(tx, ty, i as u16);
}

fn init_npc(ws: &mut Slice6Workspace, off: usize) {
    let i = 1000 + off * 10;
    let anchor = ws.player_slots[(off % 50) + 2];
    let (ax, ay) = (ws.mobs[anchor].target_x, ws.mobs[anchor].target_y);
    let m = &mut ws.mobs[i];
    fmt_hero_name(b"Npc_", off, 3, &mut m.mob.mob_name);
    m.mode = [MOB_IDLE, MOB_PEACE, MOB_PEACE, MOB_COMBAT, MOB_COMBAT][off % 5];
    m.mob.clan = if off.is_multiple_of(6) {
        4
    } else {
        (1 + (off % 5)) as i8
    };
    m.mob.guild = 30 + (off % 4) as u16;
    m.mob.base_score.level = 150;
    m.mob.base_score.max_hp = 5000;
    m.mob.base_score.hp = if off.is_multiple_of(29) { 0 } else { 4000 };
    m.mob.base_score.max_mp = 1000;
    m.mob.base_score.mp = 800;
    m.mob.base_score.damage = 450;
    m.mob.base_score.ac = 120;
    m.mob.base_score.attack_run = 4;
    m.mob.current_score = m.mob.base_score;
    m.mob.learned_skill[0] = 50_000;
    m.mob.short_skill = [1, 25, if off.is_multiple_of(19) { 109 } else { 50 }, 255];
    (m.target_x, m.target_y) = (ax + ((off % 5) as i32 - 2), ay + (((off / 5) % 5) as i32 - 2));
    (m.segment_list_x[0], m.segment_list_y[0]) = (m.target_x, m.target_y);
    (m.segment_list_x[4], m.segment_list_y[4]) = (m.target_x + 3, m.target_y + 2);
    (m.segment_x, m.segment_y) = (m.target_x + 2, m.target_y + 1);
    m.segment_progress = (off % 4) as i32;
    m.route_type = (off % 4) as i32;
    m.generate_index = (off % 12) as i32;
    if m.mode == MOB_COMBAT {
        m.current_target = anchor as i16;
        m.enemy_list[0] = anchor as i16;
    }
    if off.is_multiple_of(17) {
        (m.affect[0].kind, m.affect[0].time) = (24, 3);
    } else {
        (m.affect[1].kind, m.affect[1].level, m.affect[1].time) = (20, 10, 20);
    }
    if off == 175 || off == 176 {
        (m.target_x, m.target_y, m.generate_index) = (3430, 1500, RUNEQUEST_LV6_MOB_INITIAL2);
    } else {
        let (tx, ty) = (m.target_x, m.target_y);
        if ws.mob_grid.get(tx, ty) == 0 {
            ws.mob_grid.set(tx, ty, i as u16);
        }
    }
}

pub(crate) struct SeedFlags {
    pub rng: W2Rng,
    pub br_state: i32,
    pub rvr_state: i32,
    pub server_index: i32,
    pub current_weather: i32,
}

pub(crate) fn setup_seed_world(ws: &mut Slice6Workspace, seed: u32, use_soa: bool) -> SeedFlags {
    let rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
    ws.mob_grid.clear();
    ws.item_grid.clear();
    fill_heights(&mut ws.heights, seed);
    ws.sock_active.fill(false);
    ws.user_play.fill(false);
    ws.mobs.iter_mut().for_each(|m| *m = ServerMob::default());
    ws.users.iter_mut().for_each(|u| *u = UserSessionView::default());
    for (k, slot) in ws.player_slots.iter_mut().enumerate().take(60) {
        *slot = 1 + k * 16;
    }
    for k in 0..60 {
        init_player(ws, k);
    }
    for off in 0..180 {
        init_npc(ws, off);
    }
    if use_soa {
        ws.soa.sync_from_world(&ws.users, &ws.mobs);
        ws.mob_pos_soa.sync_all(&ws.mobs);
        ws.sim_soa.sync_from_world(&ws.mobs);
    }
    SeedFlags {
        rng,
        br_state: i32::from(seed.is_multiple_of(5)),
        rvr_state: if seed.is_multiple_of(3) { 2 } else { 0 },
        server_index: (seed % 4) as i32,
        current_weather: (seed % 3) as i32,
    }
}
