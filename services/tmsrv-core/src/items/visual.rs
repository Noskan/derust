//! Visual network item codes, ancient aura codes, and bounded debug item strings (`BaseItem.cpp`).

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

#[inline]
fn push_byte(out: &mut [u8], pos: &mut usize, b: u8) {
    if *pos < out.len() {
        out[*pos] = b;
        *pos += 1;
    }
}

#[inline]
fn push_u32_dec(out: &mut [u8], pos: &mut usize, mut v: u32) {
    let mut tmp = [0u8; 10];
    let mut len = 0usize;
    loop {
        tmp[len] = b'0' + (v % 10) as u8;
        len += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while len > 0 {
        len -= 1;
        push_byte(out, pos, tmp[len]);
    }
}

#[inline]
fn push_i32_dec(out: &mut [u8], pos: &mut usize, v: i32) {
    if v < 0 {
        push_byte(out, pos, b'-');
        push_u32_dec(out, pos, v.unsigned_abs());
    } else {
        push_u32_dec(out, pos, v as u32);
    }
}

/// Formats bounded `BASE_GetItemCode` into `out`, returning byte length without `core::fmt`.
#[inline]
pub fn write_item_code_buf_len(item: &Item, list: &ItemList, out: &mut [u8]) -> usize {
    let idx = i32::from(item.index);
    if idx <= 0 || idx >= MAX_ITEMLIST as i32 {
        if !out.is_empty() {
            out[0] = 0;
        }
        return 0;
    }
    let Some(entry) = list.get(idx) else {
        if !out.is_empty() {
            out[0] = 0;
        }
        return 0;
    };
    let name_bytes = entry.name_bytes();
    let mut pos = 0usize;
    push_byte(out, &mut pos, b' ');
    let nlen = name_bytes.len().min(out.len().saturating_sub(pos));
    out[pos..pos + nlen].copy_from_slice(&name_bytes[..nlen]);
    pos += nlen;
    for &b in b" : " {
        push_byte(out, &mut pos, b);
    }
    push_i32_dec(out, &mut pos, idx);
    for ef in &item.effects {
        push_byte(out, &mut pos, b'.');
        push_u32_dec(out, &mut pos, u32::from(ef.effect));
        push_byte(out, &mut pos, b'.');
        push_u32_dec(out, &mut pos, u32::from(ef.value));
    }
    if pos < out.len() {
        out[pos] = 0;
    }
    pos
}

/// Formats bounded `BASE_GetItemCode` representation into `out[256]` matching `BaseItem.cpp:78` byte-for-byte.
pub fn write_item_code_buf(item: &Item, list: &ItemList, out: &mut [u8; 256]) {
    out.fill(0);
    let _ = write_item_code_buf_len(item, list, out);
}

/// Allocates and formats `BASE_GetItemCode` string safely.
#[must_use]
pub fn get_item_code(item: &Item, list: &ItemList) -> String {
    let mut buf = [0u8; 256];
    let end = write_item_code_buf_len(item, list, &mut buf);
    let mut s = String::with_capacity(end);
    for &b in &buf[..end] {
        s.push(b as char);
    }
    s
}
