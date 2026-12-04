//! Game-tree asset loader and language/guild constants for `workload_slice10`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::guild_names::GuildNameTable;
use crate::loaders::language::LanguageTable;
use crate::tables::effects::EffectTable;
use crate::tables::item_list::ItemList;

const SLICE10_LANG_TXT: &[u8] = b"\
24 _NN_Only_Guild_Master_can\tOnly guild master\n\
25 _NN_Champions_Cant_Challange\tChampion cant challenge\n\
30 _NN_Challanged\tChallenged\n\
91 _NN_Not_Connected\tNot connected\n\
135 _NN_Guild_Battle_Notice1\tGB notice 1\n\
136 _NN_Guild_Battle_Notice2\tGB notice 2\n\
137 _NN_Guild_Battle_Notice3\tGB notice 3\n\
138 _NN_Guild_Battle_Notice4\tGB notice 4\n\
139 _NN_Guild_Battle_Notice5\tGB notice 5\n\
140 _NN_Guild_Battle_Notice6\tGB notice 6\n\
144 _NN_Only_Guild_Master_Can\tOnly guild leader\n\
145 _NN_Disqualified_By_Guild_Master\tDisqualified by GM\n\
146 _NN_Disqualify\tDisqualified member\n\
148 _NN_Deprivate\tDeprivate failed\n\
173 _NN_Only_Named_Guild\tOnly named guild\n\
192 _DN_Need_1000000_For_Challange\tNeed %d fame\n\
194 _NN_Battle_Started\tDuel %s vs %s\n\
196 _SS_S_WinBy_S\tWin %s over %s\n\
197 _SS_S_S_Draw\tDraw %s %s\n\
210 _SS_War_Declared\tWar declared %s %s\n\
211 _SS_War_Started\tWar started %s %s\n\
212 _SS_War_Canceled\tWar canceled %s %s\n\
221 _SS_War_declare_canceled\tWar decl canceled %s %s\n\
246 _NN_BR_Start1\tBR start 1\n\
247 _NN_BR_Start2\tBR start 2\n\
248 _NN_BR_Start3\tBR start 3\n\
249 _NN_BR_Rewarded\tBR rewarded\n\
250 _NN_BR_Ready1\tBR ready 1\n\
251 _NN_BR_Ready2\tBR ready 2\n\
252 _NN_BR_Ready3\tBR ready 3\n\
265 _NN_3rd_village_limit\t3rd village limit\n\
275 _DN_Castle_will_be_open\tCastle open soon %d\n\
276 _DN_Castle_opened\tCastle opened %d\n\
277 _DN_Castle_will_be_closed\tCastle close soon %d\n\
278 _DN_Castle_closed\tCastle closed %d\n\
286 _SS_Ally_Canceled\tAlly canceled %s %s\n\
287 _SS_Ally_Declared\tAlly declared %s %s\n\
290 _SSNN_GuildWarResult\tWar %s vs %s (%d:%d)\n\
433 _DD_KINGDOMWAR_START\tKingdom war started\n\
434 _DD_KINGDOMWAR_END\tKingdom war ended\n\
500 _DD_KINGDOMWAR_BEGIN\tKingdom war %d min srv %d\n\
514 _DN_ANOTHER_TOWNSPEOPLE\tAnother townspeople\n";

/// Game-tree assets loaded once at startup for [`crate::workload_slice10::run_workload_slice10`].
pub struct Slice10GameData {
    pub items: ItemList,
    pub lang: LanguageTable,
}

impl Slice10GameData {
    /// Loads `Common/itemlist.csv`, `ItemEffect.h`, and deterministic Slice 10 messages from `tree`.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let items = ItemList::load_common_dir(&common, &effects)?;
        let lang = LanguageTable::from_txt_bytes(SLICE10_LANG_TXT);
        Ok(Self { items, lang })
    }
}

pub(crate) fn populate_seed_guild_names(tbl: &mut GuildNameTable) {
    *tbl = GuildNameTable::new();
    for g in 1..=16usize {
        tbl.set_server_guild_name(0, 0, g, format!("Guild{g:02}").as_bytes());
    }
}

pub(crate) fn set_cstr(dst: &mut [u8], s: &[u8]) {
    dst.fill(0);
    let n = s.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&s[..n]);
}
