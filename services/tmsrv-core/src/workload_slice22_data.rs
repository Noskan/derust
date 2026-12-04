//! Game-tree asset loader and Slice 22 synthetic volatile items + Language strings for `workload_slice22`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::tables::ITEMNAME_LENGTH;
use crate::tables::effects::{EF_HP, EF_MP, EF_VOLATILE, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE22_LANG_TXT: &[u8] = b"\
53 _NN_Level_Up\tLevel Up\n\
74 _NN_Only_To_Equips\tOnly to equips\n\
75 _NN_Cant_Refine_More\tCant refine more\n\
76 _NN_Fail_To_Refine\tFail refine\n\
77 _NN_Fail_To_Level_Up\tFail level up\n\
96 _NN_Cant_Use_That_Here\tCant use here\n\
109 _NN_Already_Learned_It\tAlready learned\n\
176 _NN_Refine_Success\tRefine success\n\
186 _NN_Set_Warp\tSet warp\n\
224 _NN_Only_Level1_Armor\tOnly lv1 armor\n\
229 _NN_Party_Leader_Only\tParty leader only\n\
253 _NN_INCUBATED\tIncubated\n\
254 _NN_Cant_Upgrade_More\tCant upgrade more\n\
255 _NN_Mount_Growth\tMount growth\n\
256 _NN_Mount_Not_Match\tMount not match\n\
261 _NN_Incu_Wait_More\tWait incubate\n\
274 _SN_Learn_Sephera\tLearn %s\n\
279 _NN_Only_when_castle_war\tCastle war only\n\
282 _NN_Only_same_kingdom\tSame kingdom\n\
295 _NN_Someone_is_on_quest\tBusy %s %d\n\
345 _NN_CantEatMore\tCant eat more\n\
462 _SS_Combin_12Succ\tComb12\n\
473 _NS_GETEXP\tGetExp %d\n";

#[allow(clippy::too_many_arguments)]
fn ensure_vol_item(
    items: &mut ItemList,
    idx: usize,
    vol: i16,
    extra: i16,
    pos: i16,
    uniq: i16,
    grade: i16,
    hp: i16,
    mp: i16,
) {
    let entry = &mut items.entries_mut()[idx];
    if entry.name[0] == 0 {
        let s = format!("Item{idx:04}");
        let nb = s.as_bytes();
        let n = nb.len().min(ITEMNAME_LENGTH - 1);
        entry.name[..n].copy_from_slice(&nb[..n]);
    }
    entry.pos = pos;
    entry.unique = uniq;
    entry.grade = grade;
    entry.extra = extra;
    if vol > 0 {
        entry.effects[0].effect = EF_VOLATILE as i16;
        entry.effects[0].value = vol;
    }
    if hp > 0 {
        entry.effects[1].effect = EF_HP as i16;
        entry.effects[1].value = hp;
    }
    if mp > 0 {
        entry.effects[2].effect = EF_MP as i16;
        entry.effects[2].value = mp;
    }
    let mut clen = 0usize;
    for se in entry.effects {
        if se.effect != 0 {
            entry.compact_effects[clen] = se;
            clen += 1;
        }
    }
    entry.compact_len = clen as u8;
}

/// Game-tree assets loaded once at startup for [`crate::workload_slice22::run_workload_slice22`].
pub struct Slice22GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice22GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap`, and Slice 22 strings.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let mut items = ItemList::new();
        let main_bytes = fs::read(common.join("itemlist.csv"))?;
        items.apply_csv(&String::from_utf8_lossy(&main_bytes), &effects);

        ensure_vol_item(&mut items, 6000, 1, 0, 0, 0, 0, 400, 200);
        ensure_vol_item(&mut items, 6001, 4, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6002, 5, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6003, 6, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6004, 7, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6005, 8, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 575, 9, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 576, 9, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6006, 10, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6007, 11, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6008, 12, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6009, 13, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6010, 14, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 2420, 15, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 2390, 16, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6011, 17, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6012, 19, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6013, 21, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6014, 131, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6015, 169, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6016, 31, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6017, 42, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6018, 47, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6019, 64, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6020, 58, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6021, 198, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6022, 63, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6023, 210, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6024, 211, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6025, 212, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6026, 250, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6030, 0, 6031, 4, 5, 2, 0, 0);
        ensure_vol_item(&mut items, 6031, 0, 0, 4, 5, 4, 0, 0);
        ensure_vol_item(&mut items, 6032, 0, 0, 256, 0, 0, 0, 0);

        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let _ = load_attribute_map_file(&run.join("AttributeMap.dat"));
        let attr = AttributeMap::new();
        let lang = LanguageTable::from_txt_bytes(SLICE22_LANG_TXT);

        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
