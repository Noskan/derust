//! Safe Rust 10-line block parsers and raw byte views for `itemhelp.dat` and `Mixhelp.dat`
//! (`ReadItemHelpStream` and `ReadMixHelpStream` in `client/src/common/Basedef.cpp`).
//!
//! Eliminates the legacy `fgets(szTemp, 256)` line-splitting desynchronization bug (where a single
//! line longer than 255 bytes spilled into the next help row and corrupted all subsequent 10-line
//! blocks) while providing zero-copy views over C++ `STRUCT_ITEMHELP` (`1,188` bytes) and
//! `STRUCT_MIXHELP` (`1,320` bytes) arrays.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::basedef_help::{
//!     ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView,
//!     read_item_help_into_raw, read_mix_help_into_raw,
//! };
//!
//! let mut ih_raw = vec![0u8; 4 * ITEMHELP_ENTRY_BYTES];
//! let stream = b"2\nFF00FF00 Linha_1\n00000000 _\n3\n4\n5\n6\n7\n8\n9\n";
//! assert_eq!(read_item_help_into_raw(stream, &mut ih_raw, 4), 1);
//! let ih_view = RawItemHelpView::new(&ih_raw);
//! assert_eq!(ih_view.color_at(2, 0), 0xFF00_FF00);
//! assert_eq!(ih_view.help_slice(2, 0), b"Linha_1");
//!
//! let mut mh_raw = vec![0u8; 4 * MIXHELP_ENTRY_BYTES];
//! let mstream = b"Espada_Sagrada 1 42\nFF88AAFF Passo_1\n2\n3\n4\n5\n6\n7\n8\n9\n";
//! assert_eq!(read_mix_help_into_raw(mstream, &mut mh_raw, 4), 1);
//! let mh_view = RawMixHelpView::new(&mh_raw);
//! assert_eq!(mh_view.icon_at(1), 42);
//! assert_eq!(mh_view.name_slice(1), b"Espada_Sagrada");
//! ```

use crate::codecs::parse_item_help_line;

/// Number of help lines per `STRUCT_ITEMHELP` / `STRUCT_MIXHELP` record.
pub const HELP_LINES_PER_BLOCK: usize = 9;
/// Byte capacity of each help/name text field (`char[128]`).
pub const HELP_LINE_CAP: usize = 128;
/// Serialized byte size of `STRUCT_ITEMHELP` (`9 * 4 + 9 * 128 = 1,188` bytes).
pub const ITEMHELP_ENTRY_BYTES: usize = HELP_LINES_PER_BLOCK * 4 + HELP_LINES_PER_BLOCK * HELP_LINE_CAP;
/// Serialized byte size of `STRUCT_MIXHELP` (`9 * 4 + 4 + 9 * 128 + 128 = 1,320` bytes).
pub const MIXHELP_ENTRY_BYTES: usize =
    HELP_LINES_PER_BLOCK * 4 + 4 + HELP_LINES_PER_BLOCK * HELP_LINE_CAP + HELP_LINE_CAP;
/// Legacy block cap in `ReadMixHelpStream`.
pub const LEGACY_MIXHELP_MAX_BLOCKS: usize = 1_500;

struct LineIter<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> LineIter<'a> {
    #[inline]
    const fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    #[inline]
    fn next_line(&mut self) -> Option<&'a [u8]> {
        if self.pos >= self.data.len() {
            return None;
        }
        let start = self.pos;
        match self.data[start..].iter().position(|&b| b == b'\n') {
            Some(rel) => {
                self.pos = start + rel + 1;
                Some(&self.data[start..self.pos])
            }
            None => {
                self.pos = self.data.len();
                Some(&self.data[start..])
            }
        }
    }
}

#[inline]
fn parse_leading_i32(line: &[u8]) -> Option<i32> {
    let mut cur = 0usize;
    while cur < line.len() && line[cur].is_ascii_whitespace() {
        cur += 1;
    }
    if cur >= line.len() {
        return None;
    }
    let start = cur;
    if line[cur] == b'-' || line[cur] == b'+' {
        cur += 1;
    }
    let dig = cur;
    while cur < line.len() && line[cur].is_ascii_digit() {
        cur += 1;
    }
    if cur == dig {
        return None;
    }
    core::str::from_utf8(&line[start..cur]).ok()?.parse::<i32>().ok()
}

#[inline]
fn parse_mix_header(line: &[u8]) -> Option<(&[u8], i32, i32)> {
    let mut cur = 0usize;
    while cur < line.len() && line[cur].is_ascii_whitespace() {
        cur += 1;
    }
    if cur >= line.len() {
        return None;
    }
    let name_start = cur;
    while cur < line.len() && !line[cur].is_ascii_whitespace() && line[cur] != 0 {
        cur += 1;
    }
    let name = &line[name_start..cur];
    if name.is_empty() {
        return None;
    }

    while cur < line.len() && line[cur].is_ascii_whitespace() {
        cur += 1;
    }
    let rest1 = &line[cur..];
    let item_idx = parse_leading_i32(rest1)?;
    let mut c2 = 0usize;
    while c2 < rest1.len() && rest1[c2].is_ascii_whitespace() {
        c2 += 1;
    }
    if c2 < rest1.len() && (rest1[c2] == b'-' || rest1[c2] == b'+') {
        c2 += 1;
    }
    while c2 < rest1.len() && rest1[c2].is_ascii_digit() {
        c2 += 1;
    }
    let icon = parse_leading_i32(&rest1[c2..])?;
    Some((name, item_idx, icon))
}

#[inline]
fn write_help_line_raw(entry_bytes: &mut [u8], colors_off: usize, lines_off: usize, slot: usize, line: &[u8]) {
    let col_pos = colors_off + slot * 4;
    let txt_pos = lines_off + slot * HELP_LINE_CAP;
    if let Some((color, help_txt)) = parse_item_help_line(line) {
        entry_bytes[col_pos..col_pos + 4].copy_from_slice(&color.to_le_bytes());
        let dst = &mut entry_bytes[txt_pos..txt_pos + HELP_LINE_CAP];
        dst.fill(0);
        let n = help_txt.len().min(HELP_LINE_CAP - 1);
        dst[..n].copy_from_slice(&help_txt[..n]);
    } else {
        entry_bytes[col_pos..col_pos + 4].copy_from_slice(&0u32.to_le_bytes());
        entry_bytes[txt_pos] = 0;
    }
}

/// Parses an `itemhelp.dat` stream directly into a raw `STRUCT_ITEMHELP[max_index]` byte slice
/// (`ReadItemHelpStream`), returning the number of 10-line blocks consumed.
pub fn read_item_help_into_raw(stream: &[u8], out_raw: &mut [u8], max_index: usize) -> usize {
    if max_index == 0 || out_raw.len() < max_index * ITEMHELP_ENTRY_BYTES {
        return 0;
    }
    let mut iter = LineIter::new(stream);
    let mut blocks = 0usize;
    while blocks < max_index {
        let Some(hdr_line) = iter.next_line() else {
            break;
        };
        let item_idx = parse_leading_i32(hdr_line).unwrap_or(-1);
        let valid_idx = if item_idx >= 0 && (item_idx as usize) < max_index {
            Some(item_idx as usize)
        } else {
            None
        };

        for slot in 0..HELP_LINES_PER_BLOCK {
            let Some(body_line) = iter.next_line() else {
                break;
            };
            if let Some(idx) = valid_idx {
                let base = idx * ITEMHELP_ENTRY_BYTES;
                write_help_line_raw(&mut out_raw[base..base + ITEMHELP_ENTRY_BYTES], 0, 36, slot, body_line);
            }
        }
        blocks += 1;
    }
    blocks
}

/// Parses a `Mixhelp.dat` stream directly into a raw `STRUCT_MIXHELP[max_index]` byte slice
/// (`ReadMixHelpStream`), returning the number of 10-line blocks consumed.
pub fn read_mix_help_into_raw(stream: &[u8], out_raw: &mut [u8], max_index: usize) -> usize {
    if max_index == 0 || out_raw.len() < max_index * MIXHELP_ENTRY_BYTES {
        return 0;
    }
    let mut iter = LineIter::new(stream);
    let mut blocks = 0usize;
    let block_cap = LEGACY_MIXHELP_MAX_BLOCKS.max(max_index).min(LEGACY_MIXHELP_MAX_BLOCKS);
    while blocks < block_cap {
        let Some(hdr_line) = iter.next_line() else {
            break;
        };
        let valid_idx = if let Some((name, item_idx, icon)) = parse_mix_header(hdr_line)
            && item_idx >= 0
            && (item_idx as usize) < max_index
        {
            let idx = item_idx as usize;
            let base = idx * MIXHELP_ENTRY_BYTES;
            let entry = &mut out_raw[base..base + MIXHELP_ENTRY_BYTES];
            entry[36..40].copy_from_slice(&icon.to_le_bytes());
            let name_dst = &mut entry[1192..1320];
            name_dst.fill(0);
            let n = name.len().min(127);
            name_dst[..n].copy_from_slice(&name[..n]);
            Some(idx)
        } else {
            None
        };

        for slot in 0..HELP_LINES_PER_BLOCK {
            let Some(body_line) = iter.next_line() else {
                break;
            };
            if let Some(idx) = valid_idx {
                let base = idx * MIXHELP_ENTRY_BYTES;
                write_help_line_raw(&mut out_raw[base..base + MIXHELP_ENTRY_BYTES], 0, 40, slot, body_line);
            }
        }
        blocks += 1;
    }
    blocks
}

/// Zero-copy view over a raw `g_pItemHelp` array (`STRUCT_ITEMHELP`, `1,188` bytes per record).
#[derive(Clone, Copy)]
pub struct RawItemHelpView<'a> {
    bytes: &'a [u8],
}

impl<'a> RawItemHelpView<'a> {
    /// Wraps a raw `STRUCT_ITEMHELP` byte buffer.
    #[inline]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// Reads `Color[line_idx]` (`0..9`) for `item_idx`.
    #[inline]
    pub fn color_at(&self, item_idx: usize, line_idx: usize) -> u32 {
        if line_idx >= HELP_LINES_PER_BLOCK {
            return 0;
        }
        let off = item_idx
            .saturating_mul(ITEMHELP_ENTRY_BYTES)
            .saturating_add(line_idx * 4);
        let Some(b) = self.bytes.get(off..off + 4) else {
            return 0;
        };
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }

    /// Reads `Help[line_idx]` up to its first NUL byte.
    #[inline]
    pub fn help_slice(&self, item_idx: usize, line_idx: usize) -> &'a [u8] {
        if line_idx >= HELP_LINES_PER_BLOCK {
            return &[];
        }
        let off = item_idx
            .saturating_mul(ITEMHELP_ENTRY_BYTES)
            .saturating_add(36 + line_idx * HELP_LINE_CAP);
        let Some(s) = self.bytes.get(off..off + HELP_LINE_CAP) else {
            return &[];
        };
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        &s[..end]
    }
}

/// Zero-copy view over a raw `g_pItemMixHelp` / `m_stMissionHelp` array (`STRUCT_MIXHELP`, `1,320` bytes).
#[derive(Clone, Copy)]
pub struct RawMixHelpView<'a> {
    bytes: &'a [u8],
}

impl<'a> RawMixHelpView<'a> {
    /// Wraps a raw `STRUCT_MIXHELP` byte buffer.
    #[inline]
    pub const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes }
    }

    /// Reads `Color[line_idx]` (`0..9`) for `item_idx`.
    #[inline]
    pub fn color_at(&self, item_idx: usize, line_idx: usize) -> u32 {
        if line_idx >= HELP_LINES_PER_BLOCK {
            return 0;
        }
        let off = item_idx
            .saturating_mul(MIXHELP_ENTRY_BYTES)
            .saturating_add(line_idx * 4);
        let Some(b) = self.bytes.get(off..off + 4) else {
            return 0;
        };
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }

    /// Reads `Icon` (`offset +36`) for `item_idx`.
    #[inline]
    pub fn icon_at(&self, item_idx: usize) -> i32 {
        let off = item_idx.saturating_mul(MIXHELP_ENTRY_BYTES).saturating_add(36);
        let Some(b) = self.bytes.get(off..off + 4) else {
            return 0;
        };
        i32::from_le_bytes([b[0], b[1], b[2], b[3]])
    }

    /// Reads `Help[line_idx]` (`offset +40`) up to its first NUL byte.
    #[inline]
    pub fn help_slice(&self, item_idx: usize, line_idx: usize) -> &'a [u8] {
        if line_idx >= HELP_LINES_PER_BLOCK {
            return &[];
        }
        let off = item_idx
            .saturating_mul(MIXHELP_ENTRY_BYTES)
            .saturating_add(40 + line_idx * HELP_LINE_CAP);
        let Some(s) = self.bytes.get(off..off + HELP_LINE_CAP) else {
            return &[];
        };
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        &s[..end]
    }

    /// Reads `Name` (`offset +1192`) up to its first NUL byte.
    #[inline]
    pub fn name_slice(&self, item_idx: usize) -> &'a [u8] {
        let off = item_idx.saturating_mul(MIXHELP_ENTRY_BYTES).saturating_add(1192);
        let Some(s) = self.bytes.get(off..off + HELP_LINE_CAP) else {
            return &[];
        };
        let end = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        &s[..end]
    }
}
