//! Game-tree asset loader and Slice 17 language strings (`Language.h`) for `workload_slice17`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE17_LANG_TXT: &[u8] = b"\
75 _NN_Cant_Refine_More\tCant refine more\n\
86 _NN_You_Have_No_Space_To_Trade\tNo space to trade\n\
158 _NN_Processing_Complete\tProcessing complete\n\
204 _DN_D_Cost\tCost %d gold\n\
269 _NN_CombineFailed\tCombine failed\n\
270 _SS_CombineSucceed\t%s succeed combine %s\n\
271 _NN_Wrong_Combination\tWrong combination\n\
462 _SS_Combin_12Succ\tCombine +12 succeed\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice17::run_workload_slice17`].
pub struct Slice17GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice17GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, `AttributeMap.dat`, and Slice 17 messages.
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
        let lang = LanguageTable::from_txt_bytes(SLICE17_LANG_TXT);
        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
