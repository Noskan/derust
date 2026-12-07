//! C ABI FFI grid occupancy, item visual resolver, volatile rules, and packet encoders (`SGrid*`).

use std::slice;

use tmclient_common::basedef_help::{MIXHELP_ENTRY_BYTES, RawMixHelpView};
use tmclient_common::types::MAX_ITEMLIST;
use tmclient_inventory::cp1252_fmt::MessageTableView;
use tmclient_inventory::grid_bits::{
    GridBitboard64, GridItemType, GridKind, check_pos, check_type, item_grid_dimensions,
};
use tmclient_inventory::item_visual::resolve_grid_item_visual;
use tmclient_inventory::tooltip_special::format_auto_sell_price;
use tmclient_inventory::volatile_rules::{
    check_item_right_click, is_quickslot_eligible, is_shift_splittable, validate_combine_item4_slot,
};
use tmclient_inventory::wire_packets::{
    encode_msg_buy, encode_msg_sell, encode_msg_set_short_skill, encode_msg_swap_item, encode_msg_use_item,
};

use crate::common_item_ffi::read_item;
use crate::table_cache::with_cached_items;

/// C-compatible resolved visual metadata for `SGridControlItem::SGridControlItem`.
#[repr(C)]
pub struct TmGridItemVisualC {
    pub mesh_index: i16,
    pub pad0: i16,
    pub cell_w: i32,
    pub cell_h: i32,
    pub texture_set_index: i32,
    pub texture_index: i32,
    pub legend: i16,
    pub sanc: i16,
    pub label_color: u32,
    pub label_str: [u8; 16],
}

/// Maps `size_index` to `(width, height)` (`g_pItemGridXY` with safe `0..=7` clamp, Bug #8).
///
/// # Safety
/// `out_w` and `out_h` must point to valid mutable `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_grid_item_dimensions(size_idx: i32, out_w: *mut i32, out_h: *mut i32) {
    let (w, h) = item_grid_dimensions(size_idx);
    if !out_w.is_null() {
        unsafe { *out_w = w };
    }
    if !out_h.is_null() {
        unsafe { *out_h = h };
    }
}

/// Evaluates `SGridControl::CheckPos(eType)`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_grid_check_pos(item_type: i32) -> i16 {
    check_pos(GridItemType::from_i32(item_type))
}

/// Evaluates `SGridControl::CheckType(eType, eGridType)`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_grid_check_type(item_type: i32, grid_kind: i32) -> i16 {
    check_type(GridItemType::from_i32(item_type), GridKind::from_i32(grid_kind))
}

fn bitboard_from_filled_i32(rows: i32, cols: i32, filled: &[i32]) -> GridBitboard64 {
    let mut bb = GridBitboard64::new(rows, cols);
    for y in 0..rows.max(0) {
        for x in 0..cols.max(0) {
            let idx = (x as usize) + (cols as usize) * (y as usize);
            if filled.get(idx).copied().unwrap_or(1) != 0 {
                bb.bits |= bb.rect_mask(x, y, 1, 1);
            }
        }
    }
    bb
}

/// Evaluates `SGridControl::CanItAdd` via `u64` bitboard (for `<= 64` cells) or safe bounds-checked scan.
///
/// # Safety
/// `filled_i32` must reference `rows * cols` readable `i32` entries when `rows > 0 && cols > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_grid_can_it_add(
    filled_i32: *const i32,
    rows: i32,
    cols: i32,
    cell_x: i32,
    cell_y: i32,
    cell_w: i32,
    cell_h: i32,
) -> i32 {
    if filled_i32.is_null() || rows <= 0 || cols <= 0 || cell_w <= 0 || cell_h <= 0 {
        return 0;
    }
    if cell_x < 0 || cell_y < 0 || cell_x + cell_w > cols || cell_y + cell_h > rows {
        return 0;
    }
    let cap = (rows as usize).saturating_mul(cols as usize);
    let filled = unsafe { slice::from_raw_parts(filled_i32, cap) };
    if cap <= 64 {
        let bb = bitboard_from_filled_i32(rows, cols, filled);
        return i32::from(bb.can_it_add(cell_x, cell_y, cell_w, cell_h));
    }
    for ny in 0..(cell_h as usize) {
        for nx in 0..(cell_w as usize) {
            if filled[(cell_x as usize + nx) + (cols as usize) * (cell_y as usize + ny)] == 1 {
                return 0;
            }
        }
    }
    1
}

/// Evaluates `SGridControl::CanAddItemInEmpty(w, h)` in `O(cells)` via `u64` bitboard masks.
///
/// # Safety
/// `filled_i32` must reference `rows * cols` readable `i32`s; `out_x` and `out_y` valid `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_grid_can_add_in_empty(
    filled_i32: *const i32,
    rows: i32,
    cols: i32,
    w: i32,
    h: i32,
    out_x: *mut i32,
    out_y: *mut i32,
) {
    let mut rx = -1;
    let mut ry = -1;
    if !filled_i32.is_null() && rows > 0 && cols > 0 && w > 0 && h > 0 && w <= cols && h <= rows {
        let cap = (rows as usize).saturating_mul(cols as usize);
        let filled = unsafe { slice::from_raw_parts(filled_i32, cap) };
        if cap <= 64 {
            let bb = bitboard_from_filled_i32(rows, cols, filled);
            if let Some((sx, sy)) = bb.find_empty_slot(w, h) {
                rx = sx;
                ry = sy;
            }
        } else {
            'outer: for nx in 0..=(cols - w) {
                for ny in 0..=(rows - h) {
                    if unsafe { tmclient_grid_can_it_add(filled_i32, rows, cols, nx, ny, w, h) } == 1 {
                        rx = nx;
                        ry = ny;
                        break 'outer;
                    }
                }
            }
        }
    }
    if !out_x.is_null() {
        unsafe { *out_x = rx };
    }
    if !out_y.is_null() {
        unsafe { *out_y = ry };
    }
}

/// Resolves `SGridControlItem` visual metadata safely (fixing Bug #9 OOB `6500..11600` reads).
///
/// # Safety
/// Pointer arguments must reference valid game tables (`g_pItemList`, `g_itemicon`, `g_pItemMixHelp`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_resolve_grid_item_visual(
    item_ptr: *const u8,
    item_list_bytes: *const u8,
    item_icons_i32: *const i32,
    mix_help_bytes: *const u8,
    mix_help_entries: usize,
    out_vis: *mut TmGridItemVisualC,
) -> i32 {
    if item_ptr.is_null() || item_list_bytes.is_null() || item_icons_i32.is_null() || out_vis.is_null() {
        return 0;
    }
    let item = unsafe { read_item(item_ptr) };
    let icons = unsafe { slice::from_raw_parts(item_icons_i32, MAX_ITEMLIST) };
    let mh_slice = if mix_help_bytes.is_null() || mix_help_entries == 0 {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(mix_help_bytes, mix_help_entries * MIXHELP_ENTRY_BYTES) }
    };
    let v = unsafe {
        with_cached_items(item_list_bytes, |items, _soa| {
            resolve_grid_item_visual(&item, items, icons, RawMixHelpView::new(mh_slice))
        })
    };
    let dst = unsafe { &mut *out_vis };
    dst.mesh_index = v.mesh_index;
    dst.pad0 = 0;
    dst.cell_w = v.cell_w;
    dst.cell_h = v.cell_h;
    dst.texture_set_index = v.texture_set_index;
    dst.texture_index = v.texture_index;
    dst.legend = v.legend;
    dst.sanc = v.sanc;
    dst.label_color = v.label_color;
    dst.label_str = v.label_bytes;
    1
}

/// Formats `SGridControl::AutoSellShowPrice` into `out_price128`.
///
/// # Safety
/// `messages_256k` must reference `256,000` bytes and `out_price128` at least `128` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_auto_sell_show_price(
    grid_kind: i32,
    trade_money: i32,
    messages_256k: *const u8,
    out_price128: *mut u8,
) -> i8 {
    if messages_256k.is_null() || out_price128.is_null() {
        return 0;
    }
    let msgs = MessageTableView::new(unsafe { slice::from_raw_parts(messages_256k, 256_000) });
    if let Some(txt) = format_auto_sell_price(GridKind::from_i32(grid_kind), trade_money, &msgs) {
        let dst = unsafe { slice::from_raw_parts_mut(out_price128, 128) };
        let b = txt.as_bytes();
        let n = b.len().min(127);
        dst[..n].copy_from_slice(&b[..n]);
        dst[n] = 0;
        1
    } else {
        0
    }
}

/// Evaluates `SGridControl::Check_ItemRightClick`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_check_item_right_click(volatile_type: i32, item_sindex: i16) -> i32 {
    check_item_right_click(volatile_type, item_sindex)
}

/// Checks `GRID_QUICKSLOAT1..5` placement eligibility.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_is_quickslot_eligible(item_index: i16, size_ability_33: i32) -> i32 {
    i32::from(is_quickslot_eligible(item_index, size_ability_33))
}

/// Checks Shift+Left-Click stack split eligibility.
///
/// # Safety
/// `item_ptr` must reference 8 readable `STRUCT_ITEM` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_is_shift_splittable(item_ptr: *const u8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    i32::from(is_shift_splittable(&unsafe { read_item(item_ptr) }))
}

/// Validates `CombineItem4` slot `0..3` (fixing Bug #6 `FindControl(6436)`), returning `0` on OK or `>0` message ID.
///
/// # Safety
/// `candidate_ptr` (`8` bytes), `existing3_ptr` (`24` bytes), and `item_list_bytes` (`6500*140` bytes) valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_validate_combine_item4_slot(
    slot_idx: usize,
    candidate_ptr: *const u8,
    existing3_ptr: *const u8,
    item_list_bytes: *const u8,
) -> i32 {
    if candidate_ptr.is_null() || item_list_bytes.is_null() {
        return 192;
    }
    let cand = unsafe { read_item(candidate_ptr) };
    let slot0 = (!existing3_ptr.is_null()).then(|| unsafe { read_item(existing3_ptr) });
    let res = unsafe {
        with_cached_items(item_list_bytes, |items, _soa| {
            validate_combine_item4_slot(slot_idx, &cand, slot0.as_ref(), items)
        })
    };
    match res {
        Ok(()) => 0,
        Err(msg_id) => msg_id as i32,
    }
}

/// Encodes outgoing `MSG_Buy` (`1`), `MSG_Sell` (`2`), `MSG_SwapItem` (`3`), `MSG_UseItem` (`4`), or `MSG_SetShortSkill` (`5`).
///
/// # Safety
/// `out_buf` must reference at least `36` mutable bytes; `extra_bytes` valid when required by `kind`.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_encode_inventory_packet(
    kind: i32,
    sender_id: u16,
    a: i32,
    b: i32,
    c: i32,
    d: i32,
    target_id: u32,
    extra_bytes: *const u8,
    out_buf: *mut u8,
) -> i32 {
    if out_buf.is_null() {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_buf, 36) };
    match kind {
        1 => {
            let p = encode_msg_buy(sender_id, target_id as u16, a as i16, b as i16, c);
            dst[..24].copy_from_slice(&p);
            24
        }
        2 => {
            let p = encode_msg_sell(sender_id, target_id as u16, a as i16, b as i16);
            dst[..20].copy_from_slice(&p);
            20
        }
        3 => {
            let p = encode_msg_swap_item(sender_id, a as i8, b as i8, c as i8, d as i8, target_id as u16);
            dst[..20].copy_from_slice(&p);
            20
        }
        4 => {
            let gx = (target_id & 0xFFFF) as u16;
            let gy = ((target_id >> 16) & 0xFFFF) as u16;
            let item_id = if extra_bytes.is_null() {
                0
            } else {
                u16::from_le_bytes(unsafe { *extra_bytes.cast::<[u8; 2]>() })
            };
            let p = encode_msg_use_item(sender_id, a, b, c, d, gx, gy, item_id);
            dst[..36].copy_from_slice(&p);
            36
        }
        5 if !extra_bytes.is_null() => {
            let mut sk = [0i8; 20];
            let raw = unsafe { slice::from_raw_parts(extra_bytes, 20) };
            for (o, &x) in sk.iter_mut().zip(raw.iter()) {
                *o = x as i8;
            }
            let p = encode_msg_set_short_skill(sender_id, a as u8, &sk);
            dst[..32].copy_from_slice(&p);
            32
        }
        _ => 0,
    }
}
