//! Game-tree asset loader and Slice 15 language strings for `workload_slice15`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::packets::copy_cstr_prefix;
use crate::systems::item_handlers_state::{EF_DONATE, EF_HWORDCOIN, EF_LWORDCOIN};
use crate::tables::effects::{EF_KEYID, EF_VOLATILE, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::LevelItemTable;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::tables::{MAX_ITEMLIST, NAME_LENGTH};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE15_LANG_TXT: &[u8] = b"\
1 _NN_Get_Skill_Point\tGot skill point\n\
23 _NN_Bad_Network_Packets\tBad packets\n\
44 _NN_Cant_Deposit_That_Much\tCant deposit that much\n\
45 _NN_Cant_Withdraw_That_Much\tCant withdraw that much\n\
71 _NN_Youve_Done_It_Already\tDone it already\n\
72 _NN_Cant_Drop_Here\tCant drop here\n\
73 _NN_Guild_Medal_Cant_Be_Droped\tGuild medal cant be dropped\n\
79 _NN_No_Key\tNo key\n\
112 _NN_Only_Merchant_Sells\tOnly merchant sells\n\
113 _NN_Not_Enough_Money\tNot enough money\n\
114 _NN_Need_Guild_Level\tNeed guild level\n\
116 _NN_Only_Merchant_Buy_Yours\tOnly merchant buy yours\n\
167 _NN_Cant_Sell_Potion\tCant sell potion\n\
170 _NN_CantWhenAutoTrade\tCant when auto trade\n\
198 _SSD_S_get_S\t%s got %s\n\
273 _NN_Cant_get_more_than_2G\tCant get more than 2G\n\
521 _DN_NeedDonate\tNeed %d donate\n\
527 _NN_NOSTOCK\tNo stock\n\
531 _NN_You_Have_No_Space_To_Trade\tNo space to trade\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice15::run_workload_slice15`].
pub struct Slice15GameData {
    pub items: ItemList,
    pub level_items: LevelItemTable,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

fn ensure_item(items: &mut ItemList, id: usize, name: &[u8], price: i32, e0: u8, v0: i16) {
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
    if e0 != 0 {
        e.effects[0].effect = i16::from(e0);
        e.effects[0].value = v0;
    }
}

impl Slice15GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, `AttributeMap.dat`, and Slice 15 messages.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let mut items = ItemList::new();
        let main_bytes = fs::read(common.join("itemlist.csv"))?;
        items.apply_csv(&String::from_utf8_lossy(&main_bytes), &effects);

        ensure_item(&mut items, 412, b"PoeiraOri", 5000, 0, 0);
        ensure_item(&mut items, 413, b"PoeiraLac", 8000, 0, 0);
        ensure_item(&mut items, 446, b"EmblemGuild", 10000, 0, 0);
        ensure_item(&mut items, 470, b"PilulaOrc", 1000, 0, 0);
        ensure_item(&mut items, 481, b"PotionDel", 2000, EF_VOLATILE, 1);
        ensure_item(&mut items, 495, b"RareGem", 50000, 0, 0);
        ensure_item(&mut items, 508, b"SubGuild", 10000, 0, 0);
        ensure_item(&mut items, 509, b"NewGuild", 100000, 0, 0);
        ensure_item(&mut items, 526, b"Medal526", 10000, 0, 0);
        ensure_item(&mut items, 693, b"Potion693", 5000, 0, 0);
        ensure_item(&mut items, 747, b"MedalNoDrop", 5000, 0, 0);
        ensure_item(&mut items, 773, b"CastleKey", 1000, EF_KEYID, 1);
        ensure_item(&mut items, 787, b"SpecialPot", 2500, EF_VOLATILE, 1);
        ensure_item(&mut items, 910, b"GoldCoin", 0, EF_VOLATILE, 2);
        ensure_item(&mut items, 911, b"ShopSword", 40000, 0, 0);
        ensure_item(&mut items, 912, b"DonateArmor", 1000, EF_DONATE, 5);
        ensure_item(&mut items, 3443, b"SoulSeal", 10000, 0, 0);
        let _ = (EF_HWORDCOIN, EF_LWORDCOIN);

        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let attr = load_attribute_map_file(&run.join("AttributeMap.dat")).unwrap_or_default();
        let lang = LanguageTable::from_txt_bytes(SLICE15_LANG_TXT);
        let level_items = LevelItemTable::default();
        Ok(Self {
            items,
            level_items,
            spells,
            attr,
            lang,
        })
    }
}
