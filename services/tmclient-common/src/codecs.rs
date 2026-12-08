//! Binary and text asset codecs (`Basedef.cpp` loaders and parsers).
//!
//! Provides pure, zero-`unsafe` decoders for `ItemList.bin`, `ExtraItem.bin`,
//! `SkillData.bin`, `strdef.bin`, `serverlist.bin`, `Itemname.bin`, `Mixlist.bin`,
//! `serv00.htm` user-count pages, `itemhelp.dat` / `Mixhelp.dat` hex-color lines,
//! and `itemicon%02d.wyt` sprite-sheet coordinates.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::codecs::{item_icon_sheet_coord, parse_item_help_line, parse_user_count};
//!
//! let mut counts = [0i32; 11];
//! let mut week = 0;
//! let mut day = 0;
//! let n = parse_user_count(b"12\n-1\n7\n", &mut counts, Some(&mut week), Some(&mut day));
//! assert_eq!(n, 3);
//! assert_eq!((counts[0], counts[1], counts[3], week), (-1, 12, 7, -1));
//!
//! let (col, text) = parse_item_help_line(b"FFFF0000 Atalho\r\n").unwrap();
//! assert_eq!((col, text), (0xFFFF_0000, &b"Atalho"[..]));
//!
//! assert_eq!(item_icon_sheet_coord(143, 1000), Some((2, 300, 400, 100)));
//! ```

use crate::checksum::get_sum;
use crate::tables::SERVER_LIST_CIPHER_KEY;
use crate::types::{
    ItemListEntry, MAX_ITEMLIST, MAX_SERVERGROUP, MAX_SERVERNUMBER, MAX_SPELL_LIST, MIXLIST_EXPECTED_BYTES, SpellEntry,
    StaticEffect,
};

/// Byte size of one serialized `STRUCT_ITEMLIST` (`140` bytes).
pub const ITEMLIST_ENTRY_BYTES: usize = 140;
/// Byte size of one `ExtraItem.bin` record (`2`-byte index + `140`-byte `STRUCT_ITEMLIST`).
pub const EXTRAITEM_RECORD_BYTES: usize = ITEMLIST_ENTRY_BYTES + 2;
/// Byte size of one serialized `STRUCT_SPELL` (`96` bytes).
pub const SPELL_ENTRY_BYTES: usize = 96;

/// Applies the `0x5A` bytewise XOR cipher in place (`ItemList.bin`, `SkillData.bin`, `strdef.bin`).
#[inline]
pub fn xor_5a_in_place(buf: &mut [u8]) {
    let (chunks, rem) = buf.as_chunks_mut::<16>();
    for chunk in chunks {
        for b in chunk {
            *b ^= 0x5A;
        }
    }
    for b in rem {
        *b ^= 0x5A;
    }
}

#[inline]
fn read_i16(b: &[u8], off: usize) -> i16 {
    i16::from_le_bytes([b[off], b[off + 1]])
}

#[inline]
fn read_i32(b: &[u8], off: usize) -> i32 {
    i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// Decodes a single 140-byte `STRUCT_ITEMLIST` record (already XOR-decoded).
pub fn decode_item_list_entry(raw: &[u8; ITEMLIST_ENTRY_BYTES]) -> ItemListEntry {
    let mut name = [0u8; 64];
    name.copy_from_slice(&raw[0..64]);
    let mut effects = [StaticEffect::default(); 12];
    for (i, slot) in effects.iter_mut().enumerate() {
        let base = 80 + i * 4;
        *slot = StaticEffect {
            effect: read_i16(raw, base),
            value: read_i16(raw, base + 2),
        };
    }
    ItemListEntry {
        name,
        index_mesh: read_i16(raw, 64),
        index_texture: read_i16(raw, 66),
        index_visual_effect: read_i16(raw, 68),
        req_lvl: read_i16(raw, 70),
        req_str: read_i16(raw, 72),
        req_int: read_i16(raw, 74),
        req_dex: read_i16(raw, 76),
        req_con: read_i16(raw, 78),
        effects,
        price: read_i32(raw, 128),
        unique: read_i16(raw, 132),
        pos: read_i16(raw, 134),
        extra: read_i16(raw, 136),
        grade: read_i16(raw, 138),
    }
}

/// Decodes `ItemList.bin` raw bytes (at least `6500 * 140` bytes) into `MAX_ITEMLIST` entries.
pub fn decode_item_list_bytes(file_bytes: &[u8]) -> Option<Vec<ItemListEntry>> {
    let needed = MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES;
    if file_bytes.len() < needed {
        return None;
    }
    let mut decoded = file_bytes[..needed].to_vec();
    xor_5a_in_place(&mut decoded);
    let mut items = Vec::with_capacity(MAX_ITEMLIST);
    for chunk in decoded.as_chunks::<ITEMLIST_ENTRY_BYTES>().0 {
        items.push(decode_item_list_entry(chunk));
    }
    Some(items)
}

/// Applies valid 7662-format `ExtraItem.bin` records onto an existing item list (`Basedef.cpp:154-179`).
/// Returns `true` if `extra_bytes` had a valid record-multiple length and was applied.
pub fn apply_extra_item_bytes(items: &mut [ItemListEntry], extra_bytes: &[u8]) -> bool {
    if !extra_bytes.len().is_multiple_of(EXTRAITEM_RECORD_BYTES) {
        return false;
    }
    for rec in extra_bytes.as_chunks::<EXTRAITEM_RECORD_BYTES>().0 {
        let idx = i16::from_le_bytes([rec[0], rec[1]]);
        if idx > 0
            && (idx as usize) < items.len()
            && (idx as usize) < MAX_ITEMLIST
            && let Ok(raw) = rec[2..].try_into()
        {
            items[idx as usize] = decode_item_list_entry(raw);
        }
    }
    true
}

/// Decodes a single 96-byte `STRUCT_SPELL` record (already XOR-decoded).
pub fn decode_spell_entry(raw: &[u8; SPELL_ENTRY_BYTES]) -> SpellEntry {
    let mut act1 = [0u8; 8];
    let mut act2 = [0u8; 8];
    act1.copy_from_slice(&raw[48..56]);
    act2.copy_from_slice(&raw[56..64]);
    SpellEntry {
        skill_point: read_i32(raw, 0),
        target_type: read_i32(raw, 4),
        mana_spent: read_i32(raw, 8),
        delay: read_i32(raw, 12),
        range: read_i32(raw, 16),
        instance_type: read_i32(raw, 20),
        instance_value: read_i32(raw, 24),
        tick_type: read_i32(raw, 28),
        tick_value: read_i32(raw, 32),
        affect_type: read_i32(raw, 36),
        affect_value: read_i32(raw, 40),
        affect_time: read_i32(raw, 44),
        act1,
        act2,
        instance_attribute: read_i32(raw, 64),
        tick_attribute: read_i32(raw, 68),
        aggressive: read_i32(raw, 72),
        max_target: read_i32(raw, 76),
        party: read_i32(raw, 80),
        affect_resist: read_i32(raw, 84),
        passive: read_i32(raw, 88),
        force_damage: read_i32(raw, 92),
    }
}

/// Decodes `SkillData.bin` bytes (`248 * 96` bytes) into `MAX_SPELL_LIST` spells.
pub fn decode_skill_bin_bytes(file_bytes: &[u8]) -> Option<Vec<SpellEntry>> {
    let needed = MAX_SPELL_LIST * SPELL_ENTRY_BYTES;
    if file_bytes.len() < needed {
        return None;
    }
    let mut decoded = file_bytes[..needed].to_vec();
    xor_5a_in_place(&mut decoded);
    let mut spells = Vec::with_capacity(MAX_SPELL_LIST);
    for chunk in decoded.as_chunks::<SPELL_ENTRY_BYTES>().0 {
        spells.push(decode_spell_entry(chunk));
    }
    Some(spells)
}

/// Verifies the trailing 4-byte `BASE_GetSum` checksum of `strdef.bin` (`256,000 + 4` bytes)
/// and XOR-decodes the 256,000-byte payload in place (`BASE_ReadMessageBin`).
pub fn decode_message_bin_in_place(payload_256k: &mut [u8], expected_checksum: i32) -> bool {
    if payload_256k.len() != 256_000 {
        return false;
    }
    if get_sum(payload_256k) != expected_checksum {
        return false;
    }
    xor_5a_in_place(payload_256k);
    true
}

/// Verifies `AttributeMap.dat` (`1,048,576` payload bytes + 4-byte little-endian checksum).
pub fn verify_attribute_map_bytes(file_bytes: &[u8]) -> Option<&[u8; 1024 * 1024]> {
    const MAP_BYTES: usize = 1024 * 1024;
    if file_bytes.len() < MAP_BYTES + 4 {
        return None;
    }
    let map: &[u8; MAP_BYTES] = file_bytes[..MAP_BYTES].try_into().ok()?;
    let tsum = read_i32(file_bytes, MAP_BYTES);
    if get_sum(map) == tsum { Some(map) } else { None }
}

/// Validates that a `Mixlist.bin` byte buffer has the exact WYD Global 200+200 record size.
#[inline]
pub const fn is_valid_mixlist_size(byte_len: usize) -> bool {
    byte_len == MIXLIST_EXPECTED_BYTES
}

/// Decodes the `10 x 11 x 64`-byte (`7040` bytes) `serverlist.bin` subtraction cipher in place.
pub fn decode_server_list_in_place(buf: &mut [u8]) -> bool {
    const EXPECTED: usize = MAX_SERVERGROUP * MAX_SERVERNUMBER * 64;
    if buf.len() < EXPECTED {
        return false;
    }
    for entry in buf[..EXPECTED].as_chunks_mut::<64>().0 {
        for (i, b) in entry.iter_mut().enumerate() {
            *b = b.wrapping_sub(SERVER_LIST_CIPHER_KEY[63 - i]);
        }
    }
    true
}

/// Decodes one 64-byte `Itemname.bin` name buffer (`Name[n] -= n` for `0..62`) with safe truncation.
pub fn decode_item_name_field(name: &mut [u8; 64]) {
    for (n, b) in name.iter_mut().enumerate().take(62) {
        *b = b.wrapping_sub(n as u8);
    }
    let nul_pos = name.iter().position(|&c| c == 0).unwrap_or(64);
    if nul_pos >= 63 {
        name[63] = 0;
        name[62] = 0;
    }
}

/// Parses `serv00.htm` channel user counts and optional castle week/day (`BASE_ParseUserCount`).
pub fn parse_user_count(
    page: &[u8],
    user_counts: &mut [i32],
    mut out_week: Option<&mut i32>,
    mut out_day: Option<&mut i32>,
) -> usize {
    for slot in user_counts.iter_mut() {
        *slot = -1;
    }
    if let Some(w) = out_week.as_deref_mut() {
        *w = -1;
    }
    if let Some(d) = out_day.as_deref_mut() {
        *d = -1;
    }
    if user_counts.is_empty() {
        return 0;
    }

    let channels = user_counts.len() - 1;
    let mut cursor = 0usize;
    let mut read_count = 0usize;

    for k in 0..(channels + 2) {
        while cursor < page.len() && page[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= page.len() {
            break;
        }
        let start = cursor;
        if page[cursor] == b'-' || page[cursor] == b'+' {
            cursor += 1;
        }
        let digits_start = cursor;
        while cursor < page.len() && page[cursor].is_ascii_digit() {
            cursor += 1;
        }
        if cursor == digits_start {
            break;
        }
        let Ok(token) = core::str::from_utf8(&page[start..cursor]) else {
            break;
        };
        let val = token.parse::<i64>().unwrap_or(0) as i32;
        if k < channels {
            user_counts[k + 1] = val;
        } else if k == channels {
            if let Some(w) = out_week.as_deref_mut() {
                *w = val;
            }
        } else if k == channels + 1
            && let Some(d) = out_day.as_deref_mut()
        {
            *d = val;
        }
        read_count += 1;
    }

    read_count
}

/// Parses one `itemhelp.dat` / `Mixhelp.dat` line (`8`-digit `AARRGGBB` or legacy `6`-digit `RRGGBB`).
pub fn parse_item_help_line(line: &[u8]) -> Option<(u32, &[u8])> {
    let nul_end = line.iter().position(|&b| b == 0).unwrap_or(line.len());
    let capped = &line[..nul_end.min(255)];
    let mut len = capped.len();
    while len > 0 && (capped[len - 1] == b'\n' || capped[len - 1] == b'\r') {
        len -= 1;
    }
    let trimmed = &capped[..len];

    let mut hex_len = 0usize;
    while hex_len < 8 && hex_len < trimmed.len() && trimmed[hex_len].is_ascii_hexdigit() {
        hex_len += 1;
    }

    if hex_len == 8 && (trimmed.len() == 8 || trimmed[8] == b' ' || trimmed[8] == b'\t') {
        let hex_str = core::str::from_utf8(&trimmed[..8]).ok()?;
        let color = u32::from_str_radix(hex_str, 16).ok()?;
        let text = if trimmed.len() > 8 { &trimmed[9..] } else { &[][..] };
        Some((color, text))
    } else if hex_len == 6 && (trimmed.len() == 6 || trimmed[6] == b' ' || trimmed[6] == b'\t') {
        let hex_str = core::str::from_utf8(&trimmed[..6]).ok()?;
        let color = u32::from_str_radix(hex_str, 16).ok()? | 0xFF00_0000;
        let text = if trimmed.len() > 6 { &trimmed[7..] } else { &[][..] };
        Some((color, text))
    } else {
        None
    }
}

/// Computes `(sheet, start_x, start_y, cell_size)` in `itemicon%02d.wyt` (`GetItemIconSheetCoord`).
pub const fn item_icon_sheet_coord(icon_index: i32, sheet_width: i32) -> Option<(i32, i32, i32, i32)> {
    if icon_index < 0 {
        return None;
    }
    let sheet = icon_index / 100 + 1;
    if sheet < 1 || sheet >= 100 {
        return None;
    }
    let cell = if sheet_width >= 1000 { sheet_width / 10 } else { 35 };
    let slot = icon_index % 100;
    Some((sheet, (slot % 10) * cell, (slot / 10) * cell, cell))
}
