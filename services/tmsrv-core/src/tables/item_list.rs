//! Static item catalog (`g_pItemList`) and compact SoA effect index (`BaseLoaders.cpp`).

use std::fs;
use std::io;
use std::path::Path;

use super::effects::EffectTable;
use super::{ITEMNAME_LENGTH, MAX_EFFECTINDEX, MAX_ITEMLIST, MAX_STATICEFFECT};

/// Single static `(sEffect, sValue)` pair in `STRUCT_ITEMLIST`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StaticEffect {
    pub effect: i16,
    pub value: i16,
}

/// Item definition loaded from `itemlist.csv` / `extraitem.csv` (`STRUCT_ITEMLIST`).
#[derive(Debug, Clone)]
pub struct ItemListEntry {
    pub name: [u8; ITEMNAME_LENGTH],
    pub index_mesh: i16,
    pub index_texture: i16,
    pub index_visual_effect: i16,
    pub req_lvl: i16,
    pub req_str: i16,
    pub req_int: i16,
    pub req_dex: i16,
    pub req_con: i16,
    pub effects: [StaticEffect; MAX_STATICEFFECT],
    pub price: i32,
    pub unique: i16,
    pub pos: i16,
    pub extra: i16,
    pub grade: i16,
    /// Number of leading non-zero static effects packed into `compact_effects`.
    pub compact_len: u8,
    /// Pre-packed non-zero static effects for zero-miss SoA ability queries.
    pub compact_effects: [StaticEffect; MAX_STATICEFFECT],
}

impl Default for ItemListEntry {
    fn default() -> Self {
        Self {
            name: [0; ITEMNAME_LENGTH],
            index_mesh: 0,
            index_texture: 0,
            index_visual_effect: 0,
            req_lvl: 0,
            req_str: 0,
            req_int: 0,
            req_dex: 0,
            req_con: 0,
            effects: [StaticEffect::default(); MAX_STATICEFFECT],
            price: 0,
            unique: 0,
            pos: 0,
            extra: 0,
            grade: 0,
            compact_len: 0,
            compact_effects: [StaticEffect::default(); MAX_STATICEFFECT],
        }
    }
}

impl ItemListEntry {
    /// Returns the NUL-terminated item name bytes.
    #[must_use]
    pub fn name_bytes(&self) -> &[u8] {
        let len = self.name.iter().position(|&b| b == 0).unwrap_or(ITEMNAME_LENGTH);
        &self.name[..len]
    }
}

/// Owned 6500-slot item catalog (`g_pItemList`).
#[derive(Debug, Clone)]
pub struct ItemList {
    entries: Vec<ItemListEntry>,
}

impl Default for ItemList {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_c_int(s: &str) -> i32 {
    let bytes = s.trim_start().as_bytes();
    let mut i = 0usize;
    let mut neg = false;
    if i < bytes.len() && (bytes[i] == b'-' || bytes[i] == b'+') {
        neg = bytes[i] == b'-';
        i += 1;
    }
    let start = i;
    let mut acc: i64 = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        acc = acc * 10 + i64::from(bytes[i] - b'0');
        i += 1;
    }
    if i == start {
        return 0;
    }
    if neg { (-acc) as i32 } else { acc as i32 }
}

fn parse_dotted_parts<const K: usize>(raw: &str) -> [i32; K] {
    let mut cleaned = String::with_capacity(raw.len());
    for (idx, ch) in raw.chars().enumerate() {
        if idx == 0 && ch == '.' {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let mut out = [0i32; K];
    for (slot, tok) in out.iter_mut().zip(cleaned.split('.')) {
        *slot = parse_c_int(tok);
    }
    out
}

fn parse_item_line(line: &str, effects: &EffectTable) -> Option<(usize, ItemListEntry)> {
    let normalized: String = line.chars().map(|c| if c == ',' { ' ' } else { c }).collect();
    let mut toks = normalized.split_whitespace();
    let index_tok = toks.next()?;
    let idx = parse_c_int(index_tok);
    if !index_tok
        .as_bytes()
        .first()
        .is_some_and(|b| b.is_ascii_digit() || *b == b'-' || *b == b'+')
        || idx < 0
        || idx >= MAX_ITEMLIST as i32
    {
        return None;
    }

    let name_tok = toks.next().unwrap_or("");
    let temp1 = toks.next().unwrap_or("");
    let temp2 = toks.next().unwrap_or("");
    let unique = parse_c_int(toks.next().unwrap_or(""));
    let price = parse_c_int(toks.next().unwrap_or(""));
    let pos = parse_c_int(toks.next().unwrap_or(""));
    let extra = parse_c_int(toks.next().unwrap_or(""));
    let grade = parse_c_int(toks.next().unwrap_or(""));

    let [mesh, texture] = parse_dotted_parts::<2>(temp1);
    let [req_lvl, req_str, req_int, req_dex, req_con] = parse_dotted_parts::<5>(temp2);

    let mut entry = ItemListEntry {
        index_mesh: mesh as i16,
        index_texture: texture as i16,
        req_lvl: req_lvl as i16,
        req_str: req_str as i16,
        req_int: req_int as i16,
        req_dex: req_dex as i16,
        req_con: req_con as i16,
        price,
        unique: unique as i16,
        pos: pos as i16,
        extra: extra as i16,
        grade: grade as i16,
        ..ItemListEntry::default()
    };

    let nb = name_tok.as_bytes();
    let copy_len = if nb.len() >= ITEMNAME_LENGTH - 1 {
        ITEMNAME_LENGTH - 2
    } else {
        nb.len()
    };
    entry.name[..copy_len].copy_from_slice(&nb[..copy_len]);

    let mut clen = 0usize;
    for j in 0..MAX_STATICEFFECT {
        let Some(eff_name) = toks.next() else {
            break;
        };
        let eff_val = parse_c_int(toks.next().unwrap_or("0")) as i16;
        let eff_id = effects.find_index(eff_name).unwrap_or(MAX_EFFECTINDEX) as i16;
        let se = StaticEffect {
            effect: eff_id,
            value: eff_val,
        };
        entry.effects[j] = se;
        if eff_id != 0 {
            entry.compact_effects[clen] = se;
            clen += 1;
        }
    }
    entry.compact_len = clen as u8;
    Some((idx as usize, entry))
}

impl ItemList {
    /// Creates an empty 6500-entry item catalog.
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: vec![ItemListEntry::default(); MAX_ITEMLIST],
        }
    }

    /// Merges CSV rows (`itemlist.csv` / `extraitem.csv`) into this catalog.
    pub fn apply_csv(&mut self, csv_text: &str, effects: &EffectTable) {
        for raw_line in csv_text.lines() {
            if let Some((idx, entry)) = parse_item_line(raw_line, effects) {
                self.entries[idx] = entry;
            }
        }
    }

    /// Loads `Common/itemlist.csv` and optional `Common/extraitem.csv` matching `BASE_InitializeItemList`.
    pub fn load_common_dir(common_dir: &Path, effects: &EffectTable) -> io::Result<Self> {
        let mut list = Self::new();
        let main_bytes = fs::read(common_dir.join("itemlist.csv"))?;
        list.apply_csv(&String::from_utf8_lossy(&main_bytes), effects);
        if let Ok(extra_bytes) = fs::read(common_dir.join("extraitem.csv")) {
            list.apply_csv(&String::from_utf8_lossy(&extra_bytes), effects);
        }
        Ok(list)
    }

    /// Reads an item catalog entry when `idx` is inside `0..MAX_ITEMLIST`.
    #[must_use]
    #[inline]
    pub fn get(&self, idx: i32) -> Option<&ItemListEntry> {
        if idx < 0 || idx >= MAX_ITEMLIST as i32 {
            return None;
        }
        self.entries.get(idx as usize)
    }

    /// Direct mutable slice access for tests and overlays.
    pub fn entries_mut(&mut self) -> &mut [ItemListEntry] {
        &mut self.entries
    }

    /// Populated non-empty item IDs in ascending order.
    #[must_use]
    pub fn populated_indices(&self) -> Vec<i16> {
        self.entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| (e.name[0] != 0).then_some(i as i16))
            .collect()
    }
}
