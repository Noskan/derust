//! Game-tree asset loader and Slice 20 language strings (`Language.h`) for `workload_slice20`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE20_LANG_TXT: &[u8] = b"\
3 _NN_Get_Watching_Town_Mission\tWatching town mission\n\
6 _NN_Qest06Complete\tQuest06 complete\n\
69 _NN_Monster_Attaking_Us_Help\tHelp monsters attacking\n\
71 _NN_Youve_Done_It_Already\tDone already\n\
86 _NN_You_Have_No_Space_To_Trade\tNo space\n\
113 _NN_Not_Enough_Money\tNot enough money\n\
152 _NN_Need_1000000_Gold\tNeed 1M gold\n\
153 _NN_Hurry_Helping_them\tHurry helping\n\
154 _NN_Party_Only\tParty only\n\
155 _NN_Need_Pure_Divine\tNeed pure divine\n\
156 _NN_Initialize_Skill\tInitialize skill\n\
157 _NN_Need_10_Particle\tNeed 10 particle\n\
158 _NN_Processing_Complete\tProcessing complete\n\
165 _NN_Deny_Whisper\tWhisper denied\n\
166 _NN_Need_5000000_Gold\tNeed 5M gold\n\
170 _NN_CantWhenAutoTrade\tCant when auto trade\n\
193 _NN_Battle_In_Progress\tBattle in progress\n\
222 _SD_Zakum_Quest_by_S_N\tZakum %s +%d\n\
223 _NN_Zakum_Quest_empty\tZakum empty\n\
228 _NN_Only_By_Water_Scroll\tOnly by water scroll\n\
230 _NN_NewbieQuest_Already1\tNbAlready1\n\
231 _NN_NewbieQuest_Cheerup1\tNbCheer1\n\
232 _NN_NewbieQuest_Complete1\tNbComplete1\n\
233 _NN_NewbieQuest_Reward1\tNbReward1\n\
234 _NN_NewbieQuest_Already2\tNbAlready2\n\
235 _NN_NewbieQuest_Cheerup2\tNbCheer2\n\
236 _NN_NewbieQuest_Complete2\tNbComplete2\n\
237 _NN_NewbieQuest_Reward2\tNbReward2\n\
238 _NN_NewbieQuest_Already3\tNbAlready3\n\
239 _NN_NewbieQuest_Cheerup3\tNbCheer3\n\
240 _NN_NewbieQuest_Complete3\tNbComplete3\n\
241 _NN_NewbieQuest_Reward3\tNbReward3\n\
242 _NN_NewbieQuest_Already4\tNbAlready4\n\
243 _NN_NewbieQuest_Cheerup4\tNbCheer4\n\
244 _NN_NewbieQuest_Complete4\tNbComplete4\n\
245 _NN_NewbieQuest_Reward4\tNbReward4\n\
257 _NN_Cure_animals\tCure animals\n\
258 _DS_S_cure_price_D\t%s cure %d\n\
259 _NN_Cured\tCured\n\
260 _NN_Cure_failed\tCure failed\n\
298 _NN_Level_limit\tLevel limit\n\
340 _NN_Level_Limit2\tLevel limit 2\n\
383 _DN_Play_Quest\tQuest %s\n\
384 _NN_NoHave_Quest\tNo have quest\n\
477 _SN_WANTEQUIPITEM\tEquip %s\n\
519 _SN_BRINGITEM\tBring %s\n\
524 _SN_NEEDCLASS\tNeed %s\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice20::run_workload_slice20`].
pub struct Slice20GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice20GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap`, and Slice 20 messages.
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
        let lang = LanguageTable::from_txt_bytes(SLICE20_LANG_TXT);
        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
