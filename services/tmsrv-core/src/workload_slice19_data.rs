//! Game-tree asset loader and Slice 19 language strings (`Language.h`) for `workload_slice19`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE19_LANG_TXT: &[u8] = b"\
24 _NN_Only_Guild_Master_can\tOnly guild master\n\
52 _SN_Summoned_By_S\tSummoned by %s\n\
89 _NN_Summon\tsummon\n\
90 _NN_Cant_Use_Killed\tCant use killed\n\
91 _NN_Not_Connected\tNot connected\n\
92 _NN_Cant_Use_To_Yourself\tCant use to yourself\n\
93 _NN_Cant_Use_To_Killed\tCant use to killed\n\
94 _NN_Only_To_Party_Or_Guild\tOnly party or guild\n\
95 _NN_Didnt_Learn_Summon_Skill\tNo summon skill\n\
96 _NN_Cant_Use_That_Here\tCant use here\n\
97 _NN_Too_High_Level\tToo high level\n\
99 _NN_Relocate\trelo\n\
100 _SN_S_Relocate_To_You\t%s relocated\n\
101 _NN_Reply\treply\n\
102 _NN_No_One_To_Reply\tNo one to reply\n\
104 _NN_Only_Guild_Member_Can\tOnly guild member\n\
144 _NN_Only_Guild_Master_Can\tOnly guild master\n\
145 _NN_Disqualified_By_Guild_Master\tDisqualified\n\
146 _NN_Disqualify\tDisqualify\n\
147 _NN_Haven_Guild_Medal\tAlready has medal\n\
148 _NN_Deprivate\tDeprivate\n\
165 _NN_Deny_Whisper\tWhisper denied\n\
173 _NN_Only_Named_Guild\tOnly named guild\n\
184 _NN_Kingdom\treino\n\
185 _NN_King\trei\n\
204 _DN_D_Cost\tCost %d\n\
216 _NN_Summon_Guild\tconvocar\n\
353 _NN_No_Speak\tMuted\n\
363 _DN_Show_Chao\tCP %d\n\
373 _DN_Level_Limit\tLevel limit %d\n\
383 _DN_Play_Quest\tQuest %s\n\
384 _NN_NoHave_Quest\tNo quest\n\
385 _NN_SND_MESSAGE\tSND\n\
420 _DN_CHANGE_COUNT\tNT %d\n\
421 _SN_CREATEGUILD\tCreated guild %s\n\
435 _NN_Check_User_Info\tCit:%d Fame:%d\n\
513 _DN_NO_TOWNSPEOPLE\tNo citizen\n\
526 _NN_ONLYTRADE\tOnly trade\n\
529 _NN_PINCODE_INVALID\tInvalid pin\n\
530 _NN_PINCODE_3TIMES\tPin 3 times\n\
533 _DN_REMAINDONATE\tWP %d\n\
535 _NN_GUILDCREATECLAN\tInvalid clan\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice19::run_workload_slice19`].
pub struct Slice19GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice19GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap`, and Slice 19 messages.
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
        let lang = LanguageTable::from_txt_bytes(SLICE19_LANG_TXT);
        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
