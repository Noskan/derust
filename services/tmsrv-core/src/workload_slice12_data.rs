//! Game-tree asset loader and language table for `workload_slice12`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::terrain::AttributeMap;

const SLICE12_LANG_TXT: &[u8] = b"\
23 _NN_Bad_Network_Packets\tBad packets\n\
130 _NN_Try_Reconnect\tTry reconnect\n\
131 _NN_No_Account_With_That_Name\tNo account\n\
132 _SN_Blocked_Account\tBlocked %s\n\
133 _NN_Wrong_Password\tWrong password\n\
134 _NN_Your_Account_From_Others\tFrom others\n\
161 _NN_Disabled_Account\tDisabled\n\
172 _NN_OnlyVillage\tOnly village\n\
174 _NN_Only_Once_Per_Day\tOnce per day\n\
178 _NN_My_King_Bless1\tKing bless 1\n\
272 _NN_Item_Arrived\tItem arrived\n\
307 _NN_NoEmptySlot\tNo empty slot\n\
378 _SN_End_Khepra\tKefra killed %s\n\
404 _NN_Cash_ChargeOk\tCash ok\n\
430 _NN_CANT_USE_ID\tCant use id\n\
455 _NN_KINGDOM_BLUE\tBlue\n\
456 _NN_KINGDOM_RED\tRed\n\
506 _SN_KINGDOMWAR_DROP_\tRvR bonus %s\n\
522 _NN_MAC_Block\tMAC block\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice12::run_workload_slice12`].
pub struct Slice12GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
}

impl Slice12GameData {
    /// Loads `Common/itemlist.csv`, `ItemEffect.h`, `SkillData.csv`, and Slice 12 language strings.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = AttributeMap::default();
        let lang = LanguageTable::from_txt_bytes(SLICE12_LANG_TXT);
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
