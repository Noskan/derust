//! Seed initialization, asset loading, and digest hashing helpers for `workload_slice4`.

use std::path::Path;
use std::{fs, io};

use dbsrv_core::prng::{Fnv1a64, W2Rng};
use dbsrv_core::protocol::types::{Item, ItemEffect, Score};

use crate::entities::{GroundItem, MobPosSoA, ServerMob, UserSessionView};
use crate::loaders::settings::CompRateConfig;
use crate::tables::effects::{EF_AC, EF_DAMAGE, EF_SANC, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::{CLASS_MASTER_ARCH, CLASS_MASTER_CELESTIAL, CLASS_MASTER_MORTAL, RSV_HIDE};
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{
    KILL_MARK, MAX_GUILDZONE, MAX_SEGMENT, MOB_PEACE, MOB_USER, REF_12, STATE_CLOSED, STATE_OPEN, USER_PLAY,
};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::{AttributeMap, HeightMap};

/// Game-tree assets loaded once at startup for [`crate::workload_slice4::run_workload_slice4`].
pub struct Slice4GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub comp: CompRateConfig,
    pub npc_gen_resists: Vec<[u8; 4]>,
    pub guild_zones_charge: [(i32, i32); MAX_GUILDZONE],
}

impl Slice4GameData {
    /// Loads real `itemlist.csv`, `SkillData.csv`, and `AttributeMap.dat` from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let common = tree.join("Common");
        let run = tree.join("TMSRV").join("Run");
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat"))?;
        let comp = CompRateConfig {
            anct_chance: [2, 4, 10],
            tiny_base: 15,
            ailyn_base: 10,
            agatha_base: 15,
            ..CompRateConfig::default()
        };
        let npc_gen_resists = (0..64)
            .map(|g| {
                [
                    (10 + g) as u8,
                    (20 + (g % 90)) as u8,
                    ((g * 3) % 120) as u8,
                    (105 - (g % 30)) as u8,
                ]
            })
            .collect();
        let mut guild_zones_charge = [(0, 0); MAX_GUILDZONE];
        for (z, slot) in guild_zones_charge.iter_mut().enumerate() {
            *slot = (1 + (z as i32 % 3), 100 + z as i32 * 7);
        }
        Ok(Self {
            items,
            spells,
            attr,
            comp,
            npc_gen_resists,
            guild_zones_charge,
        })
    }
}

pub(crate) struct Workspace {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub soa: MobPosSoA,
}

impl Workspace {
    pub fn new() -> Self {
        let mobs = vec![ServerMob::default(); 1100];
        let users = vec![UserSessionView::default(); 45];
        let ground_items = vec![GroundItem::default(); 16];
        let soa = MobPosSoA::from_mobs(&mobs);
        Self {
            mobs,
            users,
            ground_items,
            mob_grid: MobGrid::new(2020, 2020, 160, 160),
            item_grid: ItemGrid::new(2020, 2020, 160, 160),
            heights: HeightMap::new(2020, 2020, 160, 160),
            soa,
        }
    }
}

#[inline]
pub(crate) fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8, e2: u8, v2: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect { effect: e2, value: v2 },
        ],
    }
}

#[inline]
fn push_u32_pad(dst: &mut [u8], pos: &mut usize, mut v: u32, min_digits: usize) {
    let limit = dst.len().saturating_sub(1);
    let mut digits = [b'0'; 10];
    let mut count = 0usize;
    while v > 0 || count < min_digits {
        digits[count] = b'0' + (v % 10) as u8;
        v /= 10;
        count += 1;
    }
    while count > 0 && *pos < limit {
        count -= 1;
        dst[*pos] = digits[count];
        *pos += 1;
    }
}

#[inline]
fn write_prefix_u32(dst: &mut [u8], prefix: &[u8], val: u32, min_digits: usize) {
    dst.fill(0);
    let mut pos = prefix.len().min(dst.len().saturating_sub(1));
    dst[..pos].copy_from_slice(&prefix[..pos]);
    push_u32_pad(dst, &mut pos, val, min_digits);
}

#[inline]
fn write_shop_title(dst: &mut [u8], i: usize, seed_mod: u32) {
    write_prefix_u32(dst, b"Shop", i as u32, 1);
    let mut pos = dst.iter().position(|&b| b == 0).unwrap_or(dst.len().saturating_sub(1));
    if pos < dst.len().saturating_sub(1) {
        dst[pos] = b'_';
        pos += 1;
    }
    push_u32_pad(dst, &mut pos, seed_mod, 1);
}

fn hash_score(h: &mut Fnv1a64, sc: &Score) {
    h.write_i32(i32::from(sc.level));
    h.write_i32(sc.ac);
    h.write_i32(sc.damage);
    h.write_u8(sc.merchant);
    h.write_u8(sc.attack_run);
    h.write_u8(sc.direction);
    h.write_u8(sc.chaos_rate);
    h.write_i32(sc.max_hp);
    h.write_i32(sc.max_mp);
    h.write_i32(sc.hp);
    h.write_i32(sc.mp);
    h.write_i32(i32::from(sc.str_stat));
    h.write_i32(i32::from(sc.int_stat));
    h.write_i32(i32::from(sc.dex_stat));
    h.write_i32(i32::from(sc.con_stat));
    for sp in sc.special {
        h.write_u16(sp as u16);
    }
}

pub(crate) fn hash_mob_summary(h: &mut Fnv1a64, m: &ServerMob) {
    hash_score(h, &m.mob.current_score);
    hash_score(h, &m.mob.base_score);
    h.write_i32(i32::from(m.mob.skill_bonus));
    h.write_i32(i32::from(m.mob.special_bonus));
    h.write_bytes(&m.mob.resist);
    h.write_i32(m.mode);
    h.write_i32(m.target_x);
    h.write_i32(m.target_y);
    h.write_i32(m.next_x);
    h.write_i32(m.next_y);
    h.write_i32(m.segment_x);
    h.write_i32(m.segment_y);
    h.write_i32(m.segment_direction);
    h.write_i32(m.segment_progress);
    h.write_i32(m.wait_sec);
    h.write_i32(i32::from(m.current_target));
    h.write_i32(m.weapon_damage);
    h.write_i32(m.parry);
    h.write_i32(m.drop_bonus);
    h.write_i32(m.exp_bonus);
    h.write_i32(m.force_damage);
    h.write_i32(m.reflect_damage);
    h.write_i32(m.force_mob_damage);
    h.write_i32(m.accuracy);
    h.write_i32(m.hp_abs);
    h.write_i32(m.pvp_damage);
    h.write_i32(m.reflect_pvp);
    for e in m.enemy_list {
        h.write_bytes(&e.to_le_bytes());
    }
    h.write_bytes(&m.route);
}

pub(crate) fn setup_seed_world(ws: &mut Workspace, seed: u32, use_soa: bool) -> (W2Rng, i32, i32, i32, i32) {
    let rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
    ws.mob_grid.clear();
    ws.item_grid.clear();
    let h_cells = ws.heights.cells_mut();
    for dy in 0..160usize {
        let y = 2020 + dy as i32;
        for dx in 0..160usize {
            let x = 2020 + dx as i32;
            let cx = x - 2068;
            let cy = y - 2068;
            h_cells[dy * 160 + dx] =
                if (2048..2088).contains(&x) && (2048..2088).contains(&y) && (cx * cx + cy * cy) <= 289 {
                    127i8
                } else {
                    (((x + y + seed as i32) & 7) + 1) as i8
                };
        }
    }

    ws.mobs[0] = ServerMob::default();
    for i in 1..=40usize {
        let mut m = ServerMob::default();
        let mut u = UserSessionView {
            mode: if i % 7 == 0 { 1 } else { USER_PLAY },
            ..UserSessionView::default()
        };
        write_shop_title(&mut u.auto_trade_title, i, seed % 99);
        write_prefix_u32(&mut m.tab, b"Title", i as u32, 1);
        write_prefix_u32(&mut m.mob.mob_name, b"Hero", i as u32, 2);
        m.mode = MOB_USER;
        m.mob.class = (i % 4) as u8;
        m.mob.clan = if i % 3 == 0 {
            7
        } else if i % 3 == 1 {
            8
        } else {
            4
        };
        m.mob.guild = (10 + (i % 5)) as u16;
        m.mob.guild_level = (i % 10) as u8;
        m.guild_disable = i32::from(i % 11 == 0);
        m.mob.merchant = u8::from(i % 9 == 0);
        m.mob.rsv = if i % 13 == 0 { RSV_HIDE } else { 0 };
        let b = &mut m.mob.base_score;
        b.level = 100 + ((i * 7) % 290) as i16;
        b.str_stat = 120 + (i * 5) as i16;
        b.int_stat = 80 + (i * 3) as i16;
        b.dex_stat = 150 + (i * 7) as i16;
        b.con_stat = 110 + (i * 4) as i16;
        b.ac = 200 + (i * 5) as i32;
        b.damage = 250 + (i * 6) as i32;
        b.max_hp = 3000 + (i * 50) as i32;
        b.hp = 2800 + (i * 40) as i32;
        b.max_mp = 1500 + (i * 25) as i32;
        b.mp = 1400 + (i * 20) as i32;
        b.attack_run = 0x24;
        m.mob.current_score = m.mob.base_score;
        m.mob.learned_skill[0] = (1 << 9) | (1 << 10) | (1 << 17) | (1 << 19) | (1 << 28);
        m.extra.class_master = if i % 3 == 0 {
            CLASS_MASTER_ARCH
        } else if i % 3 == 1 {
            CLASS_MASTER_MORTAL
        } else {
            CLASS_MASTER_CELESTIAL
        };
        m.extra.citizen = ((i % 3) + 1) as i8;
        m.extra.kefra_ticket = (i % 4) as i32;
        m.extra.arch_quests[2] = 1;
        m.extra.arch_quests[3] = 1;
        m.extra.celestial_quests[0] = 1;
        m.extra.celestial_quests[1] = 1;
        m.mob.exp = 1_500_000_000;
        m.mob.equip[0] = mk_item(1 + (i % 4) as i16, 0, 0, 0, 0, 0, 0);
        m.mob.equip[6] = mk_item(810, EF_SANC, 9, EF_DAMAGE, 45, 0, 0);
        m.mob.equip[7] = mk_item(910, EF_SANC, REF_12 as u8, EF_AC, 35, EF_SANC + 100, 1);
        m.mob.equip[13] = mk_item(3900 + (i % 8) as i16, 0, 0, 0, 0, 0, 0);
        m.mob.equip[14] = mk_item(2360 + (i % 20) as i16, 0, 50, 20, 0, 0, 0);
        m.affect[0].kind = if i % 4 == 0 { 28 } else { 4 };
        m.affect[0].time = (120 + i) as u32;
        m.affect[1].kind = 2;
        m.affect[1].time = 300;
        m.target_x = 2100 + (i % 15) as i32;
        m.target_y = 2100 + (i / 4) as i32;
        m.segment_x = m.target_x;
        m.segment_y = m.target_y;
        m.mob.carry[KILL_MARK].effects[0] = ItemEffect {
            effect: (20 + (i % 50)) as u8,
            value: i as u8,
        };
        m.mob.carry[KILL_MARK].effects[1] = ItemEffect {
            effect: 0,
            value: (i * 3) as u8,
        };
        m.mob.carry[KILL_MARK].effects[2].value = 1;
        m.party_list[0] = ((i % 40) + 1) as i16;
        ws.mob_grid.set(m.target_x, m.target_y, i as u16);
        ws.mobs[i] = m;
        ws.users[i] = u;
    }

    for i in 1000..=1080usize {
        let off = i - 1000;
        let mut m = ServerMob::default();
        write_prefix_u32(&mut m.mob.mob_name, b"Orc_", off as u32, 2);
        m.mode = MOB_PEACE;
        m.generate_index = (off % 64) as i32;
        m.mob.clan = (off % 9) as i8;
        let b = &mut m.mob.base_score;
        b.level = (40 + off) as i16;
        b.str_stat = 20;
        b.int_stat = 65;
        b.dex_stat = 50;
        b.con_stat = 40;
        b.ac = 120;
        b.damage = 180;
        b.max_hp = 2000;
        b.hp = 1500;
        b.max_mp = 200;
        b.mp = 200;
        b.attack_run = 0x24;
        m.mob.current_score = m.mob.base_score;
        m.route_type = (off % 7) as i32;
        if m.route_type == 5 {
            m.leader = (off % 20 + 1) as i32;
            m.summoner = m.leader;
            m.affect[0].kind = 24;
        }
        for s in 0..MAX_SEGMENT {
            m.segment_list_x[s] = 2100 + s as i32 * 3;
            m.segment_list_y[s] = 2100 + ((off % 5) * 2) as i32;
            m.segment_wait[s] = if s % 2 == 0 { 12 } else { 0 };
        }
        m.segment_x = m.segment_list_x[0];
        m.segment_y = m.segment_list_y[0];
        m.target_x = 2096 + (off % 24) as i32;
        m.target_y = 2096 + ((off / 8) * 2) as i32;
        if ws.mob_grid.get(m.target_x, m.target_y) == 0 {
            ws.mob_grid.set(m.target_x, m.target_y, i as u16);
        }
        m.mob.short_skill = [0, 255, 1, if off % 3 == 0 { 29 } else { 255 }];
        m.enemy_list[0] = ((off % 10) + 1) as i16;
        m.enemy_list[1] = ((off % 10) + 11) as i16;
        ws.mobs[i] = m;
    }

    for g in 0..16usize {
        let px = 2105 + (g % 5) as i32;
        let py = 2105 + (g / 5) as i32;
        let item = mk_item(
            if g == 0 {
                3145
            } else if g == 1 {
                5700
            } else {
                412 + g as i16
            },
            EF_SANC,
            7,
            0,
            0,
            0,
            0,
        );
        ws.ground_items[g] = GroundItem {
            item,
            pos_x: px,
            pos_y: py,
            state: if g % 2 == 0 { STATE_OPEN } else { STATE_CLOSED },
            height: (10 + g) as i32,
            rotate: (g % 4) as i32,
            ..GroundItem::default()
        };
        ws.item_grid.set(px, py, (10_000 + g) as u16);
    }

    if use_soa {
        ws.soa.sync_range(&ws.mobs, 1..=40);
        ws.soa.sync_range(&ws.mobs, 1000..=1080);
    }
    let br_state = i32::from(seed.is_multiple_of(5));
    let rvr_state = if seed.is_multiple_of(3) { 2 } else { 0 };
    let kefra_live = (seed % 2) as i32;
    let server_index = (seed % 4) as i32;
    (rng, br_state, rvr_state, kefra_live, server_index)
}
