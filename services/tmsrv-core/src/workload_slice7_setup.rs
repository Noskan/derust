//! Asset loading and deterministic seed world setup for `workload_slice7`.

use std::path::{Path, PathBuf};
use std::{fs, io};

use dbsrv_core::guild::GuildInfo;
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};

use crate::dispatch::BroadcastSoA;
use crate::entities::{GroundItem, MobPosSoA, ServerMob, UserSessionView};
use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::loaders::runtime_files::MobMercEntry;
use crate::loaders::world_tables::{SUMMON_TEMPLATE_NAMES, SummonTable};
use crate::metrics::rejects::TmRejects;
use crate::systems::castle_zakum::read_castle_quest_file;
use crate::systems::sim_soa::SimTickSoA;
use crate::systems::spawn_soa::{CastleQuestEntry, CastleZakumState, NpcGenRuntime, SpawnSoA, WarTowerState};
use crate::tables::effects::{EF_KEYID, EF_QUEST, EF_SANC, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{
    MAX_GUILDZONE, MAX_MOB, MAX_SERVER, MAX_SUMMONLIST, MAX_USER, MOB_EMPTY, MOB_USER, STATE_CLOSED, USER_PLAY,
};
use crate::workload_slice7_sink::load_base_npcgen;
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::grid::{ItemGrid, MobGrid};
use crate::world::terrain::{AttributeMap, HeightMap};

const SLICE7_LANG_TXT: &[u8] = b"\
31 _NN_Cant_Create_More_Summons\tNo more summons\n33 _NN_Party_Full_Cant_Summon\tParty full\n\
53 _NN_Level_Up\tLevel Up!\n79 _NN_No_Key\tNo key\n163 _SN_CastleQuest_Killed\t%s killed Zakum\n\
164 _NN_CastleQuest_Initialize\tCastleQuest init\n222 _SD_Zakum_Quest_by_S_N\tZakum by %s (%d)\n\
273 _NN_Cant_get_more_than_2G\tGold cap 2G\n294 _DN_receive_D_gold\tGot %d gold\n\
425 _DN_BASEWORSTART\tWar start!\n473 _NS_GETEXP\tGot %d exp\n501 _DN_CHANNELWAR_BEGIN\tWar in %d min\n\
536 _SS_BASEWORKILLTOWER\t%s (%s) took tower\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice7::run_workload_slice7`].
pub struct Slice7GameData {
    pub npc_dir: PathBuf,
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
    pub summon_table: [Mob; MAX_SUMMONLIST],
    pub summon_max_hp: [i32; MAX_SUMMONLIST],
    pub base_npc_gen: Vec<NpcGenRuntime>,
    pub castle_quests: Vec<CastleQuestEntry>,
    pub mob_merc: Vec<MobMercEntry>,
    pub guild_zones_tax_charge: [(i32, i32, i32); MAX_GUILDZONE],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
    pub guild_war: Vec<u16>,
    pub guild_ally: Vec<u16>,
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

pub(crate) fn set_cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}

impl Slice7GameData {
    /// Loads game tables, `CastleQuest.txt`, `BaseSummon`, and `NPCGener.txt` + `npc/` templates from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let npc_dir = run.join("npc");
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat"))?;
        let lang = LanguageTable::from_txt_bytes(SLICE7_LANG_TXT);
        let castle_quests = read_castle_quest_file(&common.join("Settings").join("CastleQuest.txt"));

        let (sum_tbl, _) = SummonTable::load_from_dir(&run.join("BaseSummon"), None);
        let mut summon_table: [Mob; MAX_SUMMONLIST] = std::array::from_fn(|_| Mob::default());
        for (i, slot) in summon_table.iter_mut().enumerate().take(40) {
            let mut m = sum_tbl.get(i).cloned().unwrap_or_default();
            if m.mob_name[0] == 0 {
                set_cstr(&mut m.mob_name, SUMMON_TEMPLATE_NAMES[i].as_bytes());
            }
            if m.current_score.max_hp <= 0 {
                m.current_score.max_hp = 500 + (i as i32) * 25;
            }
            m.base_score.max_hp = m.current_score.max_hp;
            m.current_score.hp = m.current_score.max_hp;
            *slot = m;
        }

        let summon_max_hp = std::array::from_fn(|i| summon_table[i].current_score.max_hp);
        let base_npc_gen = load_base_npcgen(&run, &npc_dir)?;
        let mut guild_names = GuildNameTable::new();
        for g in 0..64 {
            guild_names.set_server_guild_name(0, 0, g, format!("Guild_{g:02}").as_bytes());
        }
        let guild_zones_tax_charge = std::array::from_fn(|z| (5 + z as i32, 0, 10 + z as i32));
        let mut merc = MobMercEntry {
            generate_index: 10,
            ..MobMercEntry::default()
        };
        set_cstr(&mut merc.mob_name, b"Merc_Zakum");
        merc.carry[0] = mk_item(5338, 0, 0, 0, 0, 0, 0);
        (merc.max_stock[0], merc.stock[0]) = (5, 5);

        Ok(Self {
            npc_dir,
            items,
            spells,
            attr,
            lang,
            guild_names,
            summon_table,
            summon_max_hp,
            base_npc_gen,
            castle_quests,
            mob_merc: vec![merc],
            guild_zones_tax_charge,
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_war: vec![0u16; 65_536],
            guild_ally: vec![0u16; 65_536],
        })
    }
}

pub(crate) struct Slice7Workspace {
    pub mobs: Vec<ServerMob>,
    pub users: Vec<UserSessionView>,
    pub ground_items: Vec<GroundItem>,
    pub mob_grid: MobGrid,
    pub item_grid: ItemGrid,
    pub heights: HeightMap,
    pub soa: BroadcastSoA,
    pub mob_pos_soa: MobPosSoA,
    pub sim_soa: SimTickSoA,
    pub spawn_soa: SpawnSoA,
    pub rejects: TmRejects,
    pub guild_info: Vec<GuildInfo>,
    pub guild_imposto_id: [usize; MAX_GUILDZONE],
    pub npc_gen: Vec<NpcGenRuntime>,
    pub war_tower: WarTowerState,
    pub castle_zakum: CastleZakumState,
    pub empty_mob_cursor: usize,
    pub player_slots: [usize; 24],
    pub sock_active: [bool; MAX_USER],
    pub user_play: [bool; MAX_USER],
}

fn fill_height_rect(h: &mut HeightMap, x0: i32, y0: i32, x1: i32, y1: i32, val: i8) {
    let (ox, oy, w, cells) = (h.pos_x, h.pos_y, h.width, h.cells_mut());
    for y in y0..y1 {
        let row = ((y - oy) * w) as usize;
        cells[row + (x0 - ox) as usize..row + (x1 - ox) as usize].fill(val);
    }
}

impl Slice7Workspace {
    pub fn new(data: &Slice7GameData) -> Self {
        let mobs = vec![ServerMob::default(); MAX_MOB];
        let mob_pos_soa = MobPosSoA::from_mobs(&mobs);
        let mut heights = HeightMap::new(2100, 1150, 560, 980);
        fill_height_rect(&mut heights, 2170, 1150, 2310, 1280, 2);
        fill_height_rect(&mut heights, 2100, 1700, 2660, 2130, 2);
        Self {
            mobs,
            users: vec![UserSessionView::default(); MAX_USER],
            ground_items: vec![GroundItem::default(); 8],
            mob_grid: MobGrid::new(2100, 1150, 560, 980),
            item_grid: ItemGrid::new(2100, 1150, 560, 980),
            heights,
            soa: BroadcastSoA::with_capacity(MAX_USER),
            mob_pos_soa,
            sim_soa: SimTickSoA::with_capacity(MAX_MOB),
            spawn_soa: SpawnSoA::with_capacity(MAX_MOB),
            rejects: TmRejects::new(),
            guild_info: vec![GuildInfo::default(); 64],
            guild_imposto_id: [0; MAX_GUILDZONE],
            npc_gen: data.base_npc_gen.clone(),
            war_tower: WarTowerState::default(),
            castle_zakum: CastleZakumState {
                quests: data.castle_quests.clone(),
                ..CastleZakumState::default()
            },
            empty_mob_cursor: MAX_USER,
            player_slots: [0; 24],
            sock_active: [false; MAX_USER],
            user_play: [false; MAX_USER],
        }
    }
}

pub(crate) fn setup_seed_world(ws: &mut Slice7Workspace, data: &Slice7GameData, seed: u32, use_soa: bool) -> W2Rng {
    let rng = W2Rng::new(seed.wrapping_mul(2_654_435_761).wrapping_add(17));
    ws.mob_grid.clear();
    ws.item_grid.clear();
    ws.guild_imposto_id = [0; MAX_GUILDZONE];
    ws.user_play.fill(false);
    ws.sock_active.fill(false);

    for (i, m) in ws.mobs.iter_mut().enumerate() {
        if m.mode != MOB_EMPTY
            || m.generate_index != 0
            || m.mob.mob_name[0] != 0
            || m.leader != 0
            || m.party_list[0] != 0
            || m.target_x != 0
        {
            *m = ServerMob::default();
            if use_soa {
                ws.mob_pos_soa.sync_slot(i, m);
            }
        }
    }
    ws.users.iter_mut().for_each(|u| *u = UserSessionView::default());
    ws.ground_items.iter_mut().for_each(|it| *it = GroundItem::default());
    for (dst, src) in ws.npc_gen.iter_mut().zip(&data.base_npc_gen) {
        dst.entry.current_num_mob = 0;
        dst.entry.minute_generate = src.entry.minute_generate;
    }
    for (g, gi) in ws.guild_info.iter_mut().enumerate() {
        *gi = GuildInfo {
            fame: 10 + g as i16,
            ..GuildInfo::default()
        };
    }

    for (k, slot) in ws.player_slots.iter_mut().enumerate() {
        let i = 1 + k * 10;
        *slot = i;
        ws.users[i] = UserSessionView {
            mode: USER_PLAY,
            sock_active: true,
            req_mp: 500,
            req_hp: 10_000,
            ..UserSessionView::default()
        };
        (ws.user_play[i], ws.sock_active[i]) = (true, true);

        let m = &mut ws.mobs[i];
        set_cstr(&mut m.mob.mob_name, format!("Hero{k:02}").as_bytes());
        m.mode = MOB_USER;
        m.mob.class = (k % 4) as u8;
        m.mob.clan = 7;
        m.mob.guild = if k == 5 { 0 } else { (10 + (k % 4)) as u16 };
        m.guild_disable = i32::from(k == 7);
        m.mob.base_score.level = (100 + k * 3) as i16;
        (
            m.mob.base_score.max_hp,
            m.mob.base_score.hp,
            m.mob.base_score.max_mp,
            m.mob.base_score.mp,
        ) = (20_000, 15_000, 2_000, 1_600);
        (m.mob.base_score.int_stat, m.mob.base_score.dex_stat) = (500, 200);
        m.mob.base_score.special[2] = 300;
        m.mob.current_score = m.mob.base_score;
        m.extra.class_master = ((k % 3) + 1) as i16;
        (m.target_x, m.target_y) = (2210 + (k as i32) * 2, 2050 + (k as i32 % 4));
        (m.last_x, m.last_y) = (m.target_x, m.target_y);
        m.mob.equip[0] = mk_item(1 + (k % 4) as i16, 0, 0, 0, 0, 0, 0);
        m.mob.equip[13] = mk_item([786, 1936, 1937][k % 3], EF_SANC, 4, 0, 0, 0, 0);
        m.mob.equip[14] = mk_item(2360, 80, 0, 20, 0, 15, 0);
        if k % 4 == 0 {
            m.mob.equip[15] = mk_item((543 + (k % 6)) as i16, 0, 0, 0, 0, 0, 0);
            m.affect[0] = Affect {
                kind: 18,
                level: 0,
                value: 0,
                time: 30,
            };
        }
        if k < 4 {
            m.mob.carry[0] = mk_item(773, EF_KEYID, (10 + k) as u8, EF_QUEST, 0, 0, 0);
        }
        ws.mob_grid.set(m.target_x, m.target_y, i as u16);
    }
    ws.mobs[ws.player_slots[0]].party_list[0] = ws.player_slots[3] as i16;
    ws.mobs[ws.player_slots[3]].leader = ws.player_slots[0] as i32;

    for g in 1..=4 {
        ws.ground_items[g].item = mk_item(772 + (g % 2) as i16, EF_KEYID, (9 + g) as u8, 0, 0, 0, 0);
        (
            ws.ground_items[g].pos_x,
            ws.ground_items[g].pos_y,
            ws.ground_items[g].state,
        ) = (2225 + g as i32, 1210, STATE_CLOSED);
    }
    ws.war_tower = WarTowerState {
        newbie_event_server: 1,
        gtorre_hour: 20,
        ..WarTowerState::default()
    };
    ws.castle_zakum = CastleZakumState {
        quests: data.castle_quests.clone(),
        ..CastleZakumState::default()
    };
    ws.empty_mob_cursor = MAX_USER + ((seed as usize * 137) % (MAX_MOB - MAX_USER - 200));

    if use_soa {
        ws.soa.sync_from_world(&ws.users, &ws.mobs);
        ws.spawn_soa.reset_empty(MAX_MOB);
        ws.sim_soa.affect_active_mask.fill(0);
        for &i in &ws.player_slots {
            ws.mob_pos_soa.sync_slot(i, &ws.mobs[i]);
            if i < ws.sim_soa.affect_active_mask.len() {
                ws.sim_soa.affect_active_mask[i] = SimTickSoA::compute_affect_mask(&ws.mobs[i]);
            }
        }
    }
    rng
}
