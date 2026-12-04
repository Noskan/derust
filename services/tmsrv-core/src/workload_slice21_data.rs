//! Game-tree asset loader, `Treasure` table, and Slice 21 language strings for `workload_slice21`.

use std::path::Path;
use std::{fs, io};

use dbsrv_core::protocol::types::Item;

use crate::loaders::language::LanguageTable;
use crate::packets::quest_wire::TreasureEntry;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE21_LANG_TXT: &[u8] = b"\
5 _NN_Watching_Town_Awarded\tTown awarded\n\
61 _SN_I_Wwill_Enchant_Your_Weapon\tEnchant weapon %s\n\
62 _NN_Gather_7_Clistals\tGather 7 crystals\n\
63 _NN_Equip_Weapon_To_Enchant\tEquip weapon\n\
64 _NN_Only_Nomal_Weapons\tOnly normal weapons\n\
65 _SN_Now_I_Will_Enchant_Your\tNow enchant %s\n\
66 _SN_All_Villagers_Thanks_Your\tVillagers thank %s\n\
67 _NN_Give_You_Some_Reward\tGive reward\n\
68 _NN_Guard_This_Village\tGuard village\n\
177 _DN_Need_D_Sapphire\tNeed %d sapphire\n\
178 _NN_My_King_Bless1\tKing bless 1\n\
179 _NN_My_King_Bless2\tKing bless 2\n\
180 _NN_Need_Level\tNeed level\n\
189 _DN_Need_D_Sapphire2\tNeed %d sapphire2\n\
199 _NN_Leaving_kingdom\tLeaving kingdom\n\
200 _NN_Next_Chance\tNext chance\n\
201 _NN_Congratulations\tCongratulations\n\
202 _NN_Stat_Initialized\tStat initialized\n\
203 _DN_Want_Stat_Init\tWant stat init %d\n\
205 _NN_Cant_with_armor\tCant with armor\n\
229 _NN_Party_Leader_Only\tParty leader only\n\
267 _NN_Treasure_Map\tTreasure map\n\
268 _NN_TicketUsed\tTicket used\n\
291 _NN_Need_5_materials\tNeed 5 materials\n\
292 _NN_snowimp_create_success\tSnowimp success\n\
293 _NN_snowimp_need_2MGold\tNeed 2M gold\n\
302 _NN_Set_Soul\tSet soul\n\
303 _NN_Soul_Merged\tSoul merged\n\
305 _NN_Sepherot_created\tSephirot created\n\
309 _NN_Soul_n_8_Sephera\tSoul 8 sephera\n\
311 _NN_Need_8_Sephera\tNeed 8 sephera\n\
340 _NN_Level_Limit2\tLevel limit 2\n\
349 _NN_Night_Limited\tNight limited\n\
350 _NN_Night_Already\tNight already\n\
390 _NN_NotEquip_Saturday\tNot on weekend\n\
420 _DN_CHANGE_COUNT\tCount %d\n\
427 _DD_JOINTOWNPEP\tJoin town %d %d\n\
477 _SN_WANTEQUIPITEM\tEquip %s\n\
478 _SN_Item_Arrived\tItem arrived %s\n\
499 _NN_MOREKILLPOINT\tMore kill point\n\
516 _DN_TOWN_SOUL_BUFF\tSoul buff\n\
517 _DN_TOWN_SOUL_NOBUFF\tSoul no buff\n\
518 _DN_TOWN_SORRY\tTown sorry\n\
519 _SN_BRINGITEM\tBring %s\n\
523 _DN_NEEDFAME\tNeed fame %d\n\
524 _SN_NEEDCLASS\tNeed %s\n\
534 _SN_CARBUNCLEMSG\tCarbuncle %s\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice21::run_workload_slice21`].
pub struct Slice21GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
    pub treasure: [TreasureEntry; 8],
}

impl Slice21GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap`, `Treasure`, and Slice 21 strings.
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
        let lang = LanguageTable::from_txt_bytes(SLICE21_LANG_TXT);

        let mut treasure = [TreasureEntry::default(); 8];
        treasure[0].source = 485;
        treasure[0].rate = [350, 650, 850, 950, 990];
        treasure[0].target = [
            Item::new(412, Default::default()),
            Item::new(413, Default::default()),
            Item::new(697, Default::default()),
            Item::new(1726, Default::default()),
            Item::empty(),
        ];
        treasure[1].source = 486;
        treasure[1].rate = [400, 750, 0, 0, 0];
        treasure[1].target = [
            Item::new(419, Default::default()),
            Item::new(420, Default::default()),
            Item::empty(),
            Item::empty(),
            Item::empty(),
        ];

        Ok(Self {
            items,
            spells,
            attr,
            lang,
            treasure,
        })
    }
}
