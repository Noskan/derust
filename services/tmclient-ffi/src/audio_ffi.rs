//! C ABI FFI bindings (`tmclient_audio_*`) for Wave 14 Frente 4: bounds-checked RIFF/WAVE chunk
//! scanning, PCM buffer filling, DirectSound LRU/playing status & `SoundList.txt` parsing (`dsutil.cpp`),
//! and safe BGM `.bon` path resolution & 170-byte SIMD rolling byte decoding (`DirShow.cpp`).

use core::mem::size_of;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::slice;

use tmclient_assets::audio_wav::{
    MAX_SOUNDLIST, ParsedWavSlice, WavFormatHeader, clamp_dsound_volume, fill_wav_pcm_buffer, is_any_channel_playing,
    parse_sound_list, scan_wav_chunks, select_sound_channel_lru,
};
use tmclient_assets::bgm_codec::{decode_bgm_bon_in_place, resolve_bgm_bon_path, select_directshow_channel};

/// C-compatible validated RIFF/WAVE format + `data` payload span (`28` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TmWavHeaderC {
    pub format_tag: u16,
    pub channels: u16,
    pub samples_per_sec: u32,
    pub avg_bytes_per_sec: u32,
    pub block_align: u16,
    pub bits_per_sample: u16,
    pub extra_size: u16,
    pub reserved_pad: u16,
    pub data_offset: u32,
    pub data_len: u32,
}

const _: () = {
    assert!(size_of::<TmWavHeaderC>() == 28);
};

/// Scans a RIFF/WAVE byte buffer (`CWaveFile::ReadMMIO`), writing [`TmWavHeaderC`] and optional
/// codec `cbExtraBytes` into `out_extra[0..extra_cap]` without heap overflows (`returns 1` on success).
///
/// # Safety
/// `bytes` must reference `len` readable bytes; `out_hdr` must be valid; when `extra_cap > 0` and
/// `out_extra` is non-null, `out_extra` must reference `extra_cap` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_wav_scan(
    bytes: *const u8,
    len: usize,
    out_hdr: *mut TmWavHeaderC,
    out_extra: *mut u8,
    extra_cap: usize,
) -> i32 {
    let Some(dst) = (unsafe { out_hdr.as_mut() }) else {
        return 0;
    };
    if bytes.is_null() || len < 12 {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(bytes, len) };
    let Ok(parsed) = scan_wav_chunks(raw) else {
        return 0;
    };
    let copy_extra = parsed.format.extra_bytes.len().min(extra_cap);
    if copy_extra > 0 && !out_extra.is_null() {
        let ex_dst = unsafe { slice::from_raw_parts_mut(out_extra, copy_extra) };
        ex_dst.copy_from_slice(&parsed.format.extra_bytes[..copy_extra]);
    }
    *dst = TmWavHeaderC {
        format_tag: parsed.format.format_tag,
        channels: parsed.format.channels,
        samples_per_sec: parsed.format.samples_per_sec,
        avg_bytes_per_sec: parsed.format.avg_bytes_per_sec,
        block_align: parsed.format.block_align,
        bits_per_sample: parsed.format.bits_per_sample,
        extra_size: copy_extra as u16,
        reserved_pad: 0,
        data_offset: parsed.data_offset as u32,
        data_len: parsed.data_len as u32,
    };
    1
}

/// Fills a locked DirectSound buffer (`CSound::FillBufferWithSound`) with looped or silence-padded PCM bytes.
///
/// # Safety
/// `wav_bytes` must reference `wav_len` readable bytes and `dst_buf` must reference `dst_len` mutable bytes.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_wav_fill_pcm(
    wav_bytes: *const u8,
    wav_len: usize,
    data_offset: usize,
    data_len: usize,
    bits_per_sample: u16,
    dst_buf: *mut u8,
    dst_len: usize,
    repeat_loop: i32,
) -> usize {
    if dst_buf.is_null() || dst_len == 0 {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(dst_buf, dst_len) };
    let src = if wav_bytes.is_null() || wav_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(wav_bytes, wav_len) }
    };
    let slice_meta = ParsedWavSlice {
        format: WavFormatHeader {
            bits_per_sample,
            ..Default::default()
        },
        data_offset,
        data_len,
    };
    fill_wav_pcm_buffer(src, &slice_meta, dst, repeat_loop != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_audio_clamp_volume(vol: i32) -> i32 {
    clamp_dsound_volume(vol)
}

/// Evaluates `CSound::IsSoundPlaying` (`(status & DSBSTATUS_PLAYING) != 0`), fixing `dsutil.cpp:580` `dwStatus % 1`.
///
/// # Safety
/// `statuses` must reference `count` readable `u32` values when `count > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_is_any_playing(statuses: *const u32, count: usize) -> i32 {
    if statuses.is_null() || count == 0 {
        return 0;
    }
    let slice = unsafe { slice::from_raw_parts(statuses, count) };
    i32::from(is_any_channel_playing(slice))
}

/// Deterministic free/LRU DirectSound channel selector (`CSound::GetFreeBuffer`), returning `-1` on invalid input.
///
/// # Safety
/// `statuses` (`count` `u32`s) and `last_ticks` (`count` `u64`s, or null for zeroed ticks) must be valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_select_channel_lru(
    statuses: *const u32,
    last_ticks: *const u64,
    count: usize,
) -> i32 {
    if statuses.is_null() || count == 0 {
        return -1;
    }
    let st = unsafe { slice::from_raw_parts(statuses, count) };
    let ticks: &[u64] = if last_ticks.is_null() {
        &[]
    } else {
        unsafe { slice::from_raw_parts(last_ticks, count) }
    };
    select_sound_channel_lru(st, ticks).map_or(-1, |idx| idx as i32)
}

/// Safely parses `SoundList.txt` into `512 x 256` NUL-terminated path slots and `512` channel counts.
///
/// # Safety
/// `text_bytes` (`text_len` bytes), `out_paths_512x256` (`512 * 256` bytes), and `out_channels_512` (`512` `i32`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_parse_sound_list(
    text_bytes: *const u8,
    text_len: usize,
    out_paths_512x256: *mut u8,
    out_channels_512: *mut i32,
) -> i32 {
    if (text_len > 0 && text_bytes.is_null()) || out_paths_512x256.is_null() || out_channels_512.is_null() {
        return -1;
    }
    let raw = if text_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(text_bytes, text_len) }
    };
    let text = String::from_utf8_lossy(raw);
    let tbl = parse_sound_list(&text);
    let paths_dst = unsafe { slice::from_raw_parts_mut(out_paths_512x256, MAX_SOUNDLIST * 256) };
    let ch_dst = unsafe { slice::from_raw_parts_mut(out_channels_512, MAX_SOUNDLIST) };
    for ((slot_buf, ch_out), (p_str, (&ch, &pres))) in paths_dst
        .as_chunks_mut::<256>()
        .0
        .iter_mut()
        .zip(ch_dst.iter_mut())
        .zip(tbl.paths.iter().zip(tbl.channels.iter().zip(&tbl.present)))
    {
        if pres {
            slot_buf.fill(0);
            let pb = p_str.as_bytes();
            let n = pb.len().min(255);
            slot_buf[..n].copy_from_slice(&pb[..n]);
            *ch_out = i32::from(ch);
        }
    }
    tbl.valid_count as i32
}

/// Safely converts a NUL-terminated `.mp3`/`.wma` path into a NUL-terminated `.bon` path (`ConvertBGM` fix).
///
/// # Safety
/// `media_path_cstr` must be a valid NUL-terminated C string; `out_bon_buf` must reference `out_cap` mutable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_bgm_resolve_bon_path(
    media_path_cstr: *const c_char,
    out_bon_buf: *mut u8,
    out_cap: usize,
) -> i32 {
    if media_path_cstr.is_null() || out_bon_buf.is_null() || out_cap < 6 {
        return 0;
    }
    let Ok(in_str) = (unsafe { CStr::from_ptr(media_path_cstr) }).to_str() else {
        return 0;
    };
    let Ok(bon) = resolve_bgm_bon_path(in_str) else {
        return 0;
    };
    let bb = bon.as_bytes();
    if bb.len() + 1 > out_cap {
        return 0;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_bon_buf, bb.len() + 1) };
    dst[..bb.len()].copy_from_slice(bb);
    dst[bb.len()] = 0;
    1
}

/// Decodes an encrypted `.bon` BGM payload in place using the 170-byte SIMD rolling key (`ConvertBGM`).
///
/// # Safety
/// `buf` must reference `len` mutable bytes when `len > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_bgm_decode_bon(buf: *mut u8, len: usize) -> i32 {
    if len == 0 {
        return 1;
    }
    if buf.is_null() {
        return 0;
    }
    let slice = unsafe { slice::from_raw_parts_mut(buf, len) };
    decode_bgm_bon_in_place(slice);
    1
}

/// Selects DirectShow graph channel (`0` for BGM, `1..channel_num` round-robin for SFX), returning `-1` on error.
///
/// # Safety
/// `inout_cur_channel` must point to a valid mutable `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_audio_bgm_select_channel(
    bgm_flag: i32,
    channel_num: i32,
    inout_cur_channel: *mut i32,
) -> i32 {
    let Some(cur) = (unsafe { inout_cur_channel.as_mut() }) else {
        return -1;
    };
    let Some((play, next)) = select_directshow_channel(bgm_flag != 0, channel_num, *cur) else {
        return -1;
    };
    *cur = next;
    play as i32
}
