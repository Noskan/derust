//! Game-tree asset loader and Slice 14 language strings for `workload_slice14`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE14_LANG_TXT: &[u8] = b"\
23 _NN_Bad_Network_Packets\tBad packets\n\
48 _NN_Cant_Summon_Dead_Person\tCant summon dead\n\
49 _NN_Summon_Not_Allowed_Here\tSummon not allowed\n\
50 _NN_Too_High_Level_To_Summon\tToo high level to summon\n\
52 _SN_Summoned_By_S\tSummoned by %s\n\
53 _NN_Level_Up\tLevel up!\n\
54 _NN_3_Quarters_Bonus\t3/4 bonus\n\
55 _NN_2_QUARTERS_BONUS\t2/4 bonus\n\
56 _NN_1_Quarters_Bonus\t1/4 bonus\n\
96 _NN_Cant_Use_That_Here\tCant use here\n\
170 _NN_CantWhenAutoTrade\tCant when auto trade\n\
209 _DN_CantKillUser\tCant kill user %d\n\
526 _NN_ONLYTRADE\tOnly trade\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice14::run_workload_slice14`].
pub struct Slice14GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
}

impl Slice14GameData {
    /// Loads `ItemList`, `ItemEffect.h`, `SkillData.csv`, `AttributeMap.dat`, and Slice 14 combat messages.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let mut spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        spells.as_mut_slice()[75].instance_type = 10;
        spells.as_mut_slice()[76].instance_type = 7;

        let mut attr = load_attribute_map_file(&run.join("AttributeMap.dat")).unwrap_or_default();
        let a1 = attr.get_world(1000, 1000);
        attr.set_cell(1000 >> 2, 1000 >> 2, a1 | 0x41);
        let a2 = attr.get_world(1000, 1004);
        attr.set_cell(1000 >> 2, 1004 >> 2, a2 | 0x41);
        let a3 = attr.get_world(2100, 2100);
        attr.set_cell(2100 >> 2, 2100 >> 2, a3 | 0x40);

        let lang = LanguageTable::from_txt_bytes(SLICE14_LANG_TXT);
        let guild_names = GuildNameTable::new();
        Ok(Self {
            items,
            spells,
            attr,
            lang,
            guild_names,
        })
    }
}
