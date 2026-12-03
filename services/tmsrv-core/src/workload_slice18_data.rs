//! Game-tree asset loader and Slice 18 language strings (`Language.h`) for `workload_slice18`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE18_LANG_TXT: &[u8] = b"\
24 _NN_Only_Guild_Master_Can\tOnly guild master\n\
25 _NN_Champions_Cant_Challange\tChampion cant challenge\n\
30 _NN_Challanged\tChallenged\n\
57 _SS_Champion_And_Challanger\t%s vs %s\n\
58 _SN_No_Challanger\tNo challenger for %s\n\
86 _NN_You_Have_No_Space_To_Trade\tNo space\n\
91 _NN_Not_Connected\tNot connected\n\
119 _NN_Other_Partys_Member\tOther party member\n\
120 _NN_Have_Own_Party_Already\tHave own party\n\
121 _NN_Dropped_Current_Party_First\tDrop party first\n\
122 _NN_Partys_Full\tParty full\n\
168 _NN_Guild_Tax_0_to_30\tTax 0 to 30\n\
169 _DD_Set_Guild_Tax\tSet tax %d %d\n\
173 _NN_Only_Named_Guild\tOnly named guild\n\
174 _NN_Only_Once_PER_DAY\tOnly once per day\n\
187 _DS_S_Challanged\tBid %d by %s\n\
192 _DN_Need_1000000_For_Challange\tNeed %d fame\n\
215 _NN_Party_Level_Limit\tParty level limit\n\
273 _NN_Cant_get_more_than_2G\tCant get >2G\n\
353 _NN_No_Speak\tMuted\n\
390 _NN_NotEquip_Saturday\tNot on Sunday\n\
414 _I64D_TOWN_TAX\tTown tax %lld\n\
417 _NN_GIVE_TOWN_TAX\tTown tax collected\n\
422 _SN_JOINGUILD\tJoined guild %s\n\
514 _DN_ANOTHER_TOWNSPEOPLE\tAnother town\n\
526 _NN_ONLYTRADE\tOnly trade\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice18::run_workload_slice18`].
pub struct Slice18GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice18GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, `AttributeMap.dat`, and Slice 18 messages.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let mut items = ItemList::new();
        let main_bytes = fs::read(common.join("itemlist.csv"))?;
        items.apply_csv(&String::from_utf8_lossy(&main_bytes), &effects);

        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat")).unwrap_or_default();
        let lang = LanguageTable::from_txt_bytes(SLICE18_LANG_TXT);
        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
