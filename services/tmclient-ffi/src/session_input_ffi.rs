//! Static C ABI FFI boundary for Wave 11 (`Frente 1`) field panels, input, 3D camera,
//! hotkeys, `ESC` cascade, and `CMission` / combine guards (`TMFieldScene_Panels.cpp`,
//! `TMFieldScene_Input.cpp`, `EventTranslator.cpp`, `NewApp.cpp`, and `Mission.cpp`).

use core::slice;

use tmclient_gameplay::mission_combine::{
    MISSION_NEED_SLOTS, MSG_MISSION_BYTES, MissionCombineRequest, MissionResourceInit, MissionVolumeSlot,
    decode_mission_items, init_mission_resource, reset_mission_packet_bytes, validate_ailyn_combine,
    validate_and_encode_mission, validate_tiny_combine4,
};
use tmclient_scene::select_char_fsm::{validate_char_slot_index, validate_character_name};
use tmclient_ui::field_input_router::{
    FieldTransitionTimers, is_transition_input_locked, next_chat_list_metrics, resolve_numpad_emote_motion,
    resolve_short_skill_index,
};
use tmclient_ui::key_tracker::{
    CameraStepInput, CameraStepOutput, KEY_STATE_LEN, MouseSampleInput, MouseSampleOutput, apply_key_transition,
    normalize_mouse_sample, resolve_ctrl_keydown_accel, step_camera_orbit_and_zoom,
};
use tmclient_ui::panel_coordinator::{
    PanelTransitionOutcome, StationPanelKind, eval_esc_cascade, eval_set_commerce_panel, eval_set_station_panel,
    eval_toggle_inventory,
};

/// Evaluates `SetVisibleInventory()` safely with null-presence mask (`*out` populated).
///
/// # Safety
/// `out` must be a valid non-null `PanelTransitionOutcome` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_toggle_inventory(
    visible_mask: u32,
    present_mask: u32,
    out: *mut PanelTransitionOutcome,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    unsafe { *out = eval_toggle_inventory(visible_mask, present_mask) };
    1
}

/// Evaluates station/commerce panel transitions (`kind 0..=4` station, `10..=13` shop/cargo/trade/gamble).
///
/// # Safety
/// `out` must be a valid non-null `PanelTransitionOutcome` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_eval_panel_transition(
    visible_mask: u32,
    present_mask: u32,
    kind: u8,
    show: i32,
    extra_guard: i32,
    out: *mut PanelTransitionOutcome,
) -> i32 {
    if out.is_null() {
        return 0;
    }
    let s = show != 0;
    let g = extra_guard != 0;
    let res = match kind {
        0 => eval_set_station_panel(visible_mask, present_mask, StationPanelKind::AilynMix, s),
        1 => eval_set_station_panel(visible_mask, present_mask, StationPanelKind::TinyCombine4, s),
        2 => eval_set_station_panel(visible_mask, present_mask, StationPanelKind::HellGateStore, s),
        3 => eval_set_station_panel(visible_mask, present_mask, StationPanelKind::MrItemMix, s),
        4 => eval_set_station_panel(visible_mask, present_mask, StationPanelKind::MissionCombine, s),
        10 => eval_set_commerce_panel(visible_mask, present_mask, 1 << 4, s, g),
        11 => eval_set_commerce_panel(visible_mask, present_mask, 1 << 5, s, g),
        12 => eval_set_commerce_panel(visible_mask, present_mask, 1 << 7, s, g),
        13 => eval_set_commerce_panel(visible_mask, present_mask, 1 << 12, s, g),
        _ => return 0,
    };
    unsafe { *out = res };
    1
}

/// Computes `CMission::TakeItResource` layout and initializes an `88`-byte `MSG_Mission` buffer.
///
/// # Safety
/// `out_init` must be non-null and `out_pkt_88` must reference `pkt_cap >= 88` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_init_mission_resource(
    char_id: u16,
    width_ratio: f32,
    height_ratio: f32,
    opcode: u16,
    out_init: *mut MissionResourceInit,
    out_pkt_88: *mut u8,
    pkt_cap: usize,
) -> i32 {
    if out_init.is_null() || out_pkt_88.is_null() || pkt_cap < MSG_MISSION_BYTES {
        return 0;
    }
    unsafe { *out_init = init_mission_resource(char_id, width_ratio, height_ratio) };
    let mut pkt = [0_u8; MSG_MISSION_BYTES];
    reset_mission_packet_bytes(char_id, opcode, &mut pkt);
    unsafe { slice::from_raw_parts_mut(out_pkt_88, MSG_MISSION_BYTES) }.copy_from_slice(&pkt);
    1
}

/// Validates Ailyn (`mode >= 0`) or Tiny (`mode == -1`) combine (`1` = send, `0` = no-op, `-1` = error in `*out_err`).
///
/// # Safety
/// `item_indices_8` (`8` `i16`s), `carry_pos_8` (`8` `i8`s), and `out_err` must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_validate_combine_slots(
    combine_mode_or_tiny: i32,
    item_indices_8: *const i16,
    carry_pos_8: *const i8,
    out_err: *mut u16,
) -> i32 {
    if item_indices_8.is_null() || carry_pos_8.is_null() || out_err.is_null() {
        return 0;
    }
    let mut idxs = [0_i16; MISSION_NEED_SLOTS];
    idxs.copy_from_slice(unsafe { slice::from_raw_parts(item_indices_8, MISSION_NEED_SLOTS) });
    let mut carry = [0_i8; MISSION_NEED_SLOTS];
    carry.copy_from_slice(unsafe { slice::from_raw_parts(carry_pos_8, MISSION_NEED_SLOTS) });
    let res = if combine_mode_or_tiny < 0 {
        validate_tiny_combine4(&idxs, &carry)
    } else {
        validate_ailyn_combine(combine_mode_or_tiny, &idxs, &carry)
    };
    match res {
        Ok(true) => 1,
        Ok(false) => 0,
        Err(msg) => {
            unsafe { *out_err = msg };
            -1
        }
    }
}

/// Bounds-checked `EventTranslator::OnKeyDown` / `OnKeyUp` transition over `keys_256[256]`.
///
/// # Safety
/// `keys_256` must reference at least `keys_cap` (`>= 256`) mutable `i32` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_apply_key_transition(
    keys_256: *mut i32,
    keys_cap: usize,
    key_code: u32,
    is_down: i32,
    has_obj_mgr: i32,
) -> i32 {
    if keys_256.is_null() || keys_cap < KEY_STATE_LEN {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts_mut(keys_256, KEY_STATE_LEN) };
    let Ok(arr) = <&mut [i32; KEY_STATE_LEN]>::try_from(raw) else {
        return 0;
    };
    i32::from(apply_key_transition(arr, key_code, is_down != 0, has_obj_mgr != 0))
}

/// Normalizes a DirectInput `DIMOUSESTATE2` frame into `*out`.
///
/// # Safety
/// `input` and `out` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_normalize_mouse_sample(
    input: *const MouseSampleInput,
    out: *mut MouseSampleOutput,
) -> i32 {
    if input.is_null() || out.is_null() {
        return 0;
    }
    unsafe { *out = normalize_mouse_sample(&*input) };
    1
}

/// Evaluates `EventTranslator::CameraEventData` orbit, mount ceiling, wheel zoom, and tremor.
///
/// # Safety
/// `input` and `out` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_step_camera(input: *const CameraStepInput, out: *mut CameraStepOutput) -> i32 {
    if input.is_null() || out.is_null() {
        return 0;
    }
    unsafe { *out = step_camera_orbit_and_zoom(&*input) };
    1
}

/// Maps `Ctrl + (-/+/[/]/')` virtual keys in `NewApp::MsgProc` to `OnAccel` command IDs (`0` if none).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_resolve_ctrl_accel(vk: u32, ctrl_down: i32) -> i32 {
    resolve_ctrl_keydown_accel(vk, ctrl_down != 0).unwrap_or(0)
}

/// Evaluates whether `server_time` is inside the 6000 ms transition lockout of any of the 8 timers.
///
/// # Safety
/// `timers` must be a valid non-null `FieldTransitionTimers` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_is_transition_locked(
    server_time: u32,
    timers: *const FieldTransitionTimers,
) -> i32 {
    if timers.is_null() {
        return 0;
    }
    i32::from(is_transition_input_locked(server_time, unsafe { &*timers }))
}

/// Evaluates the 23-stage `TMFieldScene::OnESC()` priority cascade, returning `EscCascadeAction` (`1..=23`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_eval_esc_cascade(visible_mask: u32) -> u8 {
    eval_esc_cascade(visible_mask) as u8
}

/// Computes next chat-list size (`0..4`), pixel height, visible line count, and visibility (`0`/`1`).
///
/// # Safety
/// `out_next_size`, `out_px_height`, and `out_vis_count` must be valid non-null pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_next_chat_metrics(
    current_size: i32,
    height_ratio: f32,
    out_next_size: *mut i32,
    out_px_height: *mut f32,
    out_vis_count: *mut i32,
) -> i32 {
    if out_next_size.is_null() || out_px_height.is_null() || out_vis_count.is_null() {
        return -1;
    }
    let (next, px_h, vis_cnt, visible) = next_chat_list_metrics(current_size, height_ratio);
    unsafe {
        (*out_next_size, *out_px_height, *out_vis_count) = (next, px_h, vis_cnt);
    }
    i32::from(visible)
}

/// Resolves `0..20` skill-belt slot from `'0'..='9'` or shifted digit symbols (including ABNT2 `0xA8`), or `-1`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_resolve_short_skill(ch: u8, belt3_visible: i32) -> i32 {
    resolve_short_skill_index(ch, belt3_visible != 0).map_or(-1, i32::from)
}

/// Resolves numpad `VK_NUMPAD0..=VK_NUMPAD9` emote `MSG_Motion` ID, or `-1` when blocked.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_resolve_numpad_emote(
    vk: u32,
    mounted: i32,
    dead: i32,
    send_motion: i32,
    cur_motion: i32,
) -> i32 {
    resolve_numpad_emote_motion(vk, mounted != 0, dead != 0, send_motion, cur_motion).map_or(-1, i32::from)
}

/// Validates a `CMission::DoCombine` request and writes the `88`-byte `MSG_Mission` into `out_pkt_88`.
///
/// # Safety
/// `params_6` (`6` `i32`s), `items_64` (`64` `u8`s), `carry_8` (`8` `i8`s), `volumes_8` (`8` `MissionVolumeSlot`s),
/// and `out_pkt_88` (`pkt_cap >= 88` writable bytes) must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_validate_mission_combine(
    char_id: u16,
    opcode: u16,
    mission_no: i32,
    params_6: *const i32,
    items_64: *const u8,
    carry_8: *const i8,
    volumes_8: *const MissionVolumeSlot,
    out_pkt_88: *mut u8,
    pkt_cap: usize,
) -> i32 {
    if params_6.is_null()
        || items_64.is_null()
        || carry_8.is_null()
        || volumes_8.is_null()
        || out_pkt_88.is_null()
        || pkt_cap < MSG_MISSION_BYTES
    {
        return 0;
    }
    let p = unsafe { slice::from_raw_parts(params_6, 6) };
    let mut raw_items = [0_u8; 64];
    raw_items.copy_from_slice(unsafe { slice::from_raw_parts(items_64, 64) });
    let mut carry = [0_i8; MISSION_NEED_SLOTS];
    carry.copy_from_slice(unsafe { slice::from_raw_parts(carry_8, MISSION_NEED_SLOTS) });
    let mut vols = [MissionVolumeSlot::default(); MISSION_NEED_SLOTS];
    vols.copy_from_slice(unsafe { slice::from_raw_parts(volumes_8, MISSION_NEED_SLOTS) });

    let req = MissionCombineRequest {
        char_id,
        opcode,
        mission_no,
        is_2nd_class: p[0] != 0,
        require_2nd_class: p[1] != 0,
        player_level: p[2],
        min_level: p[3],
        player_coin: p[4],
        required_coin: p[5],
        items: decode_mission_items(&raw_items),
        carry_pos: carry,
        volumes: vols,
    };
    match validate_and_encode_mission(&req) {
        Ok(pkt) => {
            unsafe { slice::from_raw_parts_mut(out_pkt_88, MSG_MISSION_BYTES) }.copy_from_slice(&pkt);
            1
        }
        Err(err) => -(err as i32),
    }
}

/// Validates character creation/rename string (`1` = valid, `0` = invalid with `*out_err_msg` set).
///
/// # Safety
/// `raw_cstr`, `filtered_cstr`, and `out_err_msg` must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_validate_char_name(
    raw_cstr: *const u8,
    filtered_cstr: *const u8,
    out_err_msg: *mut u16,
) -> i32 {
    if raw_cstr.is_null() || filtered_cstr.is_null() || out_err_msg.is_null() {
        return 0;
    }
    let raw = unsafe { crate::session_panels_ffi::cstr_slice(raw_cstr, 64) };
    let flt = unsafe { crate::session_panels_ffi::cstr_slice(filtered_cstr, 64) };
    match validate_character_name(raw, flt) {
        Ok(()) => 1,
        Err(code) => {
            unsafe { *out_err_msg = code };
            0
        }
    }
}

/// Returns `1` iff `slot` is in `0..4`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_validate_char_slot(slot: i32) -> i32 {
    i32::from(validate_char_slot_index(slot).is_some())
}
