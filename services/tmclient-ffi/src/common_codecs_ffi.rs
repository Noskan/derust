//! C ABI FFI exports for `Basedef.cpp` checksums, binary/text codecs, and string rules.
//!
//! # Safety Contract
//! All pointer parameters passed across the C ABI must either be null (handled safely as no-op / `0`)
//! or point to valid buffers matching the C declarations in `client/src/common/tmclient_common_ffi.h`.

#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::ffi::CStr;
use std::slice;

use tmclient_common::checksum::{DEFAULT_HIT_RATE, get_sum, get_sum2};
use tmclient_common::codecs::{
    EXTRAITEM_RECORD_BYTES, ITEMLIST_ENTRY_BYTES, decode_item_name_field, decode_server_list_in_place,
    is_valid_mixlist_size, item_icon_sheet_coord, parse_item_help_line, parse_user_count, xor_5a_in_place,
};
use tmclient_common::strings::{
    c_str_bytes, check_chat_valid, check_guild_name, check_valid_string, is_clear_string, is_clear_string2_ansi,
    trans_curse, underbar_to_space, wrap_chat_text_into,
};
use tmclient_common::types::{CurseRule, MAX_ITEMLIST};

#[inline]
unsafe fn cstr_bytes<'a>(ptr: *const u8) -> &'a [u8] {
    if ptr.is_null() {
        &[]
    } else {
        unsafe { CStr::from_ptr(ptr.cast()).to_bytes() }
    }
}

/// Populates `out_hit_rate[1024]` (`BASE_InitializeHitRate`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_init_hit_rate(out_hit_rate: *mut i32) {
    if out_hit_rate.is_null() {
        return;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_hit_rate, 1024) };
    dst.copy_from_slice(&DEFAULT_HIT_RATE);
}

/// Evaluates `BASE_GetSum` via the `7x256` compile-time LUT.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_sum(ptr: *const u8, size: i32) -> i32 {
    if ptr.is_null() || size <= 0 {
        return 0;
    }
    let bytes = unsafe { slice::from_raw_parts(ptr, size as usize) };
    get_sum(bytes)
}

/// Evaluates `BASE_GetSum2` via the `9x256` compile-time LUT.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_sum2(ptr: *const u8, size: i32) -> i32 {
    if ptr.is_null() || size <= 0 {
        return 0;
    }
    let bytes = unsafe { slice::from_raw_parts(ptr, size as usize) };
    get_sum2(bytes)
}

use crate::table_cache::invalidate_table_cache;

/// XORs `buf[0..size]` in place with `0x5A`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_xor_5a(buf: *mut u8, size: i32) {
    if buf.is_null() || size <= 0 {
        return;
    }
    let slice = unsafe { slice::from_raw_parts_mut(buf, size as usize) };
    xor_5a_in_place(slice);
    invalidate_table_cache();
}

/// Validates and applies 7662-format `ExtraItem.bin` records directly onto raw `g_pItemList`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_apply_extra_items(
    item_list_bytes: *mut u8,
    extra_bytes: *const u8,
    extra_len: usize,
) -> i32 {
    if item_list_bytes.is_null() || extra_bytes.is_null() {
        return 0;
    }
    if !extra_len.is_multiple_of(EXTRAITEM_RECORD_BYTES) {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(item_list_bytes, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    let src = unsafe { slice::from_raw_parts(extra_bytes, extra_len) };
    for rec in src.as_chunks::<EXTRAITEM_RECORD_BYTES>().0 {
        let idx = i16::from_le_bytes([rec[0], rec[1]]);
        if idx > 0 && (idx as usize) < MAX_ITEMLIST {
            let off = (idx as usize) * ITEMLIST_ENTRY_BYTES;
            dst[off..(off + ITEMLIST_ENTRY_BYTES)].copy_from_slice(&rec[2..]);
        }
    }
    invalidate_table_cache();
    1
}

/// Checks whether `byte_len` matches WYD Global `Mixlist.bin` (`545,600` bytes).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_is_valid_mixlist_size(byte_len: usize) -> i32 {
    is_valid_mixlist_size(byte_len) as i32
}

/// Decodes `serverlist.bin` (`7040` bytes) subtraction cipher in place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_decode_server_list(buf: *mut u8, byte_len: usize) -> i32 {
    if buf.is_null() {
        return 0;
    }
    let slice = unsafe { slice::from_raw_parts_mut(buf, byte_len) };
    decode_server_list_in_place(slice) as i32
}

/// Decodes one 64-byte `Itemname.bin` record (`Name[n] -= n`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_decode_item_name(name64: *mut u8) {
    if name64.is_null() {
        return;
    }
    let arr = unsafe { &mut *name64.cast::<[u8; 64]>() };
    decode_item_name_field(arr);
}

/// Replaces `'_'` with `' '` up to the first `NUL` byte (`BASE_UnderBarToSpace`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_underbar_to_space(str_ptr: *mut u8) {
    if str_ptr.is_null() {
        return;
    }
    let len = unsafe { CStr::from_ptr(str_ptr.cast()).to_bytes().len() };
    let slice = unsafe { slice::from_raw_parts_mut(str_ptr, len) };
    underbar_to_space(slice);
}

/// Parses `serv00.htm` channel counts (`BASE_ParseUserCount`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_parse_user_count(
    page: *const u8,
    out_counts: *mut i32,
    max_counts: i32,
    out_week: *mut i32,
    out_day: *mut i32,
) -> i32 {
    if !out_counts.is_null() && max_counts > 0 {
        for slot in unsafe { slice::from_raw_parts_mut(out_counts, max_counts as usize) } {
            *slot = -1;
        }
    }
    if !out_week.is_null() {
        unsafe { *out_week = -1 };
    }
    if !out_day.is_null() {
        unsafe { *out_day = -1 };
    }
    if page.is_null() || out_counts.is_null() || max_counts < 1 {
        return 0;
    }
    let page_bytes = unsafe { cstr_bytes(page) };
    let counts = unsafe { slice::from_raw_parts_mut(out_counts, max_counts as usize) };
    let week_ref = if out_week.is_null() {
        None
    } else {
        Some(unsafe { &mut *out_week })
    };
    let day_ref = if out_day.is_null() {
        None
    } else {
        Some(unsafe { &mut *out_day })
    };
    parse_user_count(page_bytes, counts, week_ref, day_ref) as i32
}

/// `IsClearString` over C string `str_ptr`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_is_clear_string(str_ptr: *const u8, target: i32) -> i32 {
    if str_ptr.is_null() {
        return 1;
    }
    is_clear_string(unsafe { cstr_bytes(str_ptr) }, target)
}

/// `IsClearString2` (single-byte CP1252 ANSI) over `str_ptr`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_is_clear_string2(str_ptr: *const u8, target: i32) -> i32 {
    if str_ptr.is_null() || target < 0 {
        return 1;
    }
    is_clear_string2_ansi(unsafe { cstr_bytes(str_ptr) }, target as usize)
}

/// `BASE_CheckValidString` over `name_ptr`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_check_valid_string(name_ptr: *const u8) -> i8 {
    if name_ptr.is_null() {
        return 0;
    }
    check_valid_string(unsafe { cstr_bytes(name_ptr) })
}

/// `BASE_CheckChatValid`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_check_chat_valid(chat_ptr: *const u8) -> i8 {
    check_chat_valid(unsafe { cstr_bytes(chat_ptr) })
}

/// `BASE_TransCurse` over `sz_ptr` using `stCurse[curse_count]` (`32` bytes per rule).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_trans_curse(sz_ptr: *mut u8, curse_bytes: *const u8, curse_count: usize) -> *mut u8 {
    if sz_ptr.is_null() || curse_bytes.is_null() || curse_count == 0 {
        return sz_ptr;
    }
    let in_bytes = unsafe { cstr_bytes(sz_ptr) };
    let mut work = [0u8; 128];
    let copy_n = in_bytes.len().min(127);
    work[..copy_n].copy_from_slice(&in_bytes[..copy_n]);
    let before = work;

    let raw_rules = unsafe { slice::from_raw_parts(curse_bytes, curse_count * 32) };
    let mut rules = Vec::with_capacity(curse_count);
    for chunk in raw_rules.as_chunks::<32>().0 {
        let mut original = [0u8; 16];
        let mut replacement = [0u8; 16];
        original.copy_from_slice(&chunk[0..16]);
        replacement.copy_from_slice(&chunk[16..32]);
        rules.push(CurseRule { original, replacement });
    }

    trans_curse(&mut work, &rules);
    if work != before {
        let new_len = c_str_bytes(&work).len();
        let dst = unsafe { slice::from_raw_parts_mut(sz_ptr, new_len + 1) };
        dst[..new_len].copy_from_slice(&work[..new_len]);
        dst[new_len] = 0;
    }
    sz_ptr
}

/// `BASE_WrapChatText` writing into `out_lines[max_lines][128]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_wrap_chat_text(
    text_ptr: *const u8,
    max_line_len: usize,
    out_lines: *mut [u8; 128],
    max_lines: i32,
) -> i32 {
    if text_ptr.is_null() || out_lines.is_null() || max_lines <= 0 || max_line_len == 0 {
        return 0;
    }
    let text = unsafe { cstr_bytes(text_ptr) };
    if text.is_empty() {
        return 0;
    }
    let lines = unsafe { slice::from_raw_parts_mut(out_lines, max_lines as usize) };
    wrap_chat_text_into(text, max_line_len, lines) as i32
}

/// `CheckGuildName`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_check_guild_name(guild_ptr: *const u8, subguild: bool) -> i8 {
    if guild_ptr.is_null() {
        return 0;
    }
    check_guild_name(unsafe { cstr_bytes(guild_ptr) }, subguild)
}

/// `ParseItemHelpLine`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_parse_item_help_line(
    line_ptr: *const u8,
    out_color: *mut u32,
    out_help: *mut u8,
    help_cap: usize,
) -> bool {
    if !out_color.is_null() {
        unsafe { *out_color = 0 };
    }
    if !out_help.is_null() && help_cap > 0 {
        unsafe { *out_help = 0 };
    }
    if line_ptr.is_null() {
        return false;
    }
    let Some((color, text)) = parse_item_help_line(unsafe { cstr_bytes(line_ptr) }) else {
        return false;
    };
    if !out_color.is_null() {
        unsafe { *out_color = color };
    }
    if !out_help.is_null() && help_cap > 0 {
        let dst = unsafe { slice::from_raw_parts_mut(out_help, help_cap) };
        let n = text.len().min(help_cap - 1);
        dst[..n].copy_from_slice(&text[..n]);
        dst[n] = 0;
    }
    true
}

/// `GetItemIconSheetCoord`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_item_icon_sheet_coord(
    icon_index: i32,
    sheet_width: i32,
    out_sheet: *mut i32,
    out_sx: *mut i32,
    out_sy: *mut i32,
    out_size: *mut i32,
) -> bool {
    let Some((sheet, sx, sy, sz)) = item_icon_sheet_coord(icon_index, sheet_width) else {
        return false;
    };
    if !out_sheet.is_null() {
        unsafe { *out_sheet = sheet };
    }
    if !out_sx.is_null() {
        unsafe { *out_sx = sx };
    }
    if !out_sy.is_null() {
        unsafe { *out_sy = sy };
    }
    if !out_size.is_null() {
        unsafe { *out_size = sz };
    }
    true
}
