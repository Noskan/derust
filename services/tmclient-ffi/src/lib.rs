//! Thin `extern "C"` `staticlib` boundary connecting `TMProject.exe`, `LoginClient.exe`,
//! and `tmproject_characterization_tests.exe` to `#![forbid(unsafe_code)]` [`tmclient_net`]
//! (Wave 1) and [`tmclient_common`] (Wave 2).
//!
//! Every function validates non-null pointers and slice capacities before converting raw C
//! buffers into safe Rust slices and delegating 100% of logic to the Safe Rust crates.

pub mod assets_mesh_ffi;
pub mod assets_skin_ffi;
pub mod assets_tex_ffi;
pub mod assets_ui_ffi;
pub mod basedef_wave4_ffi;
pub mod combat_actions_ffi;
pub mod combat_ffi;
pub mod common_codecs_ffi;
pub mod common_combat_world_ffi;
pub mod common_item_ffi;
pub mod entities_auras_ffi;
pub mod entities_fauna_ffi;
pub mod entities_ffi;
pub mod gameplay_mix_ffi;
pub mod gameplay_qol_ffi;
pub mod inventory_ffi;
pub mod inventory_tooltip_ffi;
pub mod scene_attack_ffi;
pub mod scene_autohunt_ffi;
pub mod scene_look_ffi;
pub mod scene_pkt_ffi;
pub mod scene_route_ffi;
pub mod session_input_ffi;
pub mod session_panels_ffi;
pub mod table_cache;
pub mod ui_cc_chat_ffi;
pub mod ui_controls_ffi;
pub mod ui_hud_ffi;
pub mod ui_widgets_ffi;
pub mod vfx_effects13_ffi;
pub mod vfx_ffi;
pub mod vfx_skills13_ffi;
pub mod world_audio_ffi;
pub mod world_env_ffi;
pub mod world_ffi;
pub mod world_queries_ffi;
pub mod world_weather_ffi;

use std::slice;
use std::sync::atomic::{AtomicPtr, Ordering};

use tmclient_net::cipher::encrypt_packet_simd;
use tmclient_net::external::{ExternalRecvState, compact_ring_buffer, frame_and_decrypt_external, frame_raw_external};
use tmclient_net::header::{
    HEADER_SIZE, MAX_KEYWORD_QUEUE, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE, next_send_queue_keyword,
};

static PANIC_LOG_SINK: AtomicPtr<()> = AtomicPtr::new(std::ptr::null_mut());

/// Installs a Rust panic hook forwarding `[RUST PANIC] file:line:col - msg` lines to `sink` (`WYD.log`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_install_panic_hook(sink: Option<unsafe extern "C" fn(*const u8, usize)>) {
    let ptr = sink.map_or(std::ptr::null_mut(), |f| f as *mut ());
    PANIC_LOG_SINK.store(ptr, Ordering::SeqCst);
    std::panic::set_hook(Box::new(|info| {
        let loc = info.location().map_or_else(
            || "unknown:0:0".to_string(),
            |l| format!("{}:{}:{}", l.file(), l.line(), l.column()),
        );
        let msg = if let Some(&s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "non-string panic payload".to_string()
        };
        let line = format!("[RUST PANIC] {loc} - {msg}\r\n");
        let raw = PANIC_LOG_SINK.load(Ordering::SeqCst);
        if !raw.is_null() {
            let f: unsafe extern "C" fn(*const u8, usize) = unsafe { std::mem::transmute(raw) };
            unsafe { f(line.as_ptr(), line.len()) };
        }
    }));
}

/// Selects the next outgoing keyword from `send_queue[16]` (`CPSock::AddMessage`), returning
/// `-1` when the caller should pick a random keyword (`rand() % 256`), or `0..=255` when a
/// deterministic `SendQueue` keyword applies.
///
/// # Safety
///
/// `send_queue` must point to at least `16` readable bytes and `send_count` to a valid `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_next_send_keyword(send_queue: *const u8, send_count: *mut i32) -> i32 {
    if send_queue.is_null() || send_count.is_null() {
        return -1;
    }
    let q_slice = unsafe { slice::from_raw_parts(send_queue, MAX_KEYWORD_QUEUE) };
    let mut q = [0u8; MAX_KEYWORD_QUEUE];
    q.copy_from_slice(q_slice);
    let count_ref = unsafe { &mut *send_count };
    match next_send_queue_keyword(&q, count_ref) {
        Some(kw) => i32::from(kw),
        None => -1,
    }
}

/// Encrypts `plain_msg[0..size]` into `send_buf[send_pos..send_pos + size]` using the
/// phase-aligned SoA/SIMD cipher (`CPSock::AddMessage`).
///
/// Returns `1` on success and advances `*send_pos += size`, or `0` on invalid bounds.
///
/// # Safety
///
/// `plain_msg` must reference `size` mutable bytes, `send_buf` must reference `SEND_BUFFER_SIZE`
/// mutable bytes, and `send_pos` must reference a valid `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_encrypt_into_send_buf(
    plain_msg: *mut u8,
    size: i32,
    keyword: u8,
    current_time: u32,
    send_buf: *mut u8,
    send_pos: *mut i32,
) -> i32 {
    if plain_msg.is_null() || send_buf.is_null() || send_pos.is_null() {
        return 0;
    }
    let pos_ref = unsafe { &mut *send_pos };
    if size < HEADER_SIZE as i32 || *pos_ref < 0 {
        return 0;
    }
    let pkt_len = size as usize;
    let start = *pos_ref as usize;
    let end = start.saturating_add(pkt_len);
    if end >= SEND_BUFFER_SIZE {
        return 0;
    }

    let plain = unsafe { slice::from_raw_parts_mut(plain_msg, pkt_len) };
    let send_slice = unsafe { slice::from_raw_parts_mut(send_buf, SEND_BUFFER_SIZE) };
    if encrypt_packet_simd(plain, &mut send_slice[start..end], keyword, current_time).is_ok() {
        *pos_ref = end as i32;
        1
    } else {
        0
    }
}

/// Appends raw unencrypted bytes into `send_buf` (`CPSock::AddMessage2`).
///
/// # Safety
///
/// `msg` must reference `size` readable bytes, `send_buf` `SEND_BUFFER_SIZE` mutable bytes,
/// and `send_pos` a valid `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_append_raw_send_buf(
    msg: *const u8,
    size: i32,
    send_buf: *mut u8,
    send_pos: *mut i32,
) -> i32 {
    if msg.is_null() || send_buf.is_null() || send_pos.is_null() {
        return 0;
    }
    let pos_ref = unsafe { &mut *send_pos };
    if size < HEADER_SIZE as i32 || *pos_ref < 0 {
        return 0;
    }
    let pkt_len = size as usize;
    let start = *pos_ref as usize;
    let end = start.saturating_add(pkt_len);
    if end > SEND_BUFFER_SIZE {
        return 0;
    }
    let src = unsafe { slice::from_raw_parts(msg, pkt_len) };
    let dst = unsafe { slice::from_raw_parts_mut(send_buf, SEND_BUFFER_SIZE) };
    dst[start..end].copy_from_slice(src);
    *pos_ref = end as i32;
    1
}

/// Extracts and decrypts one complete frame from `recv_buf` into 8-byte aligned `aligned_out`
/// (`CPSock::ReadMessage`), returning the decoded packet byte length (`> 0`) or `0` if none.
///
/// # Safety
///
/// All pointer arguments must be valid: `recv_buf` & `aligned_out` (`RECV_BUFFER_SIZE` bytes),
/// `recv_queue` (`16` bytes), `encode_bytes` (`4` bytes), and scalar `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_read_message(
    recv_buf: *const u8,
    recv_pos: *mut i32,
    proc_pos: *mut i32,
    init: *mut i32,
    recv_queue: *const u8,
    recv_count: *mut i32,
    encode_bytes: *const u8,
    aligned_out: *mut u8,
    error_code: *mut i32,
    error_type: *mut i32,
) -> i32 {
    if recv_buf.is_null()
        || recv_pos.is_null()
        || proc_pos.is_null()
        || init.is_null()
        || recv_queue.is_null()
        || recv_count.is_null()
        || encode_bytes.is_null()
        || aligned_out.is_null()
        || error_code.is_null()
    {
        return 0;
    }
    unsafe { *error_code = 0 };

    let rbuf = unsafe { slice::from_raw_parts(recv_buf, RECV_BUFFER_SIZE) };
    let out = unsafe { slice::from_raw_parts_mut(aligned_out, RECV_BUFFER_SIZE) };
    let rq_raw = unsafe { slice::from_raw_parts(recv_queue, MAX_KEYWORD_QUEUE) };
    let mut rq = [0u8; MAX_KEYWORD_QUEUE];
    rq.copy_from_slice(rq_raw);
    let eb_raw = unsafe { slice::from_raw_parts(encode_bytes, 4) };
    let eb = [eb_raw[0], eb_raw[1], eb_raw[2], eb_raw[3]];

    let mut state = ExternalRecvState {
        recv_pos: unsafe { &mut *recv_pos },
        proc_pos: unsafe { &mut *proc_pos },
        init: unsafe { &mut *init },
        recv_queue: &rq,
        recv_count: unsafe { &mut *recv_count },
        encode_bytes: &eb,
    };
    let res = frame_and_decrypt_external(rbuf, &mut state, out);

    match res {
        Ok(Some(outcome)) => {
            unsafe { *error_code = outcome.error_code as i32 };
            if outcome.error_code as i32 != 0 && !error_type.is_null() {
                unsafe { *error_type = outcome.error_type };
            }
            outcome.len as i32
        }
        Ok(None) => 0,
        Err(rej) => {
            unsafe { *error_code = rej.error_code as i32 };
            if !error_type.is_null() {
                unsafe { *error_type = rej.error_type };
            }
            0
        }
    }
}

/// Extracts one unencrypted frame (`CPSock::ReadMessage2`) into 8-byte aligned `aligned_out`.
///
/// # Safety
///
/// `recv_buf` and `aligned_out` must reference `RECV_BUFFER_SIZE` bytes; scalar pointers valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_read_raw_message(
    recv_buf: *const u8,
    recv_pos: *mut i32,
    proc_pos: *mut i32,
    aligned_out: *mut u8,
    error_code: *mut i32,
    error_type: *mut i32,
) -> i32 {
    if recv_buf.is_null() || recv_pos.is_null() || proc_pos.is_null() || aligned_out.is_null() || error_code.is_null() {
        return 0;
    }
    unsafe { *error_code = 0 };
    let rbuf = unsafe { slice::from_raw_parts(recv_buf, RECV_BUFFER_SIZE) };
    let out = unsafe { slice::from_raw_parts_mut(aligned_out, RECV_BUFFER_SIZE) };

    match frame_raw_external(rbuf, unsafe { &mut *recv_pos }, unsafe { &mut *proc_pos }, out) {
        Ok(Some(len)) => len as i32,
        Ok(None) => 0,
        Err(rej) => {
            unsafe { *error_code = rej.error_code as i32 };
            if !error_type.is_null() {
                unsafe { *error_type = rej.error_type };
            }
            0
        }
    }
}

/// Compacts unread/unsent bytes in `buf[0..cap]` (`CPSock::RefreshRecvBuffer` / `RefreshSendBuffer`).
///
/// # Safety
///
/// `buf` must reference `cap` mutable bytes; `write_pos` and `read_pos` must be valid `i32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_compact_buffer(buf: *mut u8, cap: i32, write_pos: *mut i32, read_pos: *mut i32) {
    if buf.is_null() || write_pos.is_null() || read_pos.is_null() || cap <= 0 {
        return;
    }
    let slice = unsafe { slice::from_raw_parts_mut(buf, cap as usize) };
    compact_ring_buffer(slice, unsafe { &mut *write_pos }, unsafe { &mut *read_pos });
}
