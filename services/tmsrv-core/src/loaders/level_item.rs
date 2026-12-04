//! Milestone level-up gift table (`LevelItem.txt`, `Server_Config.cpp::ReadLevelItemConfig`).

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::tables::MAX_ITEMLIST;

use super::{next_ws_token, parse_c_int_bytes, trim_c_eol};

/// Maximum rewards stored per `(class, stat_type, level)` bucket (`MAX_LEVEL_ITEM_PER_LEVEL`).
pub const MAX_LEVEL_ITEM_PER_LEVEL: usize = 4;

/// Milestone level-up gift table `LevelItem[4][4][400][4]`.
#[derive(Debug, Clone)]
pub struct LevelItemTable {
    slots: Box<[[[[Item; MAX_LEVEL_ITEM_PER_LEVEL]; 400]; 4]; 4]>,
    pub loaded_rules: usize,
}

impl Default for LevelItemTable {
    fn default() -> Self {
        Self::new()
    }
}

impl LevelItemTable {
    /// Allocates an empty level-item table (`4 x 4 x 400 x 4` slots).
    #[must_use]
    pub fn new() -> Self {
        Self {
            slots: Box::new([[[[Item::empty(); MAX_LEVEL_ITEM_PER_LEVEL]; 400]; 4]; 4]),
            loaded_rules: 0,
        }
    }

    /// Parses raw `LevelItem.txt` CP1252 bytes (`Server_Config.cpp::ReadLevelItemConfig`).
    #[must_use]
    pub fn from_bytes(raw: &[u8]) -> Self {
        let mut tbl = Self::new();
        for raw_line in raw.split(|&b| b == b'\n') {
            let line = trim_c_eol(raw_line);
            let mut i = 0usize;
            while i < line.len() && (line[i] == b' ' || line[i] == b'\t') {
                i += 1;
            }
            let p = &line[i..];
            if p.is_empty() || p[0] == b'#' {
                continue;
            }
            let mut toks = [&[][..]; 10];
            let mut n = 0usize;
            let mut rest = p;
            while n < 10 {
                let (tok, nxt) = next_ws_token(rest);
                if tok.is_empty() {
                    break;
                }
                toks[n] = tok;
                n += 1;
                rest = nxt;
            }
            if n < 4 {
                continue;
            }
            let cls = parse_c_int_bytes(toks[0]);
            let kind = parse_c_int_bytes(toks[1]);
            let level = parse_c_int_bytes(toks[2]);
            let idx = parse_c_int_bytes(toks[3]);
            if !(0..=4).contains(&cls)
                || !(0..=4).contains(&kind)
                || !(0..400).contains(&level)
                || idx <= 0
                || idx >= MAX_ITEMLIST as i32
            {
                continue;
            }
            let item = Item::new(
                idx as i16,
                [
                    ItemEffect {
                        effect: if n > 4 { parse_c_int_bytes(toks[4]) as u8 } else { 0 },
                        value: if n > 5 { parse_c_int_bytes(toks[5]) as u8 } else { 0 },
                    },
                    ItemEffect {
                        effect: if n > 6 { parse_c_int_bytes(toks[6]) as u8 } else { 0 },
                        value: if n > 7 { parse_c_int_bytes(toks[7]) as u8 } else { 0 },
                    },
                    ItemEffect {
                        effect: if n > 8 { parse_c_int_bytes(toks[8]) as u8 } else { 0 },
                        value: if n > 9 { parse_c_int_bytes(toks[9]) as u8 } else { 0 },
                    },
                ],
            );
            let (cs, ce) = if cls == 4 {
                (0usize, 3usize)
            } else {
                (cls as usize, cls as usize)
            };
            let (ts, te) = if kind == 4 {
                (0usize, 3usize)
            } else {
                (kind as usize, kind as usize)
            };
            for cls_slots in &mut tbl.slots[cs..=ce] {
                for type_slots in &mut cls_slots[ts..=te] {
                    for slot in &mut type_slots[level as usize] {
                        if slot.index == 0 {
                            *slot = item;
                            break;
                        }
                    }
                }
            }
            tbl.loaded_rules += 1;
        }
        tbl
    }

    /// Reads configured rewards for `(cls, stat_type, level)`.
    #[must_use]
    pub fn get_rewards(&self, cls: usize, stat_type: usize, level: usize) -> Option<&[Item; MAX_LEVEL_ITEM_PER_LEVEL]> {
        self.slots.get(cls)?.get(stat_type)?.get(level)
    }

    /// Resets all level-item reward slots and loaded rule counter (`ReadLevelItemConfig`).
    pub fn clear(&mut self) {
        for cls in self.slots.iter_mut() {
            for kind in cls.iter_mut() {
                for lvl in kind.iter_mut() {
                    lvl.fill(Item::empty());
                }
            }
        }
        self.loaded_rules = 0;
    }

    /// Inserts `item` into the first empty slot (`index == 0`) at `(cls, kind, level)`.
    pub fn push_reward(&mut self, cls: usize, kind: usize, level: usize, item: Item) {
        if let Some(bucket) = self
            .slots
            .get_mut(cls)
            .and_then(|k| k.get_mut(kind))
            .and_then(|l| l.get_mut(level))
        {
            for slot in bucket.iter_mut() {
                if slot.index == 0 {
                    *slot = item;
                    break;
                }
            }
        }
    }
}
