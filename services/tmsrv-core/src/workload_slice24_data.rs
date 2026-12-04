//! Game-tree asset loader and Slice 24 Language strings for `workload_slice24`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE24_LANG_TXT: &[u8] = b"\
53 _NN_Level_Up\tLevel Up\n\
71 _NN_Youve_Done_It_Already\tDone already\n\
172 _NN_OnlyVillage\tOnly village\n\
178 _NN_My_King_Bless1\tKing bless 1\n\
205 _NN_Cant_with_armor\tCant with armor\n\
229 _NN_Party_Leader_Only\tLeader only\n\
295 _NN_Someone_is_on_quest\tSomeone on quest\n\
296 _NN_Only_at_tor_alter\tOnly tor alter\n\
298 _NN_Level_limit\tLevel limit\n\
340 _NN_Level_Limit2\tLevel limit 2\n\
345 _NN_CantEatMore\tCant eat more\n\
349 _NN_Night_Limited\tNight limited\n\
373 _DN_Level_Limit\tLevel limit %d\n\
382 _NN_Need_BeforeQuest\tNeed before quest\n\
383 _DN_Play_Quest\tPlay quest %s\n\
473 _NS_GETEXP\tGet exp %d\n\
476 _NN_FAILURE\tFailure\n\
532 _DD_NightmareTime\tNightmare %d %d\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice24::run_workload_slice24`].
pub struct Slice24GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice24GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap`, and Slice 24 strings.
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
        let attr = AttributeMap::new();
        let lang = LanguageTable::from_txt_bytes(SLICE24_LANG_TXT);

        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
