//! String table (`Language.txt` / `strdef.bin`) and 2-pass `mobname.txt` loaders.
//!
//! Replaces `Basedef.cpp::BASE_GetLanguage` (fixing the `sprintf(str, table[idx])`
//! format-string vulnerability), `BaseLoaders.cpp::BASE_InitializeMessage`,
//! `BASE_WriteMessageBin`/`ReadMessageBin`, and `BASE_InitializeMobname`.

use crate::strings::EnglishTable;
use crate::tables::MAX_STRING;

use super::{get_sum_simd, next_ws_token, parse_c_int_bytes, trim_c_eol, xor_bytes_simd};

/// Length of each fixed message row (`128` bytes).
pub const LANG_ENTRY_LEN: usize = 128;

/// Format argument accepted by [`LanguageTable::format`].
#[derive(Debug, Clone, Copy)]
pub enum LangArg<'a> {
    Int(i32),
    Str(&'a [u8]),
}

/// Owned `MAX_STRING x 128` localization table (`g_pMessageStringTable`).
#[derive(Debug, Clone)]
pub struct LanguageTable {
    entries: Vec<[u8; LANG_ENTRY_LEN]>,
}

impl Default for LanguageTable {
    fn default() -> Self {
        Self::new()
    }
}

impl LanguageTable {
    /// Creates an empty zero-initialized message table (`2000 x 128` bytes).
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: vec![[0u8; LANG_ENTRY_LEN]; MAX_STRING],
        }
    }

    /// Parses `Language.txt` raw bytes (`BaseLoaders.cpp::BASE_InitializeMessage`).
    ///
    /// Rejects indices `<= 0` or `>= MAX_STRING`, entries without `\t`, and empty/oversize payloads (`>= 128`).
    #[must_use]
    pub fn from_txt_bytes(raw: &[u8]) -> Self {
        let mut table = Self::new();
        for raw_line in raw.split(|&b| b == b'\n') {
            let mut line = trim_c_eol(raw_line);
            if line.len() > 510 {
                line = &line[..510];
            }
            let (idx_tok, _) = next_ws_token(line);
            let idx = parse_c_int_bytes(idx_tok);
            if idx <= 0 || idx as usize >= MAX_STRING {
                continue;
            }
            let tab_scan_limit = line.len().min(256);
            let Some(tab_pos) = line[..tab_scan_limit].iter().position(|&b| b == b'\t') else {
                continue;
            };
            let rest = &line[tab_pos + 1..];
            let end = rest
                .iter()
                .take(LANG_ENTRY_LEN)
                .position(|&b| b == b'\t' || b == b'\n' || b == 0)
                .unwrap_or_else(|| rest.len().min(LANG_ENTRY_LEN));
            if end == 0 || end >= LANG_ENTRY_LEN {
                continue;
            }
            let dst = &mut table.entries[idx as usize];
            dst.fill(0);
            dst[..end].copy_from_slice(&rest[..end]);
        }
        table
    }

    /// Returns populated slice `1..MAX_STRING` with NUL-trimmed raw bytes.
    #[must_use]
    pub fn get_raw(&self, idx: i32) -> Option<&[u8]> {
        if idx < 0 || idx as usize >= MAX_STRING {
            return None;
        }
        let slot = &self.entries[idx as usize];
        let len = slot.iter().position(|&b| b == 0).unwrap_or(LANG_ENTRY_LEN);
        (len > 0).then_some(&slot[..len])
    }

    /// Populates a list of all non-empty message indices `(1..MAX_STRING)`.
    #[must_use]
    pub fn populated_indices(&self) -> Vec<usize> {
        (1..MAX_STRING).filter(|&i| self.entries[i][0] != 0).collect()
    }

    /// Finds the first string-table index `1..MAX_STRING` matching exact message bytes (`Rejects.cpp:250-252`).
    #[must_use]
    pub fn find_id(&self, msg: &[u8]) -> Option<i32> {
        if msg.is_empty() {
            return None;
        }
        let first = msg[0];
        for i in 1..MAX_STRING {
            if self.entries[i][0] == first && self.get_raw(i as i32) == Some(msg) {
                return Some(i as i32);
            }
        }
        None
    }

    /// Safely formats message `idx` replacing `%s` / `%d` tokens sequentially (`Basedef.cpp::BASE_GetLanguage`).
    ///
    /// Out-of-bounds indices yield `b"[UNHANDLED]"` identically to legacy C++. Unknown specifiers
    /// and excess placeholders are emitted literally without format-string UB.
    ///
    /// ```rust
    /// use tmsrv_core::loaders::language::{LangArg, LanguageTable};
    /// let tbl = LanguageTable::from_txt_bytes(b"1 _NN_Test\tLevel %d unlocked for %s!\n");
    /// assert_eq!(
    ///     tbl.format(1, &[LangArg::Int(400), LangArg::Str(b"Hero")]),
    ///     b"Level 400 unlocked for Hero!"
    /// );
    /// assert_eq!(tbl.format(9999, &[]), b"[UNHANDLED]");
    /// ```
    #[must_use]
    pub fn format(&self, idx: i32, args: &[LangArg<'_>]) -> Vec<u8> {
        let mut out = Vec::with_capacity(LANG_ENTRY_LEN);
        self.format_into(idx, args, &mut out);
        out
    }

    /// Formats message `idx` into caller-owned buffer `out` without fresh allocation when reused.
    pub fn format_into(&self, idx: i32, args: &[LangArg<'_>], out: &mut Vec<u8>) {
        out.clear();
        if idx < 0 || idx as usize >= MAX_STRING {
            out.extend_from_slice(b"[UNHANDLED]");
            return;
        }
        let slot = &self.entries[idx as usize];
        let len = slot.iter().position(|&b| b == 0).unwrap_or(LANG_ENTRY_LEN);
        let tmpl = &slot[..len];
        let mut arg_i = 0usize;
        let mut i = 0usize;
        while i < tmpl.len() {
            if tmpl[i] == b'%' && i + 1 < tmpl.len() {
                if tmpl[i + 1] == b'%' {
                    out.push(b'%');
                    i += 2;
                    continue;
                }
                if arg_i < args.len() {
                    match tmpl[i + 1] {
                        b's' => {
                            if let LangArg::Str(s) = args[arg_i] {
                                out.extend_from_slice(s);
                                arg_i += 1;
                                i += 2;
                                continue;
                            }
                        }
                        b'd' | b'i' => {
                            if let LangArg::Int(v) = args[arg_i] {
                                use std::io::Write;
                                let _ = write!(out, "{v}");
                                arg_i += 1;
                                i += 2;
                                continue;
                            }
                        }
                        _ => {}
                    }
                }
            }
            out.push(tmpl[i]);
            i += 1;
        }
    }

    /// Encodes the table into `0x5A`-XOR'd `strdef.bin` bytes (`MAX_STRING * 128 + 4`) plus raw checksum.
    #[must_use]
    pub fn encode_strdef_bin(&self) -> (Vec<u8>, i32) {
        let payload_len = MAX_STRING * LANG_ENTRY_LEN;
        let mut buf = vec![0u8; payload_len + 4];
        for (src, dst) in self
            .entries
            .iter()
            .zip(buf[..payload_len].as_chunks_mut::<LANG_ENTRY_LEN>().0.iter_mut())
        {
            dst.copy_from_slice(src);
        }
        let sum = get_sum_simd(&buf[..payload_len]);
        xor_bytes_simd(&mut buf[..payload_len], 0x5A);
        buf[payload_len..].copy_from_slice(&sum.to_le_bytes());
        (buf, sum)
    }

    /// Decodes `0x5A`-XOR'd `strdef.bin` bytes back into [`LanguageTable`] and returns plain [`get_sum_simd`].
    pub fn decode_strdef_bin(enc: &[u8]) -> Result<(Self, i32), &'static str> {
        let payload_len = MAX_STRING * LANG_ENTRY_LEN;
        if enc.len() < payload_len {
            return Err("strdef.bin truncated");
        }
        let mut plain = enc[..payload_len].to_vec();
        xor_bytes_simd(&mut plain, 0x5A);
        let sum = get_sum_simd(&plain);
        let mut table = Self::new();
        for (dst, src) in table
            .entries
            .iter_mut()
            .zip(plain.as_chunks::<LANG_ENTRY_LEN>().0.iter())
        {
            dst.copy_from_slice(src);
        }
        Ok((table, sum))
    }
}

/// Parses 2-pass `mobname.txt` bytes into `EnglishTable` (`BaseLoaders.cpp::BASE_InitializeMobname`).
pub fn load_mobname_bytes(english: &mut EnglishTable, raw: &[u8], offset: i32) {
    if offset == 0 {
        english.clear();
    }
    let mut idx = 0usize;
    for raw_line in raw.split(|&b| b == b'\n') {
        let mut line = trim_c_eol(raw_line);
        if line.len() > 510 {
            line = &line[..510];
        }
        let (part1, _) = next_ws_token(line);
        let tab_limit = line.len().min(256);
        let Some(tab_pos) = line[..tab_limit].iter().position(|&b| b == b'\t') else {
            continue;
        };
        let rest = &line[tab_pos + 1..];
        let end = rest
            .iter()
            .take(LANG_ENTRY_LEN)
            .position(|&b| b == b'\t' || b == b'\n' || b == 0)
            .unwrap_or_else(|| rest.len().min(LANG_ENTRY_LEN));
        let cont = &rest[..end];
        if part1.is_empty() || part1.len() >= 16 || cont.is_empty() || cont.len() >= 16 {
            continue;
        }
        if offset == 0 {
            if idx >= crate::tables::MAX_ENGLISH {
                break;
            }
            english.set(idx, part1, cont, part1);
            idx += 1;
        } else if !english.update_mid_translation(part1, cont) {
            break;
        }
    }
}
