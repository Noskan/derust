//! Seed initialization, asset loading, and stack string helpers for `workload_slice5`.

use std::path::Path;
use std::{fs, io};

use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::metrics::rejects::TmRejects;
use crate::tables::effects::{EF_SANC, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::CLASS_MASTER_MORTAL;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{
    KILL_MARK, MAX_AUTOTRADE, MAX_GUILDZONE, MAX_SERVER, MAX_SUMMONLIST, MAX_USER, MOB_EMPTY, MOB_PEACE, MOB_USER,
    STATE_CLOSED, STATE_OPEN, USER_PLAY,
};
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::HeightMap;

const SLICE5_LANG_TXT: &[u8] = b"\
53 _NN_Level_Up\tLevel Up!\n\
54 _NN_3_Quarters_Bonus\t3/4 Bonus\n\
55 _NN_2_Quarters_Bonus\t2/4 Bonus\n\
56 _NN_1_Quarters_Bonus\t1/4 Bonus\n\
162 _NN_No_Guild_Members\tNo Guild Members\n\
218 _SN_Your_are_at_war\tAt war with %s\n\
219 _SN_War_to_S\tWar to %s\n\
220 _SN_War_from_S\tWar from %s\n\
283 _SN_Ally_to_S\tAlly to %s\n\
284 _SN_Ally_from_S\tAlly from %s\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice5::run_workload_slice5`].
pub struct Slice5GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
    pub guild_zones_tax_charge: [(i32, i32, i32); MAX_GUILDZONE],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
    pub summon_max_hp: Vec<i32>,
    pub npc_gen_resists: Vec<[u8; 4]>,
}

impl Slice5GameData {
    /// Loads `itemlist.csv`, `SkillData.csv`, and static guild/summon metadata from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let common = tree.join("Common");
        let run = tree.join("TMSRV").join("Run");
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let lang = LanguageTable::from_txt_bytes(SLICE5_LANG_TXT);
        let guild_names = GuildNameTable::new();

        let mut guild_zones_tax_charge = [(0, 0, 0); MAX_GUILDZONE];
        let mut charged_guild_list = [[0i32; MAX_GUILDZONE]; MAX_SERVER];
        for (z, slot) in guild_zones_tax_charge.iter_mut().enumerate() {
            let zi = z as i32;
            *slot = (5 + zi, 1 + (zi % 3), 10 + zi);
            charged_guild_list[0][z] = 10 + zi;
        }
        let summon_max_hp = (0..MAX_SUMMONLIST).map(|m| 500 + (m as i32) * 20).collect();

        Ok(Self {
            items,
            spells,
            lang,
            guild_names,
            guild_zones_tax_charge,
            charged_guild_list,
            guild_war: vec![0u16; 65536],
            guild_ally: vec![0u16; 65536],
            summon_max_hp,
            npc_gen_resists: Vec::new(),
        })
    }
}

pub(crate) struct Slice5Workspace {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub soa: BroadcastSoA,
    pub rejects: TmRejects,
    pub player_slots: [usize; 60],
    pub sock_active: [bool; MAX_USER],
}

impl Slice5Workspace {
    pub fn new() -> Self {
        Self {
            mobs: vec![ServerMob::default(); 1100],
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); 40],
            mob_grid: MobGrid::new(2020, 2020, 160, 160),
            item_grid: ItemGrid::new(2020, 2020, 160, 160),
            heights: HeightMap::new(2020, 2020, 160, 160),
            soa: BroadcastSoA::with_capacity(MAX_USER),
            rejects: TmRejects::new(),
            player_slots: [0; 60],
            sock_active: [false; MAX_USER],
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
pub(crate) fn fmt_prefix_u32(dst: &mut [u8], prefix: &[u8], val: u32, min_digits: usize) -> usize {
    dst.fill(0);
    let mut pos = prefix.len().min(dst.len());
    dst[..pos].copy_from_slice(&prefix[..pos]);
    let mut v = val;
    let mut digits = [b'0'; 10];
    let mut count = 0usize;
    while v > 0 || count < min_digits {
        digits[count] = b'0' + (v % 10) as u8;
        v /= 10;
        count += 1;
    }
    while count > 0 && pos < dst.len() {
        count -= 1;
        dst[pos] = digits[count];
        pos += 1;
    }
    pos
}

#[inline]
fn write_prefix_u32_z(dst: &mut [u8], prefix: &[u8], val: u32, min_digits: usize) {
    let cap = dst.len().saturating_sub(1);
    let len = fmt_prefix_u32(&mut dst[..cap], prefix, val, min_digits);
    dst[len..].fill(0);
}

#[inline]
fn write_prefix_u32_pair(dst: &mut [u8], prefix: &[u8], a: u32, min_a: usize, b: u32) {
    let cap = dst.len().saturating_sub(1);
    let mut pos = fmt_prefix_u32(&mut dst[..cap], prefix, a, min_a);
    if pos < cap {
        dst[pos] = b'_';
        pos += 1;
    }
    if pos < cap {
        let mut tail = [0u8; 16];
        let tlen = fmt_prefix_u32(&mut tail, b"", b, 1).min(cap - pos);
        dst[pos..pos + tlen].copy_from_slice(&tail[..tlen]);
    }
    dst[cap] = 0;
}

pub(crate) struct SeedWorldFlags {
    pub br_state: i32,
    pub rvr_state: i32,
    pub castle_state: i32,
    pub g_torre_state: i32,
    pub server_index: i32,
    pub current_weather: i32,
    pub newbie_event_server: i32,
    pub pista4_leaders: [i32; 3],
}

pub(crate) fn setup_seed_world(ws: &mut Slice5Workspace, seed: u32, use_soa: bool) -> SeedWorldFlags {
    ws.rejects.reset();
    ws.sock_active.fill(false);
    for u in &mut ws.users {
        *u = UserSessionView::default();
    }
    let hcells = ws.heights.cells_mut();
    for y in 2020..2180 {
        let row_off = ((y - 2020) as usize) * 160;
        for x in 2020..2180 {
            ws.mob_grid.set(x, y, 0);
            ws.item_grid.set(x, y, 0);
            hcells[row_off + ((x - 2020) as usize)] = (((x as u32 + y as u32 + seed) & 7) + 1) as i8;
        }
    }
    ws.mobs[0] = ServerMob::default();

    for k in 0..60usize {
        let i = 1 + k * 16;
        ws.player_slots[k] = i;
        let ki = k as i32;
        let ii = i as i32;

        let u = &mut ws.users[i];
        u.mode = USER_PLAY;
        u.sock_active = (k % 15) != 14;
        ws.sock_active[i] = u.sock_active;
        u.coin = 50_000 + ki * 123;
        u.king_chat = i32::from(k.is_multiple_of(11));
        u.party_chat = i32::from(k.is_multiple_of(13));
        u.trade_mode = i32::from(k.is_multiple_of(4));
        u.pk_mode = i32::from(k.is_multiple_of(5));
        write_prefix_u32_pair(&mut u.account_name, b"acc_", i as u32, 3, seed % 97);
        write_prefix_u32_pair(&mut u.auto_trade_title, b"Shop", i as u32, 1, seed % 99);
        u.auto_trade_tax = (k % 10) as i16;
        u.auto_trade_index = i as i16;
        for s in 0..MAX_AUTOTRADE {
            u.auto_trade_items[s] = mk_item(412 + s as i16, EF_SANC, 7, 0, 0, 0, 0);
            u.auto_trade_carry_pos[s] = s as i8;
            u.auto_trade_coin[s] = 1000 * (s as i32 + 1);
        }

        let mut m = ServerMob::default();
        write_prefix_u32_z(&mut m.tab, b"Title", k as u32, 1);
        write_prefix_u32_z(&mut m.mob.mob_name, b"Hero", k as u32, 2);
        m.mode = MOB_USER;
        m.mob.class = (k % 4) as u8;
        m.mob.clan = if k.is_multiple_of(3) {
            7
        } else if k % 3 == 1 {
            8
        } else {
            4
        };
        m.mob.guild = (10 + (k % 5)) as u16;
        m.mob.guild_level = if k.is_multiple_of(10) { 9 } else { (k % 9) as u8 };
        m.guild_disable = i32::from(k.is_multiple_of(11));
        m.mob.critical = (20 + k) as u8;
        m.mob.save_mana = (10 + k) as u8;
        m.mob.magic = (15 + k) as u8;
        m.mob.regen_hp = 5;
        m.mob.regen_mp = 4;
        m.mob.coin = 100_000 + ki * 500;
        m.mob.exp = 1_500_000_000;
        m.mob.special_bonus = 10;
        m.mob.score_bonus = 20;
        m.mob.skill_bonus = 5;
        m.mob.learned_skill[0] = (1 << 9) | (1 << 17);
        m.extra.hold = 12345 + ki;
        m.extra.divine_end = 1000;
        m.extra.class_master = CLASS_MASTER_MORTAL;
        m.extra.citizen = 1;
        m.mob.base_score.level = (100 + ki * 4) as i16;
        m.mob.base_score.max_hp = 30000 + ki * 200;
        m.mob.base_score.hp = 29000 + ki * 150;
        m.mob.base_score.max_mp = 1500;
        m.mob.base_score.mp = 1200;
        m.mob.current_score = m.mob.base_score;
        m.mob.equip[0] = mk_item(1 + (ki % 4) as i16, 0, 0, 0, 0, 0, 0);
        m.mob.equip[14] = mk_item(
            2360 + (ki % 10) as i16,
            ((k % 2) * 50) as u8,
            0,
            40,
            0,
            (k % 3) as u8,
            0,
        );
        m.mob.carry[0] = mk_item(412, EF_SANC, 9, 0, 0, 0, 0);
        m.mob.carry[KILL_MARK].effects[1].value = (k * 2) as u8;
        m.affect[0] = Affect {
            kind: 34,
            level: 1,
            value: 0,
            time: 35_000_000,
        };
        m.affect[1] = Affect {
            kind: 4,
            level: 0,
            value: 0,
            time: 300,
        };
        m.target_x = 2096 + (ki % 15);
        m.target_y = 2096 + (ki / 15) * 3;
        m.leader = if k.is_multiple_of(5) {
            0
        } else {
            (1 + ((k / 5) * 5) * 16) as i32
        };
        if k.is_multiple_of(5) {
            for (p, slot) in m.party_list.iter_mut().enumerate().take(4) {
                if k + p + 1 < 60 {
                    *slot = (1 + (k + p + 1) * 16) as i16;
                }
            }
        }
        ws.mob_grid.set(m.target_x, m.target_y, i as u16);
        ws.mobs[i] = m;
        let _ = ii;
    }

    for off in 0..80usize {
        let i = 1000 + off;
        let oi = off as i32;
        let mut m = ServerMob::default();
        write_prefix_u32_z(&mut m.mob.mob_name, b"Mob_", off as u32, 2);
        m.mode = if off.is_multiple_of(9) { MOB_EMPTY } else { MOB_PEACE };
        m.mob.clan = (oi % 9) as i8;
        m.mob.base_score.max_hp = 2000;
        m.mob.base_score.hp = 1500;
        m.mob.current_score = m.mob.base_score;
        m.mob.equip[0] = mk_item(315 + (oi % 10) as i16, 0, 0, 0, 0, 0, 0);
        m.summoner = ws.player_slots[off % 60] as i32;
        m.leader = m.summoner;
        m.target_x = 2094 + (oi % 20);
        m.target_y = 2094 + (oi / 20) * 3;
        if ws.mob_grid.get(m.target_x, m.target_y) == 0 {
            ws.mob_grid.set(m.target_x, m.target_y, i as u16);
        }
        ws.mobs[i] = m;
    }

    for g in 1..=32usize {
        let gi = g as i32;
        let px = 2095 + (gi % 16);
        let py = 2095 + (gi / 8) * 3;
        ws.ground_items[g] = GroundItem {
            mode: if g.is_multiple_of(5) { 0 } else { 1 },
            pos_x: px,
            pos_y: py,
            state: if g.is_multiple_of(2) { STATE_OPEN } else { STATE_CLOSED },
            item: mk_item(412 + g as i16, EF_SANC, 7, 0, 0, 0, 0),
            ..GroundItem::default()
        };
        ws.item_grid.set(px, py, g as u16);
    }

    if use_soa {
        ws.soa.sync_from_world(&ws.users, &ws.mobs);
    }

    SeedWorldFlags {
        br_state: i32::from(seed.is_multiple_of(5)),
        rvr_state: if seed.is_multiple_of(3) { 2 } else { 0 },
        castle_state: i32::from(seed.is_multiple_of(4)),
        g_torre_state: i32::from(seed.is_multiple_of(7)),
        server_index: (seed % 4) as i32,
        current_weather: (seed % 3) as i32,
        newbie_event_server: i32::from(seed.is_multiple_of(6)),
        pista4_leaders: [ws.player_slots[0] as i32, ws.player_slots[1] as i32, 0],
    }
}
