//! Game-tree asset loader and Slice 23 synthetic helper items + Language strings for `workload_slice23`.

use std::path::Path;
use std::{fs, io};

use crate::loaders::language::LanguageTable;
use crate::systems::item_handlers_state::EF_DONATE;
use crate::tables::ITEMNAME_LENGTH;
use crate::tables::effects::{EF_VOLATILE, EffectTable};
use crate::tables::item_list::ItemList;
use crate::tables::spell::{SpellTable, load_skill_data_file};
use crate::world::attribute_io::load_attribute_map_file;
use crate::world::terrain::AttributeMap;

const SLICE23_LANG_TXT: &[u8] = b"\
74 _NN_Only_To_Equips\tOnly to equips\n\
75 _NN_Cant_Refine_More\tCant refine more\n\
176 _NN_Refine_Success\tRefine success\n\
255 _NN_Mount_Growth\tMount growth\n\
256 _NN_Mount_Not_Match\tMount not match\n\
273 _NN_Cant_get_more_than_2G\tMax 2G\n\
345 _NN_CantEatMore\tCant eat more\n\
404 _NN_Cash_ChargeOk\tCash ok\n\
498 _NN_GOD2CHARONLY_\tGod2 only\n\
520 _DN_SANCREQ\tSanc req %d\n\
531 _NN_MAX_BAG\tMax bag\n";

#[allow(clippy::too_many_arguments)]
fn ensure_vol_item(
    items: &mut ItemList,
    idx: usize,
    vol: i16,
    extra: i16,
    pos: i16,
    uniq: i16,
    grade: i16,
    ef1: i16,
    v1: i16,
    ef2: i16,
    v2: i16,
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
    entry.effects.fill(Default::default());
    if vol > 0 {
        entry.effects[0].effect = EF_VOLATILE as i16;
        entry.effects[0].value = vol;
    }
    if ef1 > 0 {
        entry.effects[1].effect = ef1;
        entry.effects[1].value = v1;
    }
    if ef2 > 0 {
        entry.effects[2].effect = ef2;
        entry.effects[2].value = v2;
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

/// Game-tree assets loaded once at startup for [`crate::workload_slice23::run_workload_slice23`].
pub struct Slice23GameData {
    pub items: ItemList,
    pub spells: SpellTable,
    pub attr: AttributeMap,
    pub lang: LanguageTable,
}

impl Slice23GameData {
    /// Loads `ItemList` (`itemlist.csv`), `SkillData.csv`, empty parity `AttributeMap`, and Slice 23 strings.
    pub fn load_game_tree(tree: &Path) -> io::Result<Self> {
        let (common, run) = (tree.join("Common"), tree.join("TMSRV").join("Run"));
        let eff_hdr = fs::read_to_string(common.join("ItemEffect.h"))
            .or_else(|_| fs::read_to_string(run.join("ItemEffect.h")))?;
        let effects = EffectTable::parse_header(&eff_hdr);
        let mut items = ItemList::new();
        let main_bytes = fs::read(common.join("itemlist.csv"))?;
        items.apply_csv(&String::from_utf8_lossy(&main_bytes), &effects);

        use crate::tables::effects::{EF_DAMAGE, EF_ITEMLEVEL, EF_MOBTYPE};
        let mobtype = i16::from(EF_MOBTYPE);
        let itemlvl = i16::from(EF_ITEMLEVEL);
        let dmg = i16::from(EF_DAMAGE);
        let donate = i16::from(EF_DONATE);

        ensure_vol_item(&mut items, 6050, 235, 0, 0, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6051, 236, 0, 0, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6052, 237, 0, 0, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6053, 238, 0, 0, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6054, 206, 0, 0, 0, 0, 0, 0, 0, 0);
        ensure_vol_item(&mut items, 6055, 184, 0, 0, 0, 0, donate, 500, 0, 0);
        for g in 0..4usize {
            ensure_vol_item(&mut items, 6060 + g, 0, 0, 4, 41, 5 + g as i16, mobtype, 1, 0, 0);
        }
        ensure_vol_item(&mut items, 6064, 0, 0, 2, 41, 6, mobtype, 1, itemlvl, 6);
        ensure_vol_item(&mut items, 6065, 0, 0, 4, 41, 6, mobtype, 1, 0, 0);
        ensure_vol_item(&mut items, 6066, 0, 0, 8, 41, 6, mobtype, 1, 0, 0);
        ensure_vol_item(&mut items, 6067, 0, 0, 16, 41, 6, mobtype, 1, 0, 0);
        ensure_vol_item(&mut items, 6068, 0, 0, 32, 41, 6, mobtype, 1, dmg, 10);
        ensure_vol_item(&mut items, 6069, 0, 0, 64, 41, 6, mobtype, 1, dmg, 45);
        ensure_vol_item(&mut items, 6070, 0, 0, 2, 41, 2, mobtype, 0, itemlvl, 2);
        ensure_vol_item(&mut items, 6071, 0, 0, 4, 41, 2, mobtype, 0, itemlvl, 2);
        ensure_vol_item(&mut items, 6072, 0, 0, 8, 41, 2, mobtype, 2, itemlvl, 2);
        ensure_vol_item(&mut items, 6073, 0, 0, 16, 41, 2, mobtype, 0, itemlvl, 2);
        ensure_vol_item(&mut items, 6074, 0, 0, 32, 41, 2, mobtype, 0, itemlvl, 2);

        let spells = load_skill_data_file(&common.join("SkillData.csv"))?;
        let _ = load_attribute_map_file(&run.join("AttributeMap.dat"));
        let attr = AttributeMap::new();
        let lang = LanguageTable::from_txt_bytes(SLICE23_LANG_TXT);

        Ok(Self {
            items,
            spells,
            attr,
            lang,
        })
    }
}
