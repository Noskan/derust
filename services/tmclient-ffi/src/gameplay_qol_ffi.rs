//! C ABI FFI exports connecting `QolHub` (`client/src/ui/QolHub.cpp`)
//! to `#![forbid(unsafe_code)]` `tmclient_gameplay`.
//!
//! # Safety Contract
//! Non-null pointers passed from C++ must reference valid `TmQolEngine` handles and
//! writable output buffers of the capacities declared in `tmclient_gameplay_ffi.h`.

#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::ffi::CStr;
use std::os::raw::c_char;
use std::slice;

use tmclient_gameplay::qol_catalog::{
    DESTINATIONS, LOOT_CAT_ALL, LOOT_GRADE_ALL, LOOT_HELP, LOOT_QUALITY_ALL, QolCatalogSoA,
};
use tmclient_gameplay::qol_engine::{PlayerSnapshot, QolEngine};
use tmclient_gameplay::qol_format::{
    write_grade_summary, write_hud_tooltip, write_quality_summary, write_uint_with_dots,
};
use tmclient_gameplay::qol_packets::{MSG_QOL_LOOT_FILTER_BYTES, MSG_QOL_TELEPORT_BYTES, decode_loot_filter_packet};

/// Opaque Rust state backing each `QolHub` instance.
pub struct TmQolEngine {
    engine: QolEngine,
    soa: QolCatalogSoA,
}

/// C-compatible destination view populated into caller stack buffers.
#[repr(C)]
pub struct TmQolDestMeta {
    pub id: u16,
    pub category: i32,
    pub x: i32,
    pub y: i32,
    pub min_level: i32,
    pub dynamic_kingdom: u8,
    pub name: [u8; 40],
    pub badge: [u8; 16],
    pub desc_joined: [u8; 160],
}

#[inline]
unsafe fn write_cstr_buf(src: &[u8], dst: *mut u8, cap: usize) {
    if dst.is_null() || cap == 0 {
        return;
    }
    let out = unsafe { slice::from_raw_parts_mut(dst, cap) };
    let n = src.len().min(cap - 1);
    out[..n].copy_from_slice(&src[..n]);
    out[n] = 0;
}

#[inline]
fn fill_fixed<const N: usize>(src: &str, dst: &mut [u8; N]) {
    dst.fill(0);
    let b = src.as_bytes();
    let n = b.len().min(N - 1);
    dst[..n].copy_from_slice(&b[..n]);
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_qol_create() -> *mut TmQolEngine {
    Box::into_raw(Box::new(TmQolEngine {
        engine: QolEngine::new(),
        soa: QolCatalogSoA::new(),
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_destroy(q: *mut TmQolEngine) {
    if !q.is_null() {
        drop(unsafe { Box::from_raw(q) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_reset(q: *mut TmQolEngine) {
    if !q.is_null() {
        unsafe { (*q).engine.reset() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_init(q: *mut TmQolEngine, cfg_bytes: *const u8, cfg_len: usize) {
    if q.is_null() {
        return;
    }
    let e = unsafe { &mut (*q).engine };
    if cfg_bytes.is_null() {
        e.init_with_config(None);
    } else {
        let raw = unsafe { slice::from_raw_parts(cfg_bytes, cfg_len) };
        let txt = String::from_utf8_lossy(raw);
        e.init_with_config(Some(&txt));
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_is_initialized(q: *const TmQolEngine) -> i32 {
    if q.is_null() {
        0
    } else {
        i32::from(unsafe { (*q).engine.initialized })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_set_visible(q: *mut TmQolEngine, visible: i32) {
    if !q.is_null() {
        unsafe { (*q).engine.visible = visible != 0 };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_toggle(q: *mut TmQolEngine) {
    if !q.is_null() {
        let e = unsafe { &mut (*q).engine };
        e.visible = !e.visible;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_is_visible(q: *const TmQolEngine) -> i32 {
    if q.is_null() {
        0
    } else {
        i32::from(unsafe { (*q).engine.visible })
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_update_periodic(
    q: *mut TmQolEngine,
    char_id: u32,
    in_field_with_human: i32,
    out_pkt28: *mut u8,
) -> i32 {
    if q.is_null() || out_pkt28.is_null() {
        return 0;
    }
    if let Some(pkt) = unsafe { (*q).engine.update_periodic(char_id, in_field_with_human != 0) } {
        unsafe { *out_pkt28.cast::<[u8; MSG_QOL_LOOT_FILTER_BYTES]>() = pkt };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_on_packet_loot_filter(q: *mut TmQolEngine, pkt28: *const u8) {
    if q.is_null() || pkt28.is_null() {
        return;
    }
    let raw = unsafe { slice::from_raw_parts(pkt28, MSG_QOL_LOOT_FILTER_BYTES) };
    if let Some(decoded) = decode_loot_filter_packet(raw) {
        unsafe { (*q).engine.on_packet_loot_filter(&decoded) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_player_info(
    raw_level: i32,
    hp: i32,
    equip0_index: i16,
    out_display_level: *mut i32,
    out_is_evolved: *mut i32,
) {
    let p = PlayerSnapshot {
        char_id: 0,
        hp,
        raw_level,
        equip0_index,
    };
    if !out_display_level.is_null() {
        unsafe { *out_display_level = p.display_level() };
    }
    if !out_is_evolved.is_null() {
        unsafe { *out_is_evolved = i32::from(p.is_evolved()) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_format_hud(
    q: *const TmQolEngine,
    out_loot_enabled: *mut i32,
    out_tooltip: *mut u8,
    tooltip_cap: usize,
) {
    if q.is_null() {
        return;
    }
    let e = unsafe { &(*q).engine };
    if !out_loot_enabled.is_null() {
        unsafe { *out_loot_enabled = i32::from(e.loot_enabled) };
    }
    let mut buf = [0u8; 128];
    let slice = write_hud_tooltip(e.loot_enabled, e.loot_sold_count, e.loot_gold_earned, &mut buf);
    unsafe { write_cstr_buf(slice, out_tooltip, tooltip_cap) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_get_category_filter(q: *const TmQolEngine) -> i32 {
    if q.is_null() {
        0
    } else {
        unsafe { (*q).engine.category_filter }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_set_tp_filter(q: *mut TmQolEngine, cat_filter: i32, search_cstr: *const c_char) {
    if q.is_null() {
        return;
    }
    let e = unsafe { &mut (*q).engine };
    e.category_filter = cat_filter;
    if search_cstr.is_null() {
        e.set_search("");
    } else {
        let s = unsafe { CStr::from_ptr(search_cstr) }.to_string_lossy();
        e.set_search(&s);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_filter_destinations(
    q: *mut TmQolEngine,
    out_indices28: *mut u8,
    out_selected_id: *mut u16,
) -> usize {
    if q.is_null() || out_indices28.is_null() {
        return 0;
    }
    let handle = unsafe { &*q };
    let cat_filter = handle.engine.category_filter;
    let query = handle.engine.search_query.as_bytes();
    let mut qlow = [0u8; 64];
    let qlen = query.len().min(64);
    for (i, &b) in query[..qlen].iter().enumerate() {
        qlow[i] = b.to_ascii_lowercase();
    }
    let qmask = tmclient_gameplay::qol_format::ascii_bloom_mask(&qlow[..qlen]);

    let dst = unsafe { slice::from_raw_parts_mut(out_indices28, 28) };
    let mut n = 0usize;
    for (idx, d) in DESTINATIONS.iter().enumerate() {
        if cat_filter >= 0 && (d.category as i32) != cat_filter {
            continue;
        }
        if !handle.soa.matches_prepared(idx, &qlow[..qlen], qmask) {
            continue;
        }
        dst[n] = idx as u8;
        n += 1;
    }
    if !out_selected_id.is_null() {
        unsafe { *out_selected_id = handle.engine.selected_dest_id };
    }
    n
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_set_selected_dest(q: *mut TmQolEngine, dest_id: u16) {
    if !q.is_null() {
        unsafe { (*q).engine.selected_dest_id = dest_id };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_get_selected_dest(q: *const TmQolEngine) -> u16 {
    if q.is_null() {
        1
    } else {
        unsafe { (*q).engine.selected_dest_id }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_get_dest_by_index(idx: usize, out_meta: *mut TmQolDestMeta) -> i32 {
    if out_meta.is_null() || idx >= DESTINATIONS.len() {
        return 0;
    }
    let d = &DESTINATIONS[idx];
    let mut meta = TmQolDestMeta {
        id: d.id,
        category: d.category as i32,
        x: d.x,
        y: d.y,
        min_level: d.min_level,
        dynamic_kingdom: u8::from(d.dynamic_kingdom),
        name: [0; 40],
        badge: [0; 16],
        desc_joined: [0; 160],
    };
    fill_fixed(d.name, &mut meta.name);
    fill_fixed(d.badge, &mut meta.badge);
    let joined = format!("{} {} {}", d.desc_line1, d.desc_line2, d.desc_line3);
    fill_fixed(&joined, &mut meta.desc_joined);
    unsafe { *out_meta = meta };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_get_dest_by_id(
    q: *const TmQolEngine,
    id: u16,
    out_meta: *mut TmQolDestMeta,
) -> i32 {
    if q.is_null() || out_meta.is_null() {
        return 0;
    }
    let soa = unsafe { &(*q).soa };
    let Some(&idx) = soa.id_to_index.get(id as usize) else {
        return 0;
    };
    if idx == 0xFF {
        return 0;
    }
    unsafe { tmclient_qol_get_dest_by_index(idx as usize, out_meta) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_eval_teleport(
    q: *const TmQolEngine,
    dest_id: u16,
    char_id: u32,
    hp: i32,
    raw_level: i32,
    equip0_index: i16,
    server_time: u32,
    out_reason: *mut u8,
    reason_cap: usize,
    out_cooldown_permille: *mut i32,
) -> i32 {
    if q.is_null() {
        return 0;
    }
    let handle = unsafe { &*q };
    let dest = handle.soa.destination_by_id(dest_id);
    let player = PlayerSnapshot {
        char_id,
        hp,
        raw_level,
        equip0_index,
    };
    let mut buf = [0u8; 48];
    let (allowed, reason_b, permille) = handle.engine.can_teleport_to_buf(dest, &player, server_time, &mut buf);
    unsafe { write_cstr_buf(reason_b, out_reason, reason_cap) };
    if !out_cooldown_permille.is_null() {
        unsafe { *out_cooldown_permille = permille };
    }
    i32::from(allowed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_try_teleport(
    q: *mut TmQolEngine,
    dest_id: u16,
    char_id: u32,
    hp: i32,
    raw_level: i32,
    equip0_index: i16,
    server_time: u32,
    out_pkt16: *mut u8,
) -> i32 {
    if q.is_null() || out_pkt16.is_null() {
        return 0;
    }
    let handle = unsafe { &mut *q };
    let player = PlayerSnapshot {
        char_id,
        hp,
        raw_level,
        equip0_index,
    };
    if let Some(pkt) = handle
        .engine
        .try_teleport_id(dest_id, &player, server_time, Some(&handle.soa))
    {
        unsafe { *out_pkt16.cast::<[u8; MSG_QOL_TELEPORT_BYTES]>() = pkt };
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_get_loot_view(
    q: *const TmQolEngine,
    out_enabled: *mut i32,
    out_cat_mask: *mut u16,
    out_grade_mask: *mut u8,
    out_qual_mask: *mut u8,
    out_sold: *mut u32,
    out_gold: *mut u32,
    out_focus_idx: *mut i32,
    out_grade_sum48: *mut u8,
    out_qual_sum64: *mut u8,
    out_sold_dots32: *mut u8,
    out_gold_dots32: *mut u8,
    out_help_title64: *mut u8,
    out_help_desc256: *mut u8,
) {
    if q.is_null() {
        return;
    }
    let e = unsafe { &(*q).engine };
    if !out_enabled.is_null() {
        unsafe { *out_enabled = i32::from(e.loot_enabled) };
    }
    if !out_cat_mask.is_null() {
        unsafe { *out_cat_mask = e.loot_category_mask };
    }
    if !out_grade_mask.is_null() {
        unsafe { *out_grade_mask = e.loot_grade_mask };
    }
    if !out_qual_mask.is_null() {
        unsafe { *out_qual_mask = e.loot_quality_mask };
    }
    if !out_sold.is_null() {
        unsafe { *out_sold = e.loot_sold_count };
    }
    if !out_gold.is_null() {
        unsafe { *out_gold = e.loot_gold_earned };
    }
    let hidx = if e.loot_focus_idx < LOOT_HELP.len() {
        e.loot_focus_idx
    } else {
        0
    };
    if !out_focus_idx.is_null() {
        unsafe { *out_focus_idx = hidx as i32 };
    }

    let mut gr_buf = [0u8; 32];
    let mut qu_buf = [0u8; 48];
    let mut s_buf = [0u8; 16];
    let mut g_buf = [0u8; 16];
    unsafe {
        write_cstr_buf(write_grade_summary(e.loot_grade_mask, &mut gr_buf), out_grade_sum48, 48);
        write_cstr_buf(
            write_quality_summary(e.loot_quality_mask, &mut qu_buf),
            out_qual_sum64,
            64,
        );
        write_cstr_buf(
            write_uint_with_dots(e.loot_sold_count, &mut s_buf).as_bytes(),
            out_sold_dots32,
            32,
        );
        write_cstr_buf(
            write_uint_with_dots(e.loot_gold_earned, &mut g_buf).as_bytes(),
            out_gold_dots32,
            32,
        );
        write_cstr_buf(LOOT_HELP[hidx].title.as_bytes(), out_help_title64, 64);
        write_cstr_buf(LOOT_HELP[hidx].desc.as_bytes(), out_help_desc256, 256);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_set_loot_focus(q: *mut TmQolEngine, focus_idx: i32) {
    if !q.is_null() && focus_idx >= 0 && (focus_idx as usize) < LOOT_HELP.len() {
        unsafe { (*q).engine.loot_focus_idx = focus_idx as usize };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_qol_mutate_loot(
    q: *mut TmQolEngine,
    kind: i32,
    arg: i32,
    keep: i32,
    help_idx: i32,
    char_id: u32,
    out_cfg128: *mut u8,
    out_cfg_len: *mut usize,
    out_pkt28: *mut u8,
    out_has_pkt: *mut i32,
) -> i32 {
    if q.is_null() {
        return 0;
    }
    let e = unsafe { &mut (*q).engine };
    if !out_cfg_len.is_null() {
        unsafe { *out_cfg_len = 0 };
    }
    if !out_has_pkt.is_null() {
        unsafe { *out_has_pkt = 0 };
    }

    let mut write_cfg = true;
    let mut flags = 0u8;
    match kind {
        0 => {
            e.loot_enabled = keep != 0;
            e.loot_focus_idx = 0;
            e.loot_has_local_config = true;
        }
        1 => {
            if !e.apply_loot_preset(arg) {
                return 0;
            }
        }
        2 => {
            let bit = (arg as u16) & LOOT_CAT_ALL;
            e.loot_category_mask = if keep != 0 {
                (e.loot_category_mask | bit) & LOOT_CAT_ALL
            } else {
                (e.loot_category_mask & !bit) & LOOT_CAT_ALL
            };
            if help_idx >= 0 && (help_idx as usize) < LOOT_HELP.len() {
                e.loot_focus_idx = help_idx as usize;
            }
            e.loot_has_local_config = true;
        }
        3 => {
            let bit = (1u8.checked_shl(arg as u32).unwrap_or(0)) & LOOT_GRADE_ALL;
            e.loot_grade_mask = if keep != 0 {
                (e.loot_grade_mask | bit) & LOOT_GRADE_ALL
            } else {
                (e.loot_grade_mask & !bit) & LOOT_GRADE_ALL
            };
            e.loot_focus_idx = 8;
            e.loot_has_local_config = true;
        }
        4 => {
            let bit = (1u8.checked_shl(arg as u32).unwrap_or(0)) & LOOT_QUALITY_ALL;
            e.loot_quality_mask = if keep != 0 {
                (e.loot_quality_mask | bit) & LOOT_QUALITY_ALL
            } else {
                (e.loot_quality_mask & !bit) & LOOT_QUALITY_ALL
            };
            e.loot_focus_idx = 9;
            e.loot_has_local_config = true;
        }
        5 => {
            e.loot_sold_count = 0;
            e.loot_gold_earned = 0;
            write_cfg = false;
            flags = 1;
        }
        _ => return 0,
    }

    if write_cfg && !out_cfg128.is_null() && !out_cfg_len.is_null() {
        let cfg = e.serialize_config_str();
        let cb = cfg.as_bytes();
        let n = cb.len().min(127);
        unsafe {
            write_cstr_buf(cb, out_cfg128, 128);
            *out_cfg_len = n;
        }
    }

    if !out_pkt28.is_null()
        && !out_has_pkt.is_null()
        && let Some(pkt) = e.build_loot_sync_packet(char_id, flags)
    {
        unsafe {
            *out_pkt28.cast::<[u8; MSG_QOL_LOOT_FILTER_BYTES]>() = pkt;
            *out_has_pkt = 1;
        }
    }
    1
}
