//! C ABI FFI entrypoints for `CcMacroState`, `VisualOptionsState`, `OnControl_ChatSelect`,
//! and `OnControl_InputOk` coin bounds (`Wave 6 / Frente 2`).
//!
//! Eliminates **Latent Bugs #8 and #11** (`m_cChatType[32]` overflow and 64-bit `> INT32_MAX`
//! gold truncation) and bridges classic HUD `C.C` controls 1:1 with Dear ImGui `[F5]` Tabs 3 & 4.

use tmclient_ui::cc_macro::{CHAT_BACKDROP_COLORS, CcMacroState, CcUiSync};
use tmclient_ui::chat_router::ChatRouterState;

use crate::ui_widgets_ffi::{read_cstr_bounded, write_cstr_raw};

/// C-compatible Combat Control (`C.C`) state and UI sync packet (`260` bytes).
#[repr(C)]
pub struct TmCcSyncC {
    pub game_auto: i32,
    pub position_mode: i32,
    pub anchor_x: i32,
    pub anchor_y: i32,
    pub hp_threshold: i32,
    pub mount_threshold: i32,
    pub potion_mode: i32,
    pub skill_belt_page: i32,
    pub main_btn_tex: i32,
    pub main_btn_ui_str_idx: i32,
    pub potion_btn_tex: i32,
    pub pos_btn_tex: i32,
    pub sub_buttons_visible: u8,
    pub reset_auto_target: u8,
    pub reset_attack_delay: u8,
    pub has_chat_notice: u8,
    pub percent_label: [u8; 16],
    pub tooltip: [u8; 64],
    pub chat_notice: [u8; 128],
}

fn fill_cc_out(dst: &mut TmCcSyncC, st: &CcMacroState, sync: &CcUiSync) {
    dst.game_auto = st.game_auto;
    dst.position_mode = st.position_mode;
    dst.anchor_x = st.anchor_x;
    dst.anchor_y = st.anchor_y;
    dst.hp_threshold = st.hp_threshold;
    dst.mount_threshold = st.mount_threshold;
    dst.potion_mode = st.potion_mode;
    dst.skill_belt_page = st.skill_belt_page;
    dst.main_btn_tex = sync.main_btn_tex;
    dst.main_btn_ui_str_idx = sync.main_btn_ui_str_idx as i32;
    dst.potion_btn_tex = sync.potion_btn_tex;
    dst.pos_btn_tex = sync.pos_btn_tex;
    dst.sub_buttons_visible = u8::from(sync.sub_buttons_visible);
    dst.reset_auto_target = u8::from(sync.reset_auto_target);
    dst.reset_attack_delay = u8::from(sync.reset_attack_delay);
    dst.percent_label = sync.percent_label;
    dst.tooltip = sync.tooltip;
    if let Some(chat) = sync.chat_notice {
        dst.has_chat_notice = 1;
        dst.chat_notice = chat;
    } else {
        dst.has_chat_notice = 0;
        dst.chat_notice[0] = 0;
    }
}

/// Applies a unified Combat Control (`C.C`) mutation (`op 0..=11`) shared 1:1 between
/// classic HUD `OnControl_CC*` buttons and Dear ImGui `[F5]` Tab 3.
///
/// # Safety
/// `inout_cc` must reference a valid [`TmCcSyncC`]; `msg_a` and `msg_b` may be null or C-strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_cc_mutate(
    op: i32,
    arg: i32,
    has_pos: i32,
    pos_x: i32,
    pos_y: i32,
    notify_chat: i32,
    msg_a: *const u8,
    msg_b: *const u8,
    inout_cc: *mut TmCcSyncC,
) -> i32 {
    if inout_cc.is_null() {
        return 0;
    }
    let cc_c = unsafe { &mut *inout_cc };
    let mut st = CcMacroState {
        game_auto: cc_c.game_auto,
        position_mode: cc_c.position_mode,
        anchor_x: cc_c.anchor_x,
        anchor_y: cc_c.anchor_y,
        hp_threshold: cc_c.hp_threshold,
        mount_threshold: cc_c.mount_threshold,
        potion_mode: cc_c.potion_mode,
        skill_belt_page: cc_c.skill_belt_page,
        panel_visible: false,
    };
    let cur_pos = (has_pos != 0).then_some((pos_x, pos_y));
    let ma = unsafe { read_cstr_bounded(msg_a, 128) }.unwrap_or(b"");
    let mb = unsafe { read_cstr_bounded(msg_b, 128) }.unwrap_or(b"");
    let notify = notify_chat != 0;

    let mut sync = match op {
        1 => st.cycle_game_auto(cur_pos, arg != 0),
        2 => st.set_game_auto(arg, cur_pos, false),
        3 => st.cycle_position_mode(cur_pos.unwrap_or((st.anchor_x, st.anchor_y))),
        4 => st.set_position_mode(arg, cur_pos, notify),
        5 => st.cycle_hp_threshold(ma, mb),
        6 => {
            let mut s = st.set_hp_threshold(arg, ma, mb);
            if !notify {
                s.chat_notice = None;
            }
            s
        }
        7 => st.cycle_mount_threshold(ma, mb),
        8 => {
            let mut s = st.set_mount_threshold(arg, ma, mb);
            if !notify {
                s.chat_notice = None;
            }
            s
        }
        9 => st.cycle_potion_mode(),
        10 => {
            st.potion_mode = arg.clamp(0, 3);
            st.set_position_mode(st.position_mode, None, false)
        }
        11 => {
            st.set_skill_belt_page(arg);
            st.set_position_mode(st.position_mode, None, false)
        }
        _ => st.set_position_mode(st.position_mode, None, false),
    };
    if matches!(op, 1 | 2 | 9) {
        let pos_sync = st.set_position_mode(st.position_mode, None, false);
        sync.tooltip = pos_sync.tooltip;
        sync.pos_btn_tex = pos_sync.pos_btn_tex;
    }
    fill_cc_out(cc_c, &st, &sync);
    1
}

/// Returns the ARGB panel color (`0..=4`) for chat backdrop opacity (`OnControl_ChatListLight`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_ui_chat_backdrop_color(step: i32) -> u32 {
    CHAT_BACKDROP_COLORS[step.rem_euclid(CHAT_BACKDROP_COLORS.len() as i32) as usize]
}

/// Maps an existing `m_pChatBack->m_GCPanel.dwColor` back to its `0..=4` step index for ImGui Tab 4.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_ui_chat_backdrop_step_from_color(color: u32) -> i32 {
    for (idx, &c) in CHAT_BACKDROP_COLORS.iter().enumerate() {
        if c == color {
            return idx as i32;
        }
    }
    0
}

/// Safely formats `m_cChatType[32]` and `m_cChatSelect[32]` for `OnControl_ChatSelect`
/// without overflowing 32-byte `TMFieldScene` buffers (**Bug #8**).
///
/// # Safety
/// `out_chat_type32` and `out_chat_select32` must each point to at least `32` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_eval_chat_select(
    control_id: u32,
    whisper_name_ptr: *const u8,
    msg_389_ptr: *const u8,
    btn_label_ptr: *const u8,
    out_chat_type32: *mut u8,
    out_chat_select32: *mut u8,
) -> i32 {
    if out_chat_type32.is_null() || out_chat_select32.is_null() {
        return 0;
    }
    let mut router = ChatRouterState::default();
    if let Some(w) = unsafe { read_cstr_bounded(whisper_name_ptr, 32) } {
        let n = w.len().min(15);
        router.whisper_name[..n].copy_from_slice(&w[..n]);
    }
    let msg_389 = unsafe { read_cstr_bounded(msg_389_ptr, 128) }.unwrap_or(b"");
    let label = unsafe { read_cstr_bounded(btn_label_ptr, 64) }.unwrap_or(b"");
    router.select_channel(control_id, label, msg_389);
    unsafe {
        write_cstr_raw(out_chat_type32, 32, &router.chat_type);
        write_cstr_raw(out_chat_select32, 32, &router.chat_select);
    }
    1
}

/// Parses and bounds-checks `OnControl_InputOk` numeric / `"all"` inputs, preventing 64-bit
/// values `> INT32_MAX` from truncating into negative 32-bit gold packets (**Bug #11**).
///
/// `out_status`: `0 = ValidNumeric(*out_val)`, `1 = FillAll(*out_val)`, `-1 = Empty`,
/// `-2 = InvalidGold(msg 34)`, `-3 = InvalidSplit(msg 409)`, `-4 = AutoTradeCap(msg 143)`.
///
/// # Safety
/// `input_ptr` must be a valid C-string; `out_val` and `out_status` must be valid `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_ui_validate_coin_input(
    input_ptr: *const u8,
    coin_msg_type: i32,
    inv_coin: i32,
    cargo_coin: i32,
    out_val: *mut i32,
    out_status: *mut i32,
) -> i32 {
    if input_ptr.is_null() || out_val.is_null() || out_status.is_null() {
        return 0;
    }
    let raw = unsafe { read_cstr_bounded(input_ptr, 128) }.unwrap_or(b"");
    if raw == b"all" {
        let fill = match coin_msg_type {
            0 | 1 | 7 => Some(inv_coin),
            2 => Some(cargo_coin),
            _ => None,
        };
        unsafe {
            *out_val = fill.unwrap_or(0);
            *out_status = if fill.is_some() { 1 } else { 2 };
        }
        return 1;
    }
    if raw.is_empty() {
        unsafe { *out_status = -1 };
        return 0;
    }
    let mut non_digit = false;
    let mut acc: i64 = 0;
    for &b in raw {
        if b.is_ascii_digit() {
            acc = acc.saturating_mul(10).saturating_add(i64::from(b - b'0'));
        } else {
            non_digit = true;
            break;
        }
    }
    if coin_msg_type == 12 && non_digit {
        unsafe { *out_status = -3 };
        return 0;
    }
    if !matches!(coin_msg_type, 3 | 6 | 8 | 11 | 12) {
        let over_cap = (coin_msg_type == 0 && acc > i64::from(inv_coin))
            || (coin_msg_type == 2 && acc > i64::from(cargo_coin))
            || acc > i64::from(i32::MAX);
        if non_digit || acc < 0 || over_cap {
            unsafe { *out_status = -2 };
            return 0;
        }
    }
    if coin_msg_type == 4 && acc > 1_999_999_999 {
        unsafe { *out_status = -4 };
        return 0;
    }
    unsafe {
        *out_val = acc.clamp(0, i64::from(i32::MAX)) as i32;
        *out_status = 0;
    }
    1
}
