//! Item bonus roll tables, constants, and `LevelItem.txt` loader (`Basedef.cpp`, `Server_Config.cpp`).

use std::fs;
use std::path::Path;

use dbsrv_core::protocol::types::{Item, ItemEffect};

use crate::loaders::{next_ws_token, parse_c_int_bytes, trim_c_eol};
use crate::tables::MAX_ITEMLIST;

/// Slots rewarded per `(class, build_type, level)` bucket in `LevelItem.txt`.
pub const MAX_LEVEL_ITEM_PER_LEVEL: usize = 4;

/// DB record message opcode (`_MSG_MessageDBRecord = 12 | FLAG_GAME2DB`).
pub const MSG_MESSAGE_DB_RECORD_OPCODE: i16 = 12 | 0x0800;

/// Wire size of `MSG_MessageDBRecord` (`12B` header + `256B` record).
pub const MSG_MESSAGE_DB_RECORD_SIZE: usize = 268;

/// Storage cargo container identifier (`ITEM_PLACE_CARGO`).
pub const ITEM_PLACE_CARGO: i32 = 2;

/// Character-select session mode (`USER_SELCHAR`).
pub const USER_SELCHAR: i32 = 11;

/// Ground mask footprint item effect (`EF_GROUND`).
pub const EF_GROUND: u8 = 34;

/// Item grade effects (`EF_GRADE0..=EF_GRADE5`).
pub const EF_GRADE0: u8 = 100;
pub const EF_GRADE5: u8 = 105;

/// Language table IDs used by `ItemSpawnSystem.cpp`.
pub const NN_YOU_HAVE_NO_SPACE_TO_TRADE: i32 = 86;
pub const NN_CONGRATULATIONS: i32 = 201;
pub const NN_TREASURE_MAP: i32 = 267;
pub const NN_ITEM_ARRIVED: i32 = 272;

/// Primary bonus effect types rolled by `SetItemBonus` (`Basedef.cpp::g_pBonusType`).
pub const BONUS_TYPE: [i32; 10] = [10, 30, 2, 5, 3, 10, 2, 8, 2, 8];

/// Min/max value ranges per `[bonus_idx][tier][min/max]` (`Basedef.cpp::g_pBonusValue`).
pub const BONUS_VALUE: [[[i32; 2]; 2]; 10] = [
    [[10, 30], [2, 5]],
    [[3, 10], [2, 8]],
    [[2, 8], [2, 8]],
    [[2, 6], [2, 6]],
    [[2, 6], [2, 6]],
    [[20, 45], [4, 8]],
    [[7, 20], [5, 14]],
    [[5, 14], [5, 14]],
    [[4, 12], [4, 12]],
    [[4, 12], [4, 12]],
];

/// Armor/pants preset pairs for `SetItemBonus2` (`Basedef.cpp::g_pBonusValue2`).
#[rustfmt::skip]
pub const BONUS_VALUE2: [[u8; 4]; 48] = [
    [2, 30, 3, 30], [2, 30, 3, 25], [2, 30, 3, 20], [2, 30, 3, 10],
    [2, 24, 3, 30], [2, 24, 3, 25], [2, 24, 3, 20], [2, 24, 3, 15],
    [2, 18, 3, 30], [2, 18, 3, 25], [2, 18, 3, 20], [2, 18, 3, 15],
    [2, 30, 71, 50], [2, 30, 71, 60], [2, 30, 71, 70],
    [2, 24, 71, 50], [2, 24, 71, 60], [2, 24, 71, 70],
    [2, 18, 71, 50], [2, 18, 71, 60], [2, 18, 71, 70],
    [60, 10, 3, 30], [60, 10, 3, 25], [60, 10, 3, 20], [60, 10, 3, 15], [60, 10, 3, 10],
    [60, 8, 3, 30], [60, 8, 3, 25], [60, 8, 3, 20], [60, 8, 3, 15], [60, 8, 3, 10],
    [60, 6, 3, 30], [60, 6, 3, 25], [60, 6, 3, 20], [60, 6, 3, 15], [60, 6, 3, 10],
    [60, 10, 71, 50], [60, 10, 71, 60], [60, 10, 71, 70],
    [60, 8, 71, 50], [60, 8, 71, 60], [60, 8, 71, 70],
    [60, 6, 71, 50], [60, 6, 71, 60], [60, 6, 71, 70],
    [60, 4, 71, 50], [60, 4, 71, 60], [60, 4, 71, 70],
];

/// Helmet preset pairs for `SetItemBonus2` (`Basedef.cpp::g_pBonusValue3`).
#[rustfmt::skip]
pub const BONUS_VALUE3: [[u8; 4]; 25] = [
    [4, 60, 26, 18], [4, 60, 26, 15], [4, 60, 26, 12],
    [4, 50, 26, 18], [4, 50, 26, 15], [4, 50, 26, 12],
    [4, 40, 26, 18], [4, 40, 26, 15], [4, 40, 26, 12],
    [4, 30, 26, 18], [4, 30, 26, 15], [4, 30, 26, 12],
    [4, 60, 60, 12], [4, 60, 60, 10], [4, 60, 60, 8], [4, 60, 60, 6],
    [4, 50, 60, 12], [4, 50, 60, 10], [4, 50, 60, 8], [4, 50, 60, 6],
    [4, 40, 60, 12], [4, 40, 60, 10], [4, 40, 60, 8], [4, 40, 60, 6], [4, 40, 60, 4],
];

/// Glove preset pairs for `SetItemBonus2` (`Basedef.cpp::g_pBonusValue4`, 27 entries + 3 zero tail).
#[rustfmt::skip]
pub const BONUS_VALUE4: [[u8; 4]; 30] = [
    [2, 30, 72, 30], [2, 30, 72, 25], [2, 30, 72, 20], [2, 30, 72, 15], [2, 30, 72, 10],
    [2, 24, 72, 30], [2, 24, 72, 25], [2, 24, 72, 20], [2, 24, 72, 15], [2, 24, 72, 10],
    [2, 18, 72, 30], [2, 18, 72, 25], [2, 18, 72, 20], [2, 18, 72, 15], [2, 18, 72, 10],
    [60, 10, 72, 30], [60, 10, 72, 25], [60, 10, 72, 20], [60, 10, 72, 15],
    [60, 8, 72, 30], [60, 8, 72, 25], [60, 8, 72, 20], [60, 8, 72, 15],
    [60, 6, 72, 30], [60, 6, 72, 25], [60, 6, 72, 20], [60, 6, 72, 15],
    [0, 0, 0, 0], [0, 0, 0, 0], [0, 0, 0, 0],
];

/// Boot preset pairs for `SetItemBonus2` (`Basedef.cpp::g_pBonusValue5`).
#[rustfmt::skip]
pub const BONUS_VALUE5: [[u8; 4]; 30] = [
    [2, 30, 74, 18], [2, 30, 74, 15], [2, 30, 74, 12],
    [2, 24, 74, 18], [2, 24, 74, 15], [2, 24, 74, 12],
    [2, 18, 74, 18], [2, 18, 74, 15], [2, 18, 74, 12],
    [2, 12, 74, 18], [2, 12, 74, 15], [2, 12, 74, 12],
    [2, 6, 74, 18], [2, 6, 74, 15], [2, 6, 74, 12],
    [2, 30, 60, 10], [2, 30, 60, 8], [2, 30, 60, 6],
    [2, 24, 60, 10], [2, 24, 60, 8], [2, 24, 60, 6],
    [2, 18, 60, 10], [2, 18, 60, 8], [2, 18, 60, 6],
    [2, 12, 60, 10], [2, 12, 60, 8], [2, 12, 60, 6],
    [2, 6, 60, 10], [2, 6, 60, 8], [2, 6, 60, 6],
];

/// Heap-allocated 4×4×400×4 reward lookup table loaded from `LevelItem.txt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelItemTable {
    pub slots: Box<[[[[Item; MAX_LEVEL_ITEM_PER_LEVEL]; 400]; 4]; 4]>,
}

impl Default for LevelItemTable {
    fn default() -> Self {
        Self {
            slots: vec![[[[Item::empty(); MAX_LEVEL_ITEM_PER_LEVEL]; 400]; 4]; 4]
                .into_boxed_slice()
                .try_into()
                .unwrap_or_else(|_| unreachable!()),
        }
    }
}

/// Parses `LevelItem.txt` raw bytes safely without panicking on malformed/non-UTF8 lines (`ReadLevelItemConfig`).
#[must_use]
pub fn parse_level_item_bytes(raw: &[u8]) -> LevelItemTable {
    let mut table = LevelItemTable::default();
    for raw_line in raw.split(|&b| b == b'\n') {
        let line = trim_c_eol(raw_line);
        if line.is_empty() || line[0] == b'#' || line[0] == b'\r' {
            continue;
        }
        let mut ints = [0i32; 10];
        let mut count = 0usize;
        let mut cur = line;
        for slot in &mut ints {
            let (tok, rest) = next_ws_token(cur);
            if tok.is_empty() || (!tok[0].is_ascii_digit() && tok[0] != b'-') {
                break;
            }
            *slot = parse_c_int_bytes(tok);
            count += 1;
            cur = rest;
        }
        if count < 4 {
            continue;
        }
        let (cls, typ, level, idx) = (ints[0], ints[1], ints[2], ints[3]);
        if !(0..=4).contains(&cls)
            || !(0..=4).contains(&typ)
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
                    effect: ints[4] as u8,
                    value: ints[5] as u8,
                },
                ItemEffect {
                    effect: ints[6] as u8,
                    value: ints[7] as u8,
                },
                ItemEffect {
                    effect: ints[8] as u8,
                    value: ints[9] as u8,
                },
            ],
        );
        let (c0, c1) = if cls == 4 { (0, 3) } else { (cls as usize, cls as usize) };
        let (t0, t1) = if typ == 4 { (0, 3) } else { (typ as usize, typ as usize) };
        for cls_slots in &mut table.slots[c0..=c1] {
            for type_slots in &mut cls_slots[t0..=t1] {
                for dst in &mut type_slots[level as usize] {
                    if dst.index == 0 {
                        *dst = item;
                        break;
                    }
                }
            }
        }
    }
    table
}

/// Reads `LevelItem.txt` from disk, returning an empty table if absent.
#[must_use]
pub fn read_level_item_file(path: &Path) -> LevelItemTable {
    fs::read(path).map(|b| parse_level_item_bytes(&b)).unwrap_or_default()
}
