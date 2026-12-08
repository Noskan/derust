//! Safe Rust binary & text stream loaders for `client/src/common/Basedef.cpp` (Wave 4, Front 4).
//!
//! Replaces raw C `fread`, `fscanf("%23s")`, `fgets`, `sscanf_s`, and `strncpy` initialization
//! routines with bounds-checked, zero-`unsafe` (`#![forbid(unsafe_code)]`) slice codecs operating
//! directly on raw client buffers.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::basedef_loaders::{
//!     apply_initial_item_reprice_raw, parse_effect_strings_stream, parse_ui_string_stream,
//!     screen_resize, week_number_from_unix_secs,
//! };
//! use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
//! use tmclient_common::types::MAX_ITEMLIST;
//!
//! assert_eq!(screen_resize(1024, 100.0), 128.0);
//! assert_eq!(week_number_from_unix_secs(86_400 * 10), 7);
//!
//! let mut raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
//! apply_initial_item_reprice_raw(&mut raw_items);
//! let p412 = i32::from_le_bytes(
//!     raw_items[412 * 140 + 128..412 * 140 + 132].try_into().unwrap(),
//! );
//! assert_eq!(p412, 4_000_000);
//!
//! let mut eff = [[0u8; 24]; 4];
//! assert_eq!(parse_effect_strings_stream(b"STR INT DEX", true, &mut eff), 3);
//! assert_eq!(&eff[1][..3], b"STR");
//!
//! let mut ui = [[0u8; 64]; 8];
//! assert_eq!(parse_ui_string_stream(b"2 Confirmar\n999 Ignorado\n", &mut ui), 1);
//! assert_eq!(&ui[2][..9], b"Confirmar");
//! ```

use crate::checksum::get_sum;
use crate::codecs::{
    EXTRAITEM_RECORD_BYTES, ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, decode_item_name_field, is_valid_mixlist_size,
    xor_5a_in_place,
};
use crate::types::{MAX_ITEMLIST, MAX_SPELL_LIST};

/// Byte size of the `Mixlist.bin` result section (`200 * 2,664 = 532,800` bytes).
pub const MIXLIST_RESULT_SECTION_BYTES: usize = 200 * 2_664;
/// Byte size of the `Mixlist.bin` need section (`200 * 64 = 12,800` bytes).
pub const MIXLIST_NEED_SECTION_BYTES: usize = 200 * 64;
/// Byte size of the `strdef.bin` string payload (`2,000 * 128 = 256,000` bytes).
pub const MESSAGE_TABLE_BYTES: usize = 256_000;
/// Maximum replacement entries read from `ItemPrice.bin`.
pub const MAX_ITEM_PRICE_REPLACE: usize = 100;

/// Scales a virtual `800px`-baseline UI coordinate to `screen_width` (`BASE_ScreenResize`).
///
/// Preserves the exact IEEE-754 `f32` evaluation order `(screen_width as f32) * (size / 800.0)`.
#[inline]
pub fn screen_resize(screen_width: u32, size: f32) -> f32 {
    (screen_width as f32) * (size / 800.0_f32)
}

/// Computes the WYD server day/week index from a 64-bit Unix timestamp (`BASE_GetWeekNumber`).
///
/// Fixes the legacy 32-bit unsigned `time_t / 86400u` signedness conversion hazard using
/// Euclidean integer division over `i64`.
#[inline]
pub const fn week_number_from_unix_secs(now_secs: i64) -> i32 {
    (now_secs.div_euclid(86_400) - 3) as i32
}

/// Decodes and validates a `Mixlist.bin` byte stream into raw result and need buffers (`BASE_ReadMixList`).
///
/// Both destination buffers are zeroed first and re-zeroed if the input length differs from
/// `545,600` bytes (rejecting truncated or trailing-garbage files).
pub fn decode_mix_list_raw(file_bytes: &[u8], out_results: &mut [u8], out_needs: &mut [u8]) -> bool {
    if out_results.len() < MIXLIST_RESULT_SECTION_BYTES || out_needs.len() < MIXLIST_NEED_SECTION_BYTES {
        return false;
    }
    out_results[..MIXLIST_RESULT_SECTION_BYTES].fill(0);
    out_needs[..MIXLIST_NEED_SECTION_BYTES].fill(0);
    if !is_valid_mixlist_size(file_bytes.len()) {
        return false;
    }
    out_results[..MIXLIST_RESULT_SECTION_BYTES].copy_from_slice(&file_bytes[..MIXLIST_RESULT_SECTION_BYTES]);
    out_needs[..MIXLIST_NEED_SECTION_BYTES].copy_from_slice(
        &file_bytes[MIXLIST_RESULT_SECTION_BYTES..MIXLIST_RESULT_SECTION_BYTES + MIXLIST_NEED_SECTION_BYTES],
    );
    true
}

/// Decodes `ItemList.bin` (`0x5A` XOR) and optional `ExtraItem.bin` overlays into `out_item_list`
/// (`BASE_ReadItemList`).
pub fn decode_item_list_raw(item_list_file: &[u8], extra_item_file: Option<&[u8]>, out_item_list: &mut [u8]) -> bool {
    let needed = MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES;
    if item_list_file.len() < needed || out_item_list.len() < needed {
        return false;
    }
    out_item_list[..needed].copy_from_slice(&item_list_file[..needed]);
    xor_5a_in_place(&mut out_item_list[..needed]);

    if let Some(extra) = extra_item_file
        && !extra.is_empty()
        && extra.len().is_multiple_of(EXTRAITEM_RECORD_BYTES)
    {
        for rec in extra.as_chunks::<EXTRAITEM_RECORD_BYTES>().0 {
            let idx = i16::from_le_bytes([rec[0], rec[1]]);
            if idx > 0 && (idx as usize) < MAX_ITEMLIST {
                let dst_start = (idx as usize) * ITEMLIST_ENTRY_BYTES;
                out_item_list[dst_start..dst_start + ITEMLIST_ENTRY_BYTES].copy_from_slice(&rec[2..]);
            }
        }
    }
    true
}

/// Decodes `SkillData.bin` (`248 * 96` bytes XOR `0x5A`) into `out_spells` (`BASE_ReadSkillBin`).
pub fn decode_skill_bin_raw(skill_file: &[u8], out_spells: &mut [u8]) -> bool {
    let needed = MAX_SPELL_LIST * SPELL_ENTRY_BYTES;
    if skill_file.len() < needed || out_spells.len() < needed {
        return false;
    }
    out_spells[..needed].copy_from_slice(&skill_file[..needed]);
    xor_5a_in_place(&mut out_spells[..needed]);
    true
}

/// Verifies `strdef.bin` (`256,000` payload bytes + `4`-byte `BASE_GetSum` checksum) and XOR-decodes
/// into `out_messages` (`BASE_ReadMessageBin`).
pub fn decode_message_bin_raw(strdef_file: &[u8], out_messages: &mut [u8]) -> bool {
    if out_messages.len() < MESSAGE_TABLE_BYTES {
        return false;
    }
    out_messages[..MESSAGE_TABLE_BYTES].fill(0);
    if strdef_file.len() < MESSAGE_TABLE_BYTES + 4 {
        return false;
    }
    let payload = &strdef_file[..MESSAGE_TABLE_BYTES];
    let expected = i32::from_le_bytes([
        strdef_file[MESSAGE_TABLE_BYTES],
        strdef_file[MESSAGE_TABLE_BYTES + 1],
        strdef_file[MESSAGE_TABLE_BYTES + 2],
        strdef_file[MESSAGE_TABLE_BYTES + 3],
    ]);
    if get_sum(payload) != expected {
        return false;
    }
    out_messages[..MESSAGE_TABLE_BYTES].copy_from_slice(payload);
    xor_5a_in_place(&mut out_messages[..MESSAGE_TABLE_BYTES]);
    true
}

#[inline]
fn write_item_price_raw(out_item_list: &mut [u8], idx: usize, price: i32) {
    if idx < MAX_ITEMLIST {
        let off = idx * ITEMLIST_ENTRY_BYTES + 128;
        if off + 4 <= out_item_list.len() {
            out_item_list[off..off + 4].copy_from_slice(&price.to_le_bytes());
        }
    }
}

/// Applies hardcoded Oriharukon/Lactolerium dust & powder prices (`BASE_InitialItemRePrice`).
pub fn apply_initial_item_reprice_raw(out_item_list: &mut [u8]) {
    write_item_price_raw(out_item_list, 412, 4_000_000);
    write_item_price_raw(out_item_list, 413, 8_000_000);
    write_item_price_raw(out_item_list, 419, 400_000);
    write_item_price_raw(out_item_list, 420, 800_000);
}

/// Applies `(index: i32, price: i32)` pairs from `ItemPrice.bin` onto `out_item_list`
/// (`BASE_ReadItemPrice`), returning the number of updated entries.
pub fn apply_item_price_stream_raw(item_price_bytes: &[u8], out_item_list: &mut [u8]) -> usize {
    let mut applied = 0usize;
    for pair in item_price_bytes.as_chunks::<8>().0.iter().take(MAX_ITEM_PRICE_REPLACE) {
        let idx = i32::from_le_bytes([pair[0], pair[1], pair[2], pair[3]]);
        if idx == 0 {
            break;
        }
        let price = i32::from_le_bytes([pair[4], pair[5], pair[6], pair[7]]);
        if idx > 0 && (idx as usize) < MAX_ITEMLIST {
            write_item_price_raw(out_item_list, idx as usize, price);
            applied += 1;
        }
    }
    applied
}

/// Decodes `68`-byte `(index: i32, encoded_name: [u8; 64])` records from `Itemname.bin` into
/// `out_item_list` (`ReadItemName`), returning the number of valid names applied.
pub fn apply_item_name_stream_raw(item_name_bytes: &[u8], out_item_list: &mut [u8]) -> usize {
    let mut applied = 0usize;
    for rec in item_name_bytes.as_chunks::<68>().0.iter().take(MAX_ITEMLIST) {
        let idx = i32::from_le_bytes([rec[0], rec[1], rec[2], rec[3]]);
        let mut name = [0u8; 64];
        name.copy_from_slice(&rec[4..68]);
        decode_item_name_field(&mut name);
        if idx >= 0 && (idx as usize) < MAX_ITEMLIST {
            let off = (idx as usize) * ITEMLIST_ENTRY_BYTES;
            if off + 64 <= out_item_list.len() {
                out_item_list[off..off + 64].copy_from_slice(&name);
                applied += 1;
            }
        }
    }
    applied
}

/// Parses whitespace-delimited tokens from `EffectString.txt` or `EffectSubString.txt` into
/// NUL-terminated 24-byte slots (`BASE_InitEffectString`).
///
/// When `skip_slot_zero` is `true` (matching `g_pAffectTable[1..MAX_EFFECT_STRING_TABLE]`),
/// slot `0` is left untouched and tokens populate `1..out_table24.len()`.
pub fn parse_effect_strings_stream(text: &[u8], skip_slot_zero: bool, out_table24: &mut [[u8; 24]]) -> usize {
    let start_slot = usize::from(skip_slot_zero);
    if start_slot >= out_table24.len() {
        return 0;
    }
    let mut cursor = 0usize;
    let mut written = 0usize;
    for slot in &mut out_table24[start_slot..] {
        while cursor < text.len() && text[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= text.len() {
            break;
        }
        let tok_start = cursor;
        while cursor < text.len() && !text[cursor].is_ascii_whitespace() && text[cursor] != 0 {
            cursor += 1;
        }
        let tok = &text[tok_start..cursor];
        let copy_len = tok.len().min(23);
        slot.fill(0);
        slot[..copy_len].copy_from_slice(&tok[..copy_len]);
        written += 1;
    }
    written
}

/// Parses `<index> <token>` lines from `UIString.txt` into 64-byte NUL-terminated entries
/// (`ReadUIString`), returning the count of valid updated slots.
pub fn parse_ui_string_stream(text: &[u8], out_ui_strings: &mut [[u8; 64]]) -> usize {
    let mut updated = 0usize;
    for raw_line in text.split(|&b| b == b'\n') {
        let line = raw_line.strip_suffix(b"\r").unwrap_or(raw_line);
        let mut cur = 0usize;
        while cur < line.len() && line[cur].is_ascii_whitespace() {
            cur += 1;
        }
        if cur >= line.len() {
            continue;
        }
        let idx_start = cur;
        if line[cur] == b'-' || line[cur] == b'+' {
            cur += 1;
        }
        let dig_start = cur;
        while cur < line.len() && line[cur].is_ascii_digit() {
            cur += 1;
        }
        if cur == dig_start {
            continue;
        }
        let Ok(idx_str) = core::str::from_utf8(&line[idx_start..cur]) else {
            continue;
        };
        let Ok(idx) = idx_str.parse::<i32>() else {
            continue;
        };
        while cur < line.len() && line[cur].is_ascii_whitespace() {
            cur += 1;
        }
        if cur >= line.len() {
            continue;
        }
        let tok_start = cur;
        while cur < line.len() && !line[cur].is_ascii_whitespace() && line[cur] != 0 {
            cur += 1;
        }
        if cur == tok_start || idx < 0 || (idx as usize) >= out_ui_strings.len() {
            continue;
        }
        let tok = &line[tok_start..cur];
        let copy_len = tok.len().min(63);
        let dst = &mut out_ui_strings[idx as usize];
        dst.fill(0);
        dst[..copy_len].copy_from_slice(&tok[..copy_len]);
        updated += 1;
    }
    updated
}
