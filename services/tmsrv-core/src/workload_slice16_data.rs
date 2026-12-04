//! Game-tree asset loader and Slice 16 language strings for `workload_slice16`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::packets::copy_cstr_prefix;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{MAX_ITEMLIST, NAME_LENGTH};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE16_LANG_TXT: &[u8] = b"\
80 _NN_Wrong_Trade_Packet1\tWrong trade packet\n\
81 _NN_Only_With_Guild_Master\tOnly with guild master\n\
82 _NN_Already_Trading\tAlready trading\n\
83 _NN_Havent_Money_So_Much\tHavent money so much\n\
84 _NN_Opponent_Havent_Money\tOpponent havent money\n\
85 _NN_Each_Of_You_Havent_Space\tEach of you havent space\n\
86 _NN_You_Have_No_Space_To_Trade\tNo space to trade\n\
87 _NN_Opponent_Have_No_Space_To\tOpponent no space to trade\n\
91 _NN_Not_Connected\tNot connected\n\
113 _NN_Not_Enough_Money\tNot enough money\n\
115 _NN_He_Is_Not_Merchant\tHe is not merchant\n\
144 _NN_Only_Guild_Master_Can\tOnly guild master can\n\
145 _NN_Disqualified_By_Guild_Master\tDisqualified by guild master\n\
146 _NN_Disqualify\tDisqualify\n\
148 _NN_Deprivate\tDeprivate\n\
165 _NN_Deny_Whisper\tDeny whisper\n\
170 _NN_CantWhenAutoTrade\tCant when auto trade\n\
171 _NN_ItemSold\tItem sold\n\
172 _NN_OnlyVillage\tOnly village\n\
266 _NN_Only_Sunday\tOnly sunday\n\
273 _NN_Cant_get_more_than_2G\tCant get more than 2G\n\
331 _NN_Cant_trade_pkmode\tCant trade pkmode\n\
379 _NN_Cant_MoveItem\tCant move item\n\
492 _NN_NEWBIEEVENTSERVER\tNewbie event server\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice16::run_workload_slice16`].
pub struct Slice16GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

fn ensure_item(items: &mut ItemList, id: usize, name: &[u8], price: i32) {
    if id == 0 || id >= MAX_ITEMLIST {
        return;
    }
    let e = &mut items.entries_mut()[id];
    if e.name[0] == 0 {
        copy_cstr_prefix(&mut e.name[..NAME_LENGTH], name);
    }
    if e.price <= 0 {
        e.price = price;
    }
}

impl Slice16GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, `AttributeMap.dat`, and Slice 16 messages.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let mut items = ItemList::new();
        let main_bytes = fs::read(common.join("itemlist.csv"))?;
        items.apply_csv(&String::from_utf8_lossy(&main_bytes), &effects);

        ensure_item(&mut items, 1, b"Body1", 100);
        ensure_item(&mut items, 412, b"PoeiraOri", 5000);
        ensure_item(&mut items, 413, b"PoeiraLac", 8000);
        ensure_item(&mut items, 911, b"ShopSword", 40000);
        ensure_item(&mut items, 2330, b"Mount2330", 50000);
        ensure_item(&mut items, 3467, b"Bag2", 10000);
        ensure_item(&mut items, 3980, b"Temp3980", 1000);
        ensure_item(&mut items, 4150, b"Temp4150", 1000);

        let spells = load_skill_data_file(&common.join("SkillData.csv")).unwrap_or_default();
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat")).unwrap_or_else(|_| AttributeMap::new());
        let lang = LanguageTable::from_txt_bytes(SLICE16_LANG_TXT);

        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
