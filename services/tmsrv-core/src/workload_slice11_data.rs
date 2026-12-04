//! Game-tree asset loader and language table for `workload_slice11`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;

const SLICE11_LANG_TXT: &[u8] = b"\
18 _NN_SD2m\tShutdown 2m\n\
19 _NN_SD100\tShutdown 100s\n\
20 _NN_SD80\tShutdown 80s\n\
21 _NN_SD60\tShutdown 60s\n\
22 _NN_SD40\tShutdown 40s\n\
23 _NN_SD20\tShutdown 20s\n\
135 _NN_GB1\tGB1\n\
136 _NN_GB2\tGB2\n\
137 _NN_GB3\tGB3\n\
138 _NN_GB4\tGB4\n\
139 _NN_GB5\tGB5\n\
140 _NN_GB6\tGB6\n\
196 _SS_WIN\tWin %s over %s\n\
197 _SS_DRW\tDraw %s %s\n\
206 _NN_Child_Pay\tChild pay limit\n\
246 _NN_BR_Start1\tBR start 1\n\
247 _NN_BR_Start2\tBR start 2\n\
248 _NN_BR_Start3\tBR start 3\n\
249 _NN_BR_Rewarded\tBR rewarded\n\
250 _NN_BR_Ready1\tBR ready 1\n\
251 _NN_BR_Ready2\tBR ready 2\n\
252 _NN_BR_Ready3\tBR ready 3\n\
275 _DN_Castle_will_be_open\tCastle open soon %d\n\
276 _DN_Castle_opened\tCastle opened %d\n\
277 _DN_Castle_will_be_closed\tCastle close soon %d\n\
278 _DN_Castle_closed\tCastle closed %d\n\
290 _SSNN_GuildWarResult\tWar %s vs %s (%d:%d)\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice11::run_workload_slice11`].
pub struct Slice11GameData {
    pub items: ItemList,
    pub lang: LanguageTable,
}

impl Slice11GameData {
    /// Loads `Common/itemlist.csv`, `ItemEffect.h`, and deterministic Slice 11 messages from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let lang = LanguageTable::from_txt_bytes(SLICE11_LANG_TXT);
        Ok(Self { items, lang })
    }
}
