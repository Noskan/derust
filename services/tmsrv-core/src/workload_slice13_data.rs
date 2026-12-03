//! Game-tree asset loader and Slice 13 language strings for `workload_slice13`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE13_LANG_TXT: &[u8] = b"\
23 _NN_Bad_Network_Packets\tBad packets\n\
34 _NN_SelectCharacter\tSelect char\n\
36 _NN_Version_Not_Match_Rerun\tVersion %d mismatch\n\
37 _NN_3_Tims_Wrong_Pass\t3x wrong password\n\
38 _NN_Wait_Checking_Billing\tWait billing\n\
39 _DN_Not_Allowed_Account\tNot allowed %d\n\
40 _NN_Using_Other_Server_Group\tOther server group\n\
46 _NN_Newbie_zone\tNewbie zone\n\
47 _NN_Only_Guild_Members\tGuild members only\n\
105 _NN_Maximum_Point_Now\tMax point level\n\
106 _NN_Maximum_Point_200_Now\tMax point 200\n\
107 _NN_Cant_Learn_Other_Class_Skill\tWrong class skill\n\
108 _NN_Not_Enough_Skill_Point\tNo skill points\n\
109 _NN_Already_Learned_It\tAlready learned\n\
110 _NN_Need_More_Level_To_Learn\tNeed level\n\
111 _NN_Need_More_Mastery_To_Learn\tNeed mastery\n\
172 _NN_OnlyVillage\tOnly village\n\
191 _NN_Reconnect\tReconnect\n\
204 _DN_D_Cost\tCost %d gold\n\
206 _NN_Child_Pay\tChild pay limit\n\
331 _NN_Cant_trade_pkmode\tCant trade pkmode\n\
402 _NN_Only_OneSkillLearn\tOnly one 8th skill\n\
403 _NN_Befor_LearnSkill\tBefore learn skill\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice13::run_workload_slice13`].
pub struct Slice13GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
}

impl Slice13GameData {
    /// Loads `ItemList`, `ItemEffect.h`, `SkillData.csv`, `AttributeMap.dat`, and Slice 13 language strings.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat")).unwrap_or_default();
        let lang = LanguageTable::from_txt_bytes(SLICE13_LANG_TXT);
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
