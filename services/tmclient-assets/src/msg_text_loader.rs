//! Byte-oriented Latin-1/CP1252-safe parsers for color-tagged help and level-quest
//! text files (`TMScene::LoadMsgText`, `LoadMsgText2`, `LoadMsgText3`, `LoadMsgText4`,
//! and `LoadMsgLevel` in `TMScene_Resources.cpp`).
//!
//! ## Latent Bugs Eliminated
//! - **`LevelQuest[nLvLimit - 1]` buffer underflow/overflow** (`TMScene_Resources.cpp:796`):
//!   blank or malformed lines left `nLvLimit == 0` and wrote `LevelQuest[-1]`, or wrote past
//!   `LevelQuest[400]` when `nLvLimit > 400`.
//! - **Null `m_pMyHuman` dereference** in `LoadMsgText3` (`TMScene_Resources.cpp:685`).

/// Single color-tagged text line (`ARGB` color + raw Latin-1/CP1252 payload bytes,
/// including the leading space byte `&szTemp[6]` / `&szTemp[10]` preserved by legacy `SListBox`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MsgTextLine {
    /// Resolved 32-bit ARGB text color (`dwCol | 0xFF00_0000`).
    pub argb_color: u32,
    /// Raw single-byte text payload (truncated to `<= 255` bytes like `char szText[256]`).
    pub text_bytes: Vec<u8>,
}

#[inline]
fn split_raw_lines(buf: &[u8]) -> impl Iterator<Item = &[u8]> {
    buf.split(|&b| b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
}

#[inline]
fn parse_hex_u32(slice: &[u8]) -> u32 {
    let mut started = false;
    let mut acc = 0_u32;
    for &b in slice {
        if !started && b.is_ascii_whitespace() {
            continue;
        }
        let digit = match b {
            b'0'..=b'9' => u32::from(b - b'0'),
            b'a'..=b'f' => u32::from(b - b'a' + 10),
            b'A'..=b'F' => u32::from(b - b'A' + 10),
            _ => break,
        };
        started = true;
        acc = acc.wrapping_shl(4).wrapping_add(digit);
    }
    acc
}

#[inline]
fn parse_dec_and_hex10(prefix10: &[u8]) -> Option<(i32, u32)> {
    let s = core::str::from_utf8(prefix10).ok()?;
    let mut parts = s.split_whitespace();
    let lv = parts.next()?.parse::<i32>().ok()?;
    let col = u32::from_str_radix(parts.next()?, 16).ok()?;
    Some((lv, col))
}

/// Parses up to `100` `"XXXXXX <text>"` lines (`TMScene::LoadMsgText`).
///
/// # Examples
///
/// ```
/// use tmclient_assets::msg_text_loader::parse_msg_text;
///
/// let raw = b"FFAA00 Bem-vindo a Kersef\r\n00FF88 Segunda linha\n";
/// let lines = parse_msg_text(raw);
/// assert_eq!(lines.len(), 2);
/// assert_eq!(lines[0].argb_color, 0xFFFF_AA00);
/// assert_eq!(&lines[0].text_bytes, b" Bem-vindo a Kersef");
/// ```
pub fn parse_msg_text(buf: &[u8]) -> Vec<MsgTextLine> {
    let mut out = Vec::new();
    if buf.is_empty() {
        return out;
    }
    for (idx, line) in split_raw_lines(buf).enumerate() {
        if idx >= 100 {
            break;
        }
        if line.len() >= 7 && line[6] == b' ' {
            let col = parse_hex_u32(&line[..6]) | 0xFF00_0000;
            let payload = &line[6..line.len().min(6 + 255)];
            out.push(MsgTextLine {
                argb_color: col,
                text_bytes: payload.to_vec(),
            });
        }
    }
    out
}

/// Parses lines within `start_line..=end_line` (scanning up to `560` lines, emitting up to `101`
/// items to match `if (++nCount > 100) break` in `TMScene::LoadMsgText2`).
pub fn parse_msg_text_range(buf: &[u8], start_line: i32, end_line: i32) -> Vec<MsgTextLine> {
    let mut out = Vec::new();
    if buf.is_empty() || end_line < start_line || end_line < 0 {
        return out;
    }
    for (idx, line) in split_raw_lines(buf).enumerate() {
        if idx >= 560 {
            break;
        }
        let line_i = idx as i32;
        if line.len() >= 7 && line[6] == b' ' && line_i >= start_line && line_i <= end_line {
            let col = parse_hex_u32(&line[..6]) | 0xFF00_0000;
            let payload = &line[6..line.len().min(6 + 255)];
            out.push(MsgTextLine {
                argb_color: col,
                text_bytes: payload.to_vec(),
            });
            if out.len() > 100 {
                break;
            }
        }
    }
    out
}

/// Parses level-gated `"LLL XXXXXX <text>"` quest guide lines (`TMScene::LoadMsgText3`),
/// graying out ineligible entries (`0xFF77_7777`) without risking null `m_pMyHuman` dereferences.
pub fn parse_msg_text_level_gated(
    buf: &[u8],
    player_level: i32,
    transcend_grade: i32,
    is_second_class_subcelestial: bool,
) -> Vec<MsgTextLine> {
    let mut out = Vec::new();
    if buf.is_empty() {
        return out;
    }
    let mut lv_limit = 300_i32;
    for (idx, line) in split_raw_lines(buf).enumerate() {
        if idx >= 100 {
            break;
        }
        let prefix_len = line.len().min(10);
        let mut col = 0_u32;
        if let Some((parsed_lv, parsed_col)) = parse_dec_and_hex10(&line[..prefix_len]) {
            lv_limit = parsed_lv;
            col = parsed_col;
        }
        if lv_limit > player_level || (lv_limit > 350 && transcend_grade < 6) || is_second_class_subcelestial {
            col = 0xFF77_7777;
        }
        if line.len() >= 11 && line[10] == b' ' {
            let payload = &line[10..line.len().min(10 + 255)];
            out.push(MsgTextLine {
                argb_color: col | 0xFF00_0000,
                text_bytes: payload.to_vec(),
            });
        }
    }
    out
}

/// Finds the level-up notification message and ARGB color for `player_level`
/// (`TMScene::LoadMsgText4`).
pub fn find_msg_text_for_level(buf: &[u8], player_level: i32, transcend_grade: i32) -> (u32, Option<Vec<u8>>) {
    let mut lv_limit = 300_i32;
    let mut col = 0_u32;
    let mut matched_text = None;

    for (idx, line) in split_raw_lines(buf).enumerate() {
        if idx >= 100 {
            break;
        }
        let prefix_len = line.len().min(10);
        if let Some((parsed_lv, parsed_col)) = parse_dec_and_hex10(&line[..prefix_len]) {
            lv_limit = parsed_lv;
            col = parsed_col;
        }
        if lv_limit == player_level {
            if col == 0x00FF_AAAA && transcend_grade >= 6 {
                col = 0;
            } else if lv_limit <= 350 || transcend_grade >= 6 {
                if line.len() >= 11 && line[10] == b' ' {
                    matched_text = Some(line[10..line.len().min(10 + 255)].to_vec());
                }
            } else {
                col = 0;
            }
            break;
        }
    }
    (col | 0xFF00_0000, matched_text)
}

/// Populates `level_flags[lv - 1] = marker` for every valid 1-based level in `buf`
/// (`TMScene::LoadMsgLevel`), safely skipping `lv <= 0` or `lv > level_flags.len()`
/// and returning the number of levels marked.
pub fn parse_msg_level_flags(buf: &[u8], marker: u8, level_flags: &mut [u8]) -> usize {
    let mut marked = 0_usize;
    for (idx, line) in split_raw_lines(buf).enumerate() {
        if idx >= 100 {
            break;
        }
        let prefix_len = line.len().min(10);
        if let Some((lv, _col)) = parse_dec_and_hex10(&line[..prefix_len])
            && lv >= 1
            && (lv as usize) <= level_flags.len()
        {
            level_flags[(lv as usize) - 1] = marker;
            marked += 1;
        }
    }
    marked
}
