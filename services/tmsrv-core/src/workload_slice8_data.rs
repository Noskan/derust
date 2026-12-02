//! Game-tree asset loader for `workload_slice8` (`Slice8GameData`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::loaders::npc_gen::parse_npc_gener_bytes;
use crate::loaders::read_mob_file;
use crate::loaders::runtime_files::MobMercEntry;
use crate::loaders::world_tables::{SUMMON_TEMPLATE_NAMES, SummonTable};
use crate::systems::castle_zakum::read_castle_quest_file;
use crate::systems::spawn_soa::{CastleQuestEntry, NpcGenRuntime};
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spawn_tables::GTORRE;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{MAX_GRIDX, MAX_GRIDY, MAX_GUILDZONE, MAX_NPCGENERATOR, MAX_SERVER, MAX_SUMMONLIST};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::{AttributeMap, HeightMap};

const SLICE8_LANG_TXT: &[u8] = b"\
4 _NN_Watching_Town_Success\tTerra Mistica ok!\n\
53 _NN_Level_Up\tLevel Up!\n\
141 _NN_Below_lv20_No_Exp_Loss\tBelow lv no exp loss\n\
142 _DN_lose_D_exp\tLose %d exp\n\
143 _NN_In_Arena_No_Exp_Loss\tArena no exp loss\n\
163 _SN_CastleQuest_Killed\t%s killed Zakum\n\
164 _NN_CastleQuest_Initialize\tCastleQuest init\n\
175 _SSD_S_get_S_D\t%s got %s (%d)\n\
181 _NN_King1_Killed\tKing1 killed\n\
182 _NN_King2_Killed\tKing2 killed\n\
198 _SSD_S_get_S\t%s got %s\n\
207 _DD_PKPointPlus\tPK %d +%d\n\
208 _DD_PKPointMinus\tPK %d -%d\n\
222 _SD_Zakum_Quest_by_S_N\tZakum by %s (%d)\n\
263 _NN_Mount_Level\tMount level up!\n\
273 _NN_Cant_get_more_than_2G\tGold cap 2G\n\
294 _DN_receive_D_gold\tGot %d gold\n\
378 _SN_End_Khepra\t%s defeated Kefra\n\
455 _NN_KINGDOM_BLUE\tBlue\n\
456 _NN_KINGDOM_RED\tRed\n\
473 _NS_GETEXP\tGot %d exp\n\
506 _SN_KINGDOMWAR_DROP_\tRvR winner: %s\n\
536 _SS_BASEWORKILLTOWER\t%s (%s) took tower\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice8::run_workload_slice8`].
pub struct Slice8GameData {
    pub npc_dir: PathBuf,
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub heights: HeightMap,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
    pub summon_table: [Mob; MAX_SUMMONLIST],
    pub summon_max_hp: [i32; MAX_SUMMONLIST],
    pub base_npc_gen: Vec<NpcGenRuntime>,
    pub castle_quests: Vec<CastleQuestEntry>,
    pub mob_merc: Vec<MobMercEntry>,
    pub guild_zones_tax_charge: [(i32, i32, i32); MAX_GUILDZONE],
    pub charged_guild_list: [[i32; MAX_GUILDZONE]; MAX_SERVER],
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

fn load_cached_mob(npc_dir: &Path, cache: &mut HashMap<Vec<u8>, Mob>, name: &[u8]) -> Option<Mob> {
    let trimmed = &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())];
    if trimmed.is_empty() {
        return None;
    }
    if let Some(m) = cache.get(trimmed) {
        return Some(m.clone());
    }
    let m = read_mob_file(npc_dir, std::str::from_utf8(trimmed).ok()?, None)?;
    cache.insert(trimmed.to_vec(), m.clone());
    Some(m)
}

fn fill_height_rect(heights: &mut HeightMap, x0: i32, y0: i32, x1: i32, y1: i32, val: i8) {
    let w = heights.width as usize;
    let cells = heights.cells_mut();
    for y in y0..y1 {
        let row = (y as usize) * w;
        cells[row + x0 as usize..row + x1 as usize].fill(val);
    }
}

impl Slice8GameData {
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
        let lang = LanguageTable::from_txt_bytes(SLICE8_LANG_TXT);
        let castle_quests = read_castle_quest_file(&common.join("Settings").join("CastleQuest.txt"));

        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        fill_height_rect(&mut heights, 2100, 1700, 2660, 2130, 2);
        fill_height_rect(&mut heights, 2170, 1150, 2310, 1280, 2);
        fill_height_rect(&mut heights, 2335, 3895, 2396, 3956, 2);
        fill_height_rect(&mut heights, 1015, 1910, 1295, 2185, 2);
        fill_height_rect(&mut heights, 1024, 128, 1408, 384, 2);
        fill_height_rect(&mut heights, 190, 145, 245, 235, 2);
        fill_height_rect(&mut heights, 775, 3590, 895, 3700, 2);
        fill_height_rect(&mut heights, 3340, 1070, 3455, 1650, 2);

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

        let gen_bytes = fs::read(run.join("NPCGener.txt"))?;
        let parsed = parse_npc_gener_bytes(&gen_bytes, false);
        let mut cache = HashMap::new();
        let mut base_npc_gen: Vec<NpcGenRuntime> = parsed
            .into_iter()
            .take(MAX_NPCGENERATOR)
            .map(|entry| {
                let leader = load_cached_mob(&npc_dir, &mut cache, &entry.leader_name).unwrap_or_default();
                let follower = load_cached_mob(&npc_dir, &mut cache, &entry.follower_name).unwrap_or_default();
                NpcGenRuntime {
                    entry,
                    leader,
                    follower,
                }
            })
            .collect();
        while base_npc_gen.len() < 6000 {
            base_npc_gen.push(NpcGenRuntime {
                entry: Default::default(),
                leader: Mob::default(),
                follower: Mob::default(),
            });
        }
        let fallback_leader = base_npc_gen[0].leader.clone();
        for (g, rt) in base_npc_gen.iter_mut().enumerate().take(6000) {
            if rt.leader.mob_name[0] == 0 {
                rt.leader = fallback_leader.clone();
            }
            for seg in 1..4 {
                rt.entry.segment_list_x[seg] = 0;
                rt.entry.segment_list_y[seg] = 0;
                rt.entry.segment_range[seg] = 0;
                rt.entry.segment_wait[seg] = 0;
            }
            rt.entry.segment_action = [[0; 80]; 5];
            rt.entry.fight_action = [[0; 80]; 4];
            rt.entry.flee_action = [[0; 80]; 4];
            rt.entry.die_action = [[0; 80]; 4];
            if rt.entry.max_num_mob <= 0 {
                rt.entry.max_num_mob = 20;
            }
            rt.entry.min_group = 0;
            rt.entry.max_group = 0;
            rt.entry.mode = 1;
            if rt.entry.segment_list_x[0] < 2100 || rt.entry.segment_list_x[0] > 2600 {
                rt.entry.segment_list_x[0] = 2240 + (g % 20) as i32;
            }
            if rt.entry.segment_list_y[0] < 1700 || rt.entry.segment_list_y[0] > 2100 {
                rt.entry.segment_list_y[0] = 2060 + (g % 20) as i32;
            }
            rt.entry.current_num_mob = 0;
        }
        for (g, rt) in base_npc_gen.iter_mut().enumerate().take(16) {
            set_cstr(&mut rt.entry.die_action[0], format!("Avenge {g}!").as_bytes());
        }
        base_npc_gen[GTORRE].entry.segment_list_x[0] = 2490;
        base_npc_gen[GTORRE].entry.segment_list_y[0] = 1885;
        base_npc_gen[GTORRE].entry.segment_range[0] = 2;

        let mut guild_names = GuildNameTable::new();
        for g in 0..64usize {
            guild_names.set_server_guild_name(0, 0, g, format!("Guild_{g:02}").as_bytes());
        }

        let guild_zones_tax_charge = std::array::from_fn(|z| (5 + z as i32, 0, 10 + z as i32));
        Ok(Self {
            npc_dir,
            items,
            spells,
            attr,
            heights,
            lang,
            guild_names,
            summon_table,
            summon_max_hp,
            base_npc_gen,
            castle_quests,
            mob_merc: Vec::new(),
            guild_zones_tax_charge,
            charged_guild_list: [[0; MAX_GUILDZONE]; MAX_SERVER],
            guild_ally: vec![0; 65536],
        })
    }
}
