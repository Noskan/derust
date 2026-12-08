//! C ABI FFI bindings connecting `TMScene_Resources.cpp` (`ReadRCBin`, `LoadMsgText`,
//! `LoadMsgText2`, `LoadMsgText3`, `LoadMsgText4`, `LoadMsgLevel`) to
//! `#![forbid(unsafe_code)]` `tmclient-assets`.

use std::cell::RefCell;
use std::os::raw::c_char;
use std::slice;

use tmclient_assets::msg_text_loader::{
    MsgTextLine, find_msg_text_for_level, parse_msg_level_flags, parse_msg_text, parse_msg_text_level_gated,
    parse_msg_text_range,
};
use tmclient_assets::rc_bin_parser::{RcControlRecord, parse_rc_bin_into};

thread_local! {
    static RC_BIN_CACHE: RefCell<Vec<RcControlRecord>> = const { RefCell::new(Vec::new()) };
    static MSG_LINES_CACHE: RefCell<Vec<MsgTextLine>> = const { RefCell::new(Vec::new()) };
}

/// Parses a binary UI scene layout buffer (`FieldScene2.bin`, `SelCharScene2.bin`, etc.)
/// into thread-local `RC_BIN_CACHE`, returning the decoded control count (`>= 0`) or `-1`
/// on malformed/unsupported control records.
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes when `raw_len > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_parse_rc_bin(raw_bytes: *const u8, raw_len: usize) -> i32 {
    if raw_len > 0 && raw_bytes.is_null() {
        return -1;
    }
    let raw = if raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_bytes, raw_len) }
    };
    RC_BIN_CACHE.with(|cell| {
        let mut recs = cell.borrow_mut();
        match parse_rc_bin_into(raw, &mut recs) {
            Ok(n) => n as i32,
            Err(_) => {
                recs.clear();
                -1
            }
        }
    })
}

/// Retrieves decoded `RcControlRecord` `#index` from `RC_BIN_CACHE` into `out_rec`.
/// Returns `1` on success or `0` if `index` is out of range.
///
/// # Safety
///
/// `out_rec` must reference a valid writable `RcControlRecord`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_get_rc_record(index: usize, out_rec: *mut RcControlRecord) -> i32 {
    if out_rec.is_null() {
        return 0;
    }
    RC_BIN_CACHE.with(|cell| {
        let recs = cell.borrow();
        let Some(&rec) = recs.get(index) else {
            return 0;
        };
        unsafe { *out_rec = rec };
        1
    })
}

/// Parses `LoadMsgText` (`mode == 1`), `LoadMsgText2` (`mode == 2`, `arg_a = start_line`,
/// `arg_b = end_line`), or `LoadMsgText3` (`mode == 3`, `arg_a = player_lv`, `arg_b = ntrans`,
/// `arg_c != 0 => is_subcelestial`) into `MSG_LINES_CACHE`, returning the line count (`>= 0`).
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes when `raw_len > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_parse_msg_lines(
    raw_bytes: *const u8,
    raw_len: usize,
    mode: i32,
    arg_a: i32,
    arg_b: i32,
    arg_c: i32,
) -> i32 {
    if raw_len > 0 && raw_bytes.is_null() {
        return -1;
    }
    let raw = if raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_bytes, raw_len) }
    };
    let parsed = match mode {
        1 => parse_msg_text(raw),
        2 => parse_msg_text_range(raw, arg_a, arg_b),
        3 => parse_msg_text_level_gated(raw, arg_a, arg_b, arg_c != 0),
        _ => return -1,
    };
    let count = parsed.len() as i32;
    MSG_LINES_CACHE.with(|cell| *cell.borrow_mut() = parsed);
    count
}

/// Copies line `#index` from `MSG_LINES_CACHE` into NUL-terminated `out_text[..text_cap]`
/// and `*out_argb_color`, returning `1` on success or `0`.
///
/// # Safety
///
/// `out_argb_color` must reference a valid `u32` and `out_text` `text_cap` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_get_msg_line(
    index: usize,
    out_argb_color: *mut u32,
    out_text: *mut c_char,
    text_cap: usize,
) -> i32 {
    if out_argb_color.is_null() || out_text.is_null() || text_cap == 0 {
        return 0;
    }
    MSG_LINES_CACHE.with(|cell| {
        let lines = cell.borrow();
        let Some(line) = lines.get(index) else {
            return 0;
        };
        unsafe { *out_argb_color = line.argb_color };
        let clen = line.text_bytes.len().min(text_cap - 1);
        let dst = unsafe { slice::from_raw_parts_mut(out_text.cast::<u8>(), text_cap) };
        dst[..clen].copy_from_slice(&line.text_bytes[..clen]);
        dst[clen] = 0;
        1
    })
}

/// Safe `TMScene::LoadMsgText4` replacement returning `dwCol | 0xFF00_0000` and writing any
/// matched level message into NUL-terminated `out_text[..text_cap]`.
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes (when `raw_len > 0`); if `out_text`
/// is non-null and `text_cap > 0`, `out_text` must reference `text_cap` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_find_msg_for_level(
    raw_bytes: *const u8,
    raw_len: usize,
    player_level: i32,
    transcend_grade: i32,
    out_text: *mut c_char,
    text_cap: usize,
) -> u32 {
    if raw_len > 0 && raw_bytes.is_null() {
        return 0;
    }
    let raw = if raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_bytes, raw_len) }
    };
    let (color, maybe_text) = find_msg_text_for_level(raw, player_level, transcend_grade);
    if let Some(bytes) = maybe_text
        && !out_text.is_null()
        && text_cap > 0
    {
        let clen = bytes.len().min(text_cap - 1);
        let dst = unsafe { slice::from_raw_parts_mut(out_text.cast::<u8>(), text_cap) };
        dst[..clen].copy_from_slice(&bytes[..clen]);
        dst[clen] = 0;
    }
    color
}

/// Safe `TMScene::LoadMsgLevel` replacement writing `marker` into `level_flags[lv - 1]`
/// with strict `1 <= lv <= flags_cap` bounds checking (eliminating `LevelQuest[-1]` underflow).
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes (when `raw_len > 0`) and `level_flags`
/// `flags_cap` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_parse_msg_level_flags(
    raw_bytes: *const u8,
    raw_len: usize,
    marker: u8,
    level_flags: *mut u8,
    flags_cap: usize,
) -> usize {
    if level_flags.is_null() || flags_cap == 0 || (raw_len > 0 && raw_bytes.is_null()) {
        return 0;
    }
    let raw = if raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_bytes, raw_len) }
    };
    let flags = unsafe { slice::from_raw_parts_mut(level_flags, flags_cap) };
    parse_msg_level_flags(raw, marker, flags)
}
