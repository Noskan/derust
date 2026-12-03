//! Game-tree asset loader and Slice 25 Language strings for `workload_slice25`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE25_LANG_TXT: &[u8] = b"\
86 _NN_You_Have_No_Space_To_Trade\tNo space to trade\n\
91 _NN_Not_Connected\tNot connected\n\
352 _NN_Chat_Prohibition\tChat prohibited\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice25::run_workload_slice25`].
pub struct Slice25GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice25GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap` + `(2101, 2101)` marker, and Slice 25 strings.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let mut items = ItemList::new();
        let main_bytes = fs::read(common.join("itemlist.csv"))?;
        items.apply_csv(&String::from_utf8_lossy(&main_bytes), &effects);

        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let _ = load_attribute_map_file(&run.join("AttributeMap.dat"));
        let mut attr = AttributeMap::new();
        attr.set_cell((2101 >> 2) & 0x3FF, (2101 >> 2) & 0x3FF, 0x45);
        let lang = LanguageTable::from_txt_bytes(SLICE25_LANG_TXT);

        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
