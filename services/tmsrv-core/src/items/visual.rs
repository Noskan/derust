//! Visual network item codes, ancient aura codes, and bounded debug item strings (`BaseItem.cpp`).

use std::fmt::Write as _;

use dbsrv_core::protocol::types::Item;

use crate::tables::MAX_ITEMLIST;
use crate::tables::effects::EF_SANC;
use crate::tables::item_list::ItemList;

use super::eff_svalue;

fn visual_sanc_value(item: &Item) -> (i32, i32) {
    let mut dye = 0i32;
    for ef in &item.effects {
        if (115..=126).contains(&ef.effect) {
            dye = i32::from(ef.effect);
            break;
        }
    }
    for ef in &item.effects {
        if ef.effect == EF_SANC {
            return (i32::from(ef.value), dye);
        }
    }
    if dye != 0 {
        for ef in &item.effects {
            if i32::from(ef.effect) == dye {
                return (i32::from(ef.value), dye);
            }
        }
    }
    (0, dye)
}

#[inline]
const fn visual_sanc_level(value: i32) -> i32 {
    if value < 230 {
        value % 10
    } else if value < 254 {
        10 + (value - 230) / 4
    } else {
        16
    }
}

/// Encodes item index + top-4-bit refinement level for client sync (`BaseItem.cpp:1752`).
#[must_use]
pub fn visual_item_code(item: &Item, mnt: i32) -> i32 {
    let idx = i32::from(item.index);
    if mnt == 14 {
        if (3980..3995).contains(&idx) {
            return idx;
        }
        let mut value = 0i32;
        if (2360..2390).contains(&idx) {
            if eff_svalue(item.effects[0]) <= 0 {
                return 0;
            }
            value = i32::from(item.effects[1].effect) / 10;
        }
        return idx | (value * 0x1000);
    }

    let (value, dye) = visual_sanc_value(item);
    let found = dye != 0 || item.effects.iter().any(|e| e.effect == EF_SANC);
    if !found {
        return idx;
    }
    idx | (visual_sanc_level(value) * 0x1000)
}

/// Encodes armor tint / ancient aura / mount costume byte (`BaseItem.cpp:1787`).
#[must_use]
pub fn visual_anct_code(item: &Item) -> i32 {
    let idx = i32::from(item.index);
    if (2360..=2390).contains(&idx) && eff_svalue(item.effects[0]) > 0 {
        return match item.effects[2].value {
            v @ 11..=20 => 0x100 + i32::from(v),
            35 if idx == 2363 || idx == 2377 => 0x115,
            _ => 0,
        };
    }

    let (value, dye) = visual_sanc_value(item);
    if dye == 0 && value == 0 {
        return 0;
    }
    let level = visual_sanc_level(value);
    const ANCT_TYPE: [i32; 4] = [3, 4, 1, 2];

    if dye != 0 {
        if level <= 9 {
            return dye;
        }
        return (ANCT_TYPE[(value as usize) % 4] << 4) | (dye - 115);
    }
    if value < 230 {
        return 43;
    }
    ANCT_TYPE[(value as usize) % 4] << 4
}

struct BufWriter<'a> {
    buf: &'a mut [u8],
    pos: usize,
}

impl std::fmt::Write for BufWriter<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let bytes = s.as_bytes();
        let avail = self.buf.len().saturating_sub(self.pos);
        let n = bytes.len().min(avail);
        self.buf[self.pos..self.pos + n].copy_from_slice(&bytes[..n]);
        self.pos += n;
        Ok(())
    }
}

/// Formats bounded `BASE_GetItemCode` representation into `out[256]` matching `BaseItem.cpp:78` byte-for-byte.
pub fn write_item_code_buf(item: &Item, list: &ItemList, out: &mut [u8; 256]) {
    out.fill(0);
    let idx = i32::from(item.index);
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        return;
    }
    let Some(entry) = list.get(idx) else {
        return;
    };
    let name_bytes = entry.name_bytes();
    let mut pos = 0usize;
    if pos < out.len() {
        out[pos] = b' ';
        pos += 1;
    }
    let nlen = name_bytes.len().min(out.len().saturating_sub(pos));
    out[pos..pos + nlen].copy_from_slice(&name_bytes[..nlen]);
    pos += nlen;
    let mut w = BufWriter { buf: out, pos };
    let _ = write!(
        w,
        " : {}.{}.{}.{}.{}.{}.{}",
        item.index,
        item.effects[0].effect,
        item.effects[0].value,
        item.effects[1].effect,
        item.effects[1].value,
        item.effects[2].effect,
        item.effects[2].value,
    );
}

/// Allocates and formats `BASE_GetItemCode` string safely.
#[must_use]
pub fn get_item_code(item: &Item, list: &ItemList) -> String {
    let mut buf = [0u8; 256];
    write_item_code_buf(item, list, &mut buf);
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    let mut s = String::with_capacity(end);
    for &b in &buf[..end] {
        let _ = write!(s, "{}", b as char);
    }
    s
}
