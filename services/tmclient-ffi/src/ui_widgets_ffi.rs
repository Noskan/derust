//! C ABI FFI entrypoints for `SText::SetText`, `SText::SetTextColor`, and `SListBox`
//! ring-buffer / scrollbar state transitions (`Wave 6 / Frente 2`).
//!
//! Eliminates **Latent Bugs #1 & #3** (in-place caller buffer mutation / `szText[11]` stack
//! overflow, 32-bit `atoi()` EXP truncation, dangling `SListBox` tail pointer, and null
//! `m_pScrollBar` dereference).

use std::slice;

use tmclient_ui::text_format::{CommaMode, STextState, compute_bright_text_color, copy_cstr, cstr_slice};

/// Bounded C-string reader stopping at `max_scan` bytes without mutating `ptr`.
///
/// # Safety
/// When non-null, `ptr` must point to a NUL-terminated C string within `max_scan` readable bytes.
#[inline]
pub(crate) unsafe fn read_cstr_bounded<'a>(ptr: *const u8, max_scan: usize) -> Option<&'a [u8]> {
    if ptr.is_null() {
        return None;
    }
    let mut len = 0_usize;
    while len < max_scan {
        if unsafe { *ptr.add(len) } == 0 {
            break;
        }
        len += 1;
    }
    Some(unsafe { slice::from_raw_parts(ptr, len) })
}

/// C-compatible output of [`tmclient_ui_stext_format`] (`1052` bytes).
#[repr(C)]
pub struct TmSTextResultC {
    pub changed: i32,
    pub split_active: i32,
    pub check_zero_flag: i32,
    pub seg_colors: [u32; 4],
    pub primary: [u8; 256],
    pub seg2: [u8; 256],
    pub seg3: [u8; 256],
    pub seg4: [u8; 256],
}

/// Formats `raw_ptr` according to `SText` rules (`comma_mode`, `check_zero`) without mutating
/// `raw_ptr` in place or truncating 64-bit numbers.
///
/// # Safety
/// `out_res` must reference a valid [`TmSTextResultC`]; `raw_ptr` and `cur_primary_ptr` may be
/// null or point to NUL-terminated C strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_stext_format(
    raw_ptr: *const u8,
    comma_mode: i8,
    check_zero: i32,
    cur_primary_ptr: *const u8,
    out_res: *mut TmSTextResultC,
) -> i32 {
    if out_res.is_null() {
        return 0;
    }
    let out = unsafe { &mut *out_res };
    let mut st = STextState {
        comma_mode: CommaMode::from_raw(comma_mode),
        ..STextState::default()
    };
    let mut prev_primary = [0_u8; 256];
    let had_cur = if let Some(cur) = unsafe { read_cstr_bounded(cur_primary_ptr, 256) } {
        copy_cstr(&mut st.primary, cur);
        copy_cstr(&mut prev_primary, cur);
        true
    } else {
        false
    };
    let raw_opt = unsafe { read_cstr_bounded(raw_ptr, 512) };
    st.set_text(raw_opt, check_zero);
    let no_op = had_cur
        && st.comma_mode == CommaMode::None
        && raw_opt.is_some_and(|r| !r.is_empty() && r != b" " && !r.contains(&b'_'))
        && cstr_slice(&st.primary) == cstr_slice(&prev_primary);

    out.changed = i32::from(!no_op);
    out.split_active = i32::from(st.comma_mode == CommaMode::Segmented4);
    out.check_zero_flag = st.check_zero;
    out.seg_colors = st.font_colors;
    out.primary = st.primary;
    out.seg2 = st.seg2;
    out.seg3 = st.seg3;
    out.seg4 = st.seg4;
    out.changed
}

/// Computes brightness-adjusted ARGB font color matching `SText::SetTextColor`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_ui_bright_text_color(color: u32, bright: i32) -> u32 {
    compute_bright_text_color(color, bright)
}

/// C-compatible plan for `SListBox::AddItem` (`32` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmListBoxAddPlanC {
    pub evict_head: i32,
    pub new_num_item: i32,
    pub new_start_idx: i32,
    pub update_scroll_max: i32,
    pub scroll_max: i32,
    pub update_scroll_pos: i32,
    pub scroll_pos: i32,
    pub stamp_time: i32,
}

/// Computes ring-buffer eviction, start-index clamping, and scrollbar synchronization for
/// `SListBox::AddItem`.
///
/// # Safety
/// `out_plan` must reference a valid [`TmListBoxAddPlanC`].
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_listbox_plan_add(
    num_item: i32,
    max_count: i32,
    visible_count: i32,
    start_idx: i32,
    editable: i32,
    has_scrollbar: i32,
    set_time_nonzero: i32,
    out_plan: *mut TmListBoxAddPlanC,
) -> i32 {
    if out_plan.is_null() {
        return 0;
    }
    let ed = editable.clamp(0, 1);
    let cap = (max_count - ed).clamp(1, 1000);
    let cur = num_item.clamp(0, 1000);
    let vis = visible_count.max(0);
    let at_bottom = (cur <= vis) || (start_idx >= ed + cur - vis);
    let mut plan = TmListBoxAddPlanC {
        new_start_idx: start_idx.max(0),
        stamp_time: i32::from(set_time_nonzero != 0),
        ..TmListBoxAddPlanC::default()
    };

    if cur >= cap {
        plan.evict_head = 1;
        plan.new_num_item = cur.max(1);
        if has_scrollbar != 0 {
            if at_bottom && plan.new_num_item >= vis {
                let bottom = (ed + plan.new_num_item - vis).max(0);
                let max_start = (ed + plan.new_num_item - vis).max(0);
                plan.new_start_idx = bottom.clamp(0, max_start);
                plan.update_scroll_max = 1;
                plan.scroll_max = plan.new_num_item;
                plan.update_scroll_pos = 1;
                plan.scroll_pos = bottom;
            } else if !at_bottom && plan.new_start_idx > 0 {
                plan.new_start_idx -= 1;
                plan.update_scroll_pos = 1;
                plan.scroll_pos = plan.new_start_idx;
            }
        }
    } else {
        plan.evict_head = 0;
        plan.new_num_item = cur + 1;
        if has_scrollbar != 0 {
            plan.update_scroll_max = 1;
            plan.scroll_max = plan.new_num_item;
            if at_bottom && plan.new_num_item >= vis {
                let bottom = (ed + plan.new_num_item - vis).max(0);
                let max_start = (ed + plan.new_num_item - vis).max(0);
                plan.new_start_idx = bottom.clamp(0, max_start);
                plan.update_scroll_pos = 1;
                plan.scroll_pos = bottom;
            }
        }
    }
    unsafe { *out_plan = plan };
    1
}

/// Validates a deletion index for `SListBox::DeleteItem`, returning `1` when valid and writing
/// `*out_new_num = num_item - 1`.
///
/// # Safety
/// `out_new_num` must reference a valid `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_listbox_plan_delete(num_item: i32, target_idx: i32, out_new_num: *mut i32) -> i32 {
    if out_new_num.is_null() || target_idx < 0 || target_idx >= num_item || num_item > 1000 {
        return 0;
    }
    unsafe { *out_new_num = num_item - 1 };
    1
}

/// Helper copying a Safe Rust `&[u8]` C-string into a raw `dst[0..cap]` buffer with guaranteed NUL.
///
/// # Safety
/// `dst` must point to `cap` writable bytes (`cap >= 1`).
#[inline]
pub(crate) unsafe fn write_cstr_raw(dst: *mut u8, cap: usize, src: &[u8]) {
    if dst.is_null() || cap == 0 {
        return;
    }
    let slice = unsafe { slice::from_raw_parts_mut(dst, cap) };
    copy_cstr(slice, cstr_slice(src));
}
