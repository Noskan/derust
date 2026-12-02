//! Game-tree asset loader for `workload_slice9` (`Slice9GameData`).

use std::path::Path;
use std::{fs, io};

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;
use crate::tables::item_spawn_tables::{LevelItemTable, read_level_item_file};

const SLICE9_LANG_TXT: &[u8] = b"\
86 _NN_You_Have_No_Space_To_Trade\tNo space in carry\n\
201 _NN_Congratulations\tCongratulations!\n\
267 _NN_Treasure_Map\tTreasure map completed!\n\
272 _NN_Item_Arrived\tItem arrived\n";

/// Real item IDs verified in `build/linux/game-tree/Common/itemlist.csv`.
pub(crate) const K_BONUS_POOL: [i16; 26] = [
    62, 100, 101, 106, 102, 107, 103, 108, 104, 109, 701, 702, 703, 704, 725, 742, 411, 412, 413, 419, 420, 421, 428,
    447, 692, 753,
];

/// Secondary extraction bonus pool (`SetItemBonus2`).
pub(crate) const K_BONUS2_POOL: [i16; 10] = [100, 101, 102, 103, 104, 106, 107, 108, 109, 62];

/// Game-tree assets loaded once at startup for [`crate::workload_slice9::run_workload_slice9`].
pub struct Slice9GameData {
    pub items: ItemList,
    pub level_items: LevelItemTable,
    pub lang: LanguageTable,
    pub guild_names: GuildNameTable,
}

#[inline]
pub(crate) const fn mk_item(index: i16, e0: u8, v0: u8, e1: u8, v1: u8, e2: u8, v2: u8) -> Item {
    Item {
        index,
        effects: [
            ItemEffect { effect: e0, value: v0 },
            ItemEffect { effect: e1, value: v1 },
            ItemEffect { effect: e2, value: v2 },
        ],
    }
}

/// Serializes an [`Item`] to its exact 8-byte little-endian C `STRUCT_ITEM` representation.
#[inline]
pub(crate) fn item_to_c_bytes(it: &Item) -> [u8; 8] {
    let idx = it.index.to_le_bytes();
    [
        idx[0],
        idx[1],
        it.effects[0].effect,
        it.effects[0].value,
        it.effects[1].effect,
        it.effects[1].value,
        it.effects[2].effect,
        it.effects[2].value,
    ]
}

pub(crate) fn set_cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}

impl Slice9GameData {
    /// Loads `itemlist.csv`, `ItemEffect.h`, and `LevelItem.txt` from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let level_items = read_level_item_file(&run.join("LevelItem.txt"));
        let lang = LanguageTable::from_txt_bytes(SLICE9_LANG_TXT);
        Ok(Self {
            items,
            level_items,
            lang,
            guild_names: GuildNameTable::default(),
        })
    }
}
