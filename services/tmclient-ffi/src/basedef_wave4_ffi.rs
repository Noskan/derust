//! C ABI FFI wrappers for Wave 4 Front 4 (`Basedef.cpp` binary/text asset loaders & helpers).

use std::slice;

use tmclient_common::basedef_help::{
    ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, read_item_help_into_raw, read_mix_help_into_raw,
};
use tmclient_common::basedef_loaders::{
    MESSAGE_TABLE_BYTES, apply_initial_item_reprice_raw, apply_item_name_stream_raw, apply_item_price_stream_raw,
    decode_item_list_raw, decode_message_bin_raw, parse_effect_strings_stream, parse_ui_string_stream, screen_resize,
    week_number_from_unix_secs,
};
use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
use tmclient_common::types::MAX_ITEMLIST;

use crate::table_cache::invalidate_table_cache;

/// Scales `size` from `800`-wide baseline (`BASE_ScreenResize`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_screen_resize(screen_width: u32, size: f32) -> f32 {
    screen_resize(screen_width, size)
}

/// Computes `BASE_GetWeekNumber()` using 64-bit signed floor division (fixing Bug #18).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_week_number(unix_secs: i64) -> i32 {
    week_number_from_unix_secs(unix_secs)
}

/// Decodes `ItemList.bin` (+ optional `ExtraItem.bin`) into `out_item_list` (`6500 * 140` bytes).
///
/// # Safety
/// `item_list_file` (`item_list_file_len`B), `extra_file` (`extra_len`B), and `out_item_list` (`6500*140`B) valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_decode_item_list_raw(
    item_list_file: *const u8,
    item_list_file_len: usize,
    extra_file: *const u8,
    extra_len: usize,
    out_item_list: *mut u8,
) -> i32 {
    if item_list_file.is_null() || out_item_list.is_null() {
        return 0;
    }
    let file_slice = unsafe { slice::from_raw_parts(item_list_file, item_list_file_len) };
    let extra_opt = if extra_file.is_null() || extra_len == 0 {
        None
    } else {
        Some(unsafe { slice::from_raw_parts(extra_file, extra_len) })
    };
    let out_slice = unsafe { slice::from_raw_parts_mut(out_item_list, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    let ok = decode_item_list_raw(file_slice, extra_opt, out_slice);
    invalidate_table_cache();
    i32::from(ok)
}

/// Validates and XOR-decodes `UI/strdef.bin` into `out_messages` (`256,000` bytes).
///
/// # Safety
/// `file_ptr` must reference `file_len` readable bytes; `out_messages` `256,000` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_decode_message_bin_raw(
    file_ptr: *const u8,
    file_len: usize,
    out_messages: *mut u8,
) -> i32 {
    if file_ptr.is_null() || out_messages.is_null() {
        return 0;
    }
    let f = unsafe { slice::from_raw_parts(file_ptr, file_len) };
    let out = unsafe { slice::from_raw_parts_mut(out_messages, MESSAGE_TABLE_BYTES) };
    i32::from(decode_message_bin_raw(f, out))
}

/// Applies hardcoded dust/gem prices (`412`, `413`, `419`, `420`) (`BASE_InitialItemRePrice`).
///
/// # Safety
/// `item_list_bytes` must reference `6500 * 140` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_initial_item_reprice_raw(item_list_bytes: *mut u8) {
    if item_list_bytes.is_null() {
        return;
    }
    let out = unsafe { slice::from_raw_parts_mut(item_list_bytes, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    apply_initial_item_reprice_raw(out);
    invalidate_table_cache();
}

/// Applies `ItemPrice.bin` `(index, price)` pairs into `item_list_bytes` (`BASE_ReadItemPrice`).
///
/// # Safety
/// `stream_ptr` must reference `stream_len` readable bytes; `item_list_bytes` `6500 * 140` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_apply_item_price_stream_raw(
    stream_ptr: *const u8,
    stream_len: usize,
    item_list_bytes: *mut u8,
) -> usize {
    if stream_ptr.is_null() || item_list_bytes.is_null() {
        return 0;
    }
    let stream = unsafe { slice::from_raw_parts(stream_ptr, stream_len) };
    let out = unsafe { slice::from_raw_parts_mut(item_list_bytes, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    let n = apply_item_price_stream_raw(stream, out);
    invalidate_table_cache();
    n
}

/// Applies `Itemname.bin` 68-byte records into `item_list_bytes` (`ReadItemName`).
///
/// # Safety
/// `stream_ptr` must reference `stream_len` readable bytes; `item_list_bytes` `6500 * 140` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_apply_item_name_stream_raw(
    stream_ptr: *const u8,
    stream_len: usize,
    item_list_bytes: *mut u8,
) -> usize {
    if stream_ptr.is_null() || item_list_bytes.is_null() {
        return 0;
    }
    let stream = unsafe { slice::from_raw_parts(stream_ptr, stream_len) };
    let out = unsafe { slice::from_raw_parts_mut(item_list_bytes, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    let n = apply_item_name_stream_raw(stream, out);
    invalidate_table_cache();
    n
}

/// Parses `UI/UIString.txt` into `g_UIString[500][64]` (`ReadUIString`).
///
/// # Safety
/// `stream_ptr` must reference `stream_len` readable bytes; `out_ui_strings` `500 * 64` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_read_ui_string_stream(
    stream_ptr: *const u8,
    stream_len: usize,
    out_ui_strings: *mut [u8; 64],
) -> usize {
    if stream_ptr.is_null() || out_ui_strings.is_null() {
        return 0;
    }
    let stream = unsafe { slice::from_raw_parts(stream_ptr, stream_len) };
    let out = unsafe { slice::from_raw_parts_mut(out_ui_strings, 500) };
    parse_ui_string_stream(stream, out)
}

/// Parses `EffectString.txt` or `EffectSubString.txt` (`BASE_InitEffectString`).
///
/// # Safety
/// `stream_ptr` must reference `stream_len` readable bytes; `out_table` `max_entries * 24` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_read_effect_string_stream(
    stream_ptr: *const u8,
    stream_len: usize,
    out_table: *mut [u8; 24],
    skip_slot_zero: bool,
    max_entries: usize,
) -> usize {
    if stream_ptr.is_null() || out_table.is_null() || max_entries == 0 {
        return 0;
    }
    let stream = unsafe { slice::from_raw_parts(stream_ptr, stream_len) };
    let out = unsafe { slice::from_raw_parts_mut(out_table, max_entries) };
    parse_effect_strings_stream(stream, skip_slot_zero, out)
}

/// Parses `itemhelp.dat` without `fgets(256)` line-splitting desync (`ReadItemHelpStream`, Bug #17).
///
/// # Safety
/// `stream_ptr` must reference `stream_len` readable bytes; `out_table` `max_index * 1188` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_read_item_help_stream(
    stream_ptr: *const u8,
    stream_len: usize,
    out_table: *mut u8,
    max_index: i32,
) -> i32 {
    if stream_ptr.is_null() || out_table.is_null() || max_index <= 0 {
        return 0;
    }
    let max_u = max_index as usize;
    let stream = unsafe { slice::from_raw_parts(stream_ptr, stream_len) };
    let out = unsafe { slice::from_raw_parts_mut(out_table, max_u * ITEMHELP_ENTRY_BYTES) };
    read_item_help_into_raw(stream, out, max_u) as i32
}

/// Parses `Mixhelp.dat` without `fgets(256)` line-splitting desync (`ReadMixHelpStream`, Bug #17).
///
/// # Safety
/// `stream_ptr` must reference `stream_len` readable bytes; `out_table` `max_index * 1320` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_read_mix_help_stream(
    stream_ptr: *const u8,
    stream_len: usize,
    out_table: *mut u8,
    max_index: i32,
) -> i32 {
    if stream_ptr.is_null() || out_table.is_null() || max_index <= 0 {
        return 0;
    }
    let max_u = max_index as usize;
    let stream = unsafe { slice::from_raw_parts(stream_ptr, stream_len) };
    let out = unsafe { slice::from_raw_parts_mut(out_table, max_u * MIXHELP_ENTRY_BYTES) };
    read_mix_help_into_raw(stream, out, max_u) as i32
}
