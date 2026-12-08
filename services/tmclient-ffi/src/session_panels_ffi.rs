//! Static C ABI FFI boundary for Wave 11 (`Frente 1`) startup & session codecs:
//! `Config.bin` / `sn.bin` / `demo*.bin` (`NewApp.cpp`), server/channel & login handshake FSM
//! (`TMSelectServerScene.cpp`), and 4-slot character & virtual keypad validation
//! (`TMSelectCharScene.cpp`). Panel, input, camera, and `CMission` FFI entry points live in
//! [`crate::session_input_ffi`].

use core::slice;

use tmclient_common::app_config::{
    AppConfig, CONFIG_BIN_BYTES, DemoActorRecord, GroupSchedule, MAX_ACTIVE_GROUPS, SN_GROUP_SLOTS,
    adjust_mipmap_for_vram, bgm_volume_db, compute_group_schedule, decode_app_config, decode_demo_actors,
    encode_app_config, is_castle, map_group_row_to_index, resolve_resolution, sound_volume_db, trim_music_config_line,
};
use tmclient_scene::select_char_fsm::{VIRTUAL_KEY_COUNT, VirtualKeypadState};
use tmclient_scene::select_server_fsm::{
    LoginAttemptOutcome, compute_login_panel_argb, compute_server_panel_argb, eval_channel_castle,
    evaluate_login_attempt, format_channel_label,
};

pub(crate) unsafe fn cstr_slice<'a>(ptr: *const u8, max_cap: usize) -> &'a [u8] {
    if ptr.is_null() || max_cap == 0 {
        return &[];
    }
    let mut len = 0;
    while len < max_cap && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    unsafe { slice::from_raw_parts(ptr, len) }
}

/// Decodes `Config.bin` (`raw_ptr[0..raw_len]`) or populates the safe fallback into `*out_cfg`.
///
/// # Safety
/// `out_cfg` must be non-null; if `raw_len > 0`, `raw_ptr` must reference `raw_len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_decode_app_config(
    raw_ptr: *const u8,
    raw_len: usize,
    default_fullscreen: i32,
    out_cfg: *mut AppConfig,
) -> i32 {
    if out_cfg.is_null() {
        return 0;
    }
    let bytes = if raw_ptr.is_null() || raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_ptr, raw_len) }
    };
    unsafe { *out_cfg = decode_app_config(bytes, default_fullscreen) };
    1
}

/// Serializes `SaveUpdatAndConfig` (`version` + `14` `i16` words) into `out_30_bytes` (`>= 30` bytes).
///
/// # Safety
/// `raw_words_14` must reference `14` readable `i16`s and `out_30_bytes` `out_cap` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_encode_app_config(
    version: i16,
    raw_words_14: *const i16,
    out_30_bytes: *mut u8,
    out_cap: usize,
) -> i32 {
    if raw_words_14.is_null() || out_30_bytes.is_null() || out_cap < CONFIG_BIN_BYTES {
        return 0;
    }
    let mut words = [0_i16; 14];
    words.copy_from_slice(unsafe { slice::from_raw_parts(raw_words_14, 14) });
    let encoded = encode_app_config(version, &words);
    unsafe { slice::from_raw_parts_mut(out_30_bytes, CONFIG_BIN_BYTES) }.copy_from_slice(&encoded);
    1
}

/// Resolves `(width, height, color_bit)` for `raw_res_index` clamped safely to `1..=11`.
///
/// # Safety
/// `out_w`, `out_h`, and `out_bpp` must be valid non-null `u32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_resolve_resolution(
    raw_res_index: i32,
    out_w: *mut u32,
    out_h: *mut u32,
    out_bpp: *mut u32,
) -> i32 {
    if out_w.is_null() || out_h.is_null() || out_bpp.is_null() {
        return 0;
    }
    let (w, h, bpp) = resolve_resolution(raw_res_index);
    unsafe {
        (*out_w, *out_h, *out_bpp) = (w, h, bpp);
    }
    1
}

/// Clamps Direct3D mipmap LOD threshold against available VRAM in MB.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_adjust_mipmap_vram(mem_mb: u32, cur_mipmap: i32) -> i32 {
    adjust_mipmap_for_vram(mem_mb, cur_mipmap)
}

/// Computes DirectSound SFX volume attenuation (`-2500..=0`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_sound_volume_db(sound_level: i32) -> i32 {
    sound_volume_db(sound_level)
}

/// Computes DirectShow BGM volume attenuation (`-10000..=0`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_bgm_volume_db(music_level: i32) -> i32 {
    bgm_volume_db(music_level)
}

/// Trims a `MusicConfig.txt` line (`17`-byte prefix + trailing CR/LF) into NUL-terminated `out_buf`.
///
/// # Safety
/// `line_ptr` must reference `line_len` readable bytes and `out_buf` `out_cap` (`>= 1`) writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_trim_music_line(
    line_ptr: *const u8,
    line_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    if line_ptr.is_null() || out_buf.is_null() || out_cap == 0 {
        return 0;
    }
    let trimmed = trim_music_config_line(unsafe { slice::from_raw_parts(line_ptr, line_len) });
    let dst = unsafe { slice::from_raw_parts_mut(out_buf, out_cap) };
    let n = trimmed.len().min(out_cap - 1);
    dst[..n].copy_from_slice(&trimmed[..n]);
    dst[n] = 0;
    n as i32
}

/// Resolves `m_nAdmitGroup`, `m_nMaxGroup`, `nMaxGroupN`, and `m_nDay[10]` from `sn.bin` arrays.
///
/// # Safety
/// `counts_11` (`11` `i32`s), `has_url_11` (`11` `u8`s), `sub_counts_10` (`10` `u8`s), and `out_sched` must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_compute_group_schedule(
    counts_11: *const i32,
    has_url_11: *const u8,
    sub_counts_10: *const u8,
    day_of_month: u16,
    out_sched: *mut GroupSchedule,
) -> i32 {
    if counts_11.is_null() || has_url_11.is_null() || sub_counts_10.is_null() || out_sched.is_null() {
        return 0;
    }
    let mut counts = [0_i32; SN_GROUP_SLOTS];
    counts.copy_from_slice(unsafe { slice::from_raw_parts(counts_11, SN_GROUP_SLOTS) });
    let mut urls = [false; SN_GROUP_SLOTS];
    for (dst, &b) in urls
        .iter_mut()
        .zip(unsafe { slice::from_raw_parts(has_url_11, SN_GROUP_SLOTS) })
    {
        *dst = b != 0;
    }
    let mut subs = [0_u8; MAX_ACTIVE_GROUPS];
    subs.copy_from_slice(unsafe { slice::from_raw_parts(sub_counts_10, MAX_ACTIVE_GROUPS) });
    unsafe { *out_sched = compute_group_schedule(&counts, &urls, &subs, day_of_month) };
    1
}

/// Maps a server-group ListBox row (`0..active_groups`) to `0..10` group index, or `-1` on out-of-bounds.
///
/// # Safety
/// `counts_11` must reference `11` readable `i32`s.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_map_group_row(active_groups: i32, row: i32, counts_11: *const i32) -> i32 {
    if counts_11.is_null() {
        return -1;
    }
    let mut counts = [0_i32; SN_GROUP_SLOTS];
    counts.copy_from_slice(unsafe { slice::from_raw_parts(counts_11, SN_GROUP_SLOTS) });
    map_group_row_to_index(active_groups, row, &counts).map_or(-1, |idx| idx as i32)
}

/// Evaluates `IsCastle(week, server_idx)` (`1` = castle channel, `0` = non-castle).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_is_castle(week: i32, server_idx: i32) -> i32 {
    i32::from(is_castle(week, server_idx))
}

/// Evaluates channel castle flag combining `serv00.htm` `asp_week`/`asp_day` with `IsCastle`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_eval_channel_castle(
    asp_week: i32,
    asp_day: i32,
    fallback_week: i32,
    channel_num: i32,
) -> i32 {
    i32::from(eval_channel_castle(asp_week, asp_day, fallback_week, channel_num))
}

/// Formats `<group>-<sub>` or `<group>-<num>` with fixed 14-column `"FULL"` space padding.
///
/// # Safety
/// `group_name` and `sub_name` may be null or NUL-terminated; `out_buf` must have `out_cap >= 64` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_format_channel_label(
    group_name: *const u8,
    sub_name: *const u8,
    channel_num: i32,
    user_count: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    if out_buf.is_null() || out_cap < 64 {
        return 0;
    }
    let mut tmp = [0_u8; 64];
    let n = format_channel_label(
        unsafe { cstr_slice(group_name, 32) },
        unsafe { cstr_slice(sub_name, 32) },
        channel_num,
        user_count,
        &mut tmp,
    );
    unsafe { slice::from_raw_parts_mut(out_buf, 64) }.copy_from_slice(&tmp);
    n as i32
}

/// Decodes and item-bounds-clamps up to `actor_cap` `60`-byte `stDemoHuman` records from `UI\demo*.bin`.
///
/// # Safety
/// `bytes_ptr` must reference `bytes_len` readable bytes and `out_actors` `actor_cap` writable records.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_decode_demo_actors(
    bytes_ptr: *const u8,
    bytes_len: usize,
    out_actors: *mut DemoActorRecord,
    actor_cap: usize,
) -> i32 {
    if bytes_ptr.is_null() || out_actors.is_null() || bytes_len == 0 || actor_cap == 0 {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(bytes_ptr, bytes_len) };
    let dst = unsafe { slice::from_raw_parts_mut(out_actors, actor_cap) };
    decode_demo_actors(raw, dst) as i32
}

/// Evaluates `B_LOGIN_OK` cooldown and credential lengths (`1` = ready, `0` = cooldown, `-1` = error in `*out_msg`).
///
/// # Safety
/// `id_cstr`, `pw_cstr`, and `out_msg` must be non-null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_eval_login_attempt(
    now_ms: u32,
    last_send_ms: u32,
    id_cstr: *const u8,
    pw_cstr: *const u8,
    out_msg: *mut u16,
) -> i32 {
    if id_cstr.is_null() || pw_cstr.is_null() || out_msg.is_null() {
        return 0;
    }
    match evaluate_login_attempt(now_ms, last_send_ms, unsafe { cstr_slice(id_cstr, 64) }, unsafe {
        cstr_slice(pw_cstr, 64)
    }) {
        LoginAttemptOutcome::CooldownActive => 0,
        LoginAttemptOutcome::ReadyToConnect => 1,
        LoginAttemptOutcome::InvalidInput { msg_table_idx } => {
            unsafe { *out_msg = msg_table_idx };
            -1
        }
    }
}

/// Computes saturating ARGB color for `SetAlphaServer`.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_w11_server_panel_argb(
    start_ms: u32,
    now_ms: u32,
    term_ms: u32,
    fade_out: i32,
    play_demo: i32,
) -> u32 {
    compute_server_panel_argb(start_ms, now_ms, term_ms, fade_out == 1, play_demo != 0)
}

/// Computes saturating ARGB color for `SetAlphaLogin` (`1` if `*out_argb` written, `0` when elapsed >= term).
///
/// # Safety
/// `out_argb` must be a valid `u32` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_login_panel_argb(
    start_ms: u32,
    now_ms: u32,
    term_ms: u32,
    fade_out: i32,
    out_argb: *mut u32,
) -> i32 {
    if out_argb.is_null() {
        return 0;
    }
    match compute_login_panel_argb(start_ms, now_ms, term_ms, fade_out == 1) {
        Some(c) => {
            unsafe { *out_argb = c };
            1
        }
        None => 0,
    }
}

/// Appends button `button_idx` (`0..10`) to `keypass_10` without overlapping `sprintf_s` UB (`TMSelectCharScene.cpp:1869`).
///
/// # Safety
/// `keybuf_10`, `keypass_10`, and `mask_out_10` must each reference `10` bytes (`keypass_10` & `mask_out_10` mutable).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_w11_push_virtual_key(
    keybuf_10: *const u8,
    keypass_10: *mut u8,
    mask_out_10: *mut u8,
    button_idx: i32,
) -> i32 {
    if keybuf_10.is_null() || keypass_10.is_null() || mask_out_10.is_null() {
        return 0;
    }
    let mut state = VirtualKeypadState::default();
    state
        .keybuf
        .copy_from_slice(unsafe { slice::from_raw_parts(keybuf_10, VIRTUAL_KEY_COUNT) });
    state
        .keypass
        .copy_from_slice(unsafe { slice::from_raw_parts(keypass_10, VIRTUAL_KEY_COUNT) });
    let mut mask = [0_u8; VIRTUAL_KEY_COUNT];
    match state.push_button(button_idx, &mut mask) {
        Some(len) => {
            unsafe { slice::from_raw_parts_mut(keypass_10, VIRTUAL_KEY_COUNT) }.copy_from_slice(&state.keypass);
            unsafe { slice::from_raw_parts_mut(mask_out_10, VIRTUAL_KEY_COUNT) }.copy_from_slice(&mask);
            len as i32
        }
        None => 0,
    }
}
