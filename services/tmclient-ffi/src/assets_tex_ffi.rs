//! C ABI FFI bindings connecting `TextureManager.cpp` to `#![forbid(unsafe_code)]`
//! `tmclient-assets` texture list parsers, `.wyt`/`.wys` transcoders, Direct3D9 format
//! policies, `UITextureSetList.txt` atlas loader, and dynamic surface blitters.

use std::cell::RefCell;
use std::ffi::CStr;
use std::os::raw::c_char;
use std::slice;

use tmclient_assets::dyn_blitter::{DynamicBlitParams, blit_dynamic_subrect_16, blit_dynamic_subrect_32};
use tmclient_assets::tex_container::{
    MIN_WYS_BYTES, MIN_WYT_BYTES, TGA_V2_FOOTER, transcode_wys_into, transcode_wyt_into,
};
use tmclient_assets::tex_list_soa::{
    DEFAULT_ALPHA_TAG, TEXTURE_LIST_RECORD_SIZE, normalized_stem_len_and_hash, parse_texture_list_scalar,
};
use tmclient_assets::tex_policy::{DeviceTexCaps, TextureCategory, TextureLoadPolicy, evaluate_texture_load_policy};
use tmclient_assets::tex_set_atlas::{MAX_UI_TEXTURE_SETS, TextureCoordRect, UiTextureAtlas};

/// C ABI mirror of `stTextureListInfo` (`TextureManager.h`, `264` bytes).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct CTextureListInfo {
    /// NUL-terminated relative file path (`255` bytes).
    pub file_name: [u8; 255],
    /// Alpha tag byte (`'A'`, `'a'`, `'C'`, `'N'`).
    pub alpha: u8,
    /// Last-used timestamp (`DWORD`).
    pub last_used_time: u32,
    /// Retention TTL (`DWORD`).
    pub show_time: u32,
}

const _: () = assert!(core::mem::size_of::<CTextureListInfo>() == 264);
const _: () = assert!(core::mem::size_of::<TextureCoordRect>() == 28);

thread_local! {
    static UI_ATLAS_CACHE: RefCell<UiTextureAtlas> = RefCell::new(UiTextureAtlas::default());
    static TRANSCODE_BUF: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// Decodes up to `max_entries` 528-byte WYD Global texture records from `raw_bytes[..raw_len]`
/// into `out_list[..max_entries]`, zeroing timestamps and returning the populated count (`>= 0`)
/// or `-1` on invalid pointers.
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes (when `raw_len > 0`) and `out_list`
/// must reference `max_entries` writable `CTextureListInfo` slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_read_tex_list_bytes(
    raw_bytes: *const u8,
    raw_len: usize,
    out_list: *mut CTextureListInfo,
    max_entries: i32,
) -> i32 {
    if out_list.is_null() || max_entries <= 0 || (raw_len > 0 && raw_bytes.is_null()) {
        return -1;
    }
    let max_u = max_entries as usize;
    let raw = if raw_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(raw_bytes, raw_len) }
    };
    let dst = unsafe { slice::from_raw_parts_mut(out_list, max_u) };
    let parsed = parse_texture_list_scalar(raw, max_u);
    let actual_count = max_u.min(raw.len() / TEXTURE_LIST_RECORD_SIZE);

    for (d, s) in dst.iter_mut().zip(&parsed) {
        d.file_name = [0_u8; 255];
        let sb = s.file_name.as_bytes();
        let copy_len = sb.len().min(254);
        d.file_name[..copy_len].copy_from_slice(&sb[..copy_len]);
        d.alpha = if copy_len == 0 && s.alpha == 0 {
            DEFAULT_ALPHA_TAG
        } else {
            s.alpha
        };
        d.last_used_time = 0;
        d.show_time = 0;
    }
    actual_count as i32
}

/// Extension-agnostic, case-insensitive texture index search over `list[..max_entries]`
/// (`GetUITextureIndex`, `GetEffectTextureIndex`, `GetModelTextureIndex`) that **never**
/// mutates `query` or reads negative offsets on empty slots.
///
/// # Safety
///
/// `list` must reference `max_entries` readable `CTextureListInfo` elements and `query`
/// must be either null or a valid NUL-terminated C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_find_tex_index_by_stem(
    list: *const CTextureListInfo,
    max_entries: i32,
    query: *const c_char,
) -> i32 {
    if list.is_null() || query.is_null() || max_entries <= 0 {
        return -1;
    }
    let q_bytes = unsafe { CStr::from_ptr(query).to_bytes() };
    let Some((q_len, q_hash)) = normalized_stem_len_and_hash(q_bytes) else {
        return -1;
    };
    let entries = unsafe { slice::from_raw_parts(list, max_entries as usize) };
    for (idx, item) in entries.iter().enumerate() {
        let nlen = item
            .file_name
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(item.file_name.len());
        let name = &item.file_name[..nlen];
        if let Some((e_len, e_hash)) = normalized_stem_len_and_hash(name)
            && e_hash == q_hash
            && e_len == q_len
            && name[..e_len]
                .iter()
                .zip(&q_bytes[..q_len])
                .all(|(&a, &b)| norm_byte(a) == norm_byte(b))
        {
            return idx as i32;
        }
    }
    -1
}

#[inline]
const fn norm_byte(b: u8) -> u8 {
    if b == b'/' {
        b'\\'
    } else if b >= b'A' && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Returns the required output buffer size (`> 0`) for transcoding a `.wyt` (`is_wys == 0`)
/// or `.wys` (`is_wys != 0`) file of `raw_len` bytes, or `0` if truncated.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_assets_transcoded_tex_size(raw_len: usize, is_wys: i32) -> usize {
    if is_wys == 0 {
        if raw_len < MIN_WYT_BYTES {
            0
        } else {
            (raw_len - 4) + TGA_V2_FOOTER.len()
        }
    } else if raw_len < MIN_WYS_BYTES {
        0
    } else {
        raw_len - 1
    }
}

/// Validates and transcodes a `.wyt` (`is_wys == 0`) or `.wys` (`is_wys != 0`) byte buffer
/// into `out_buf[..out_cap]`, returning the written byte count (`> 0`) or `0` on failure.
///
/// # Safety
///
/// `raw_bytes` must reference `raw_len` readable bytes and `out_buf` `out_cap` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_transcode_texture(
    raw_bytes: *const u8,
    raw_len: usize,
    is_wys: i32,
    out_buf: *mut u8,
    out_cap: usize,
) -> usize {
    if raw_bytes.is_null() || out_buf.is_null() {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(raw_bytes, raw_len) };
    TRANSCODE_BUF.with(|cell| {
        let mut scratch = cell.borrow_mut();
        let ok = if is_wys == 0 {
            transcode_wyt_into(raw, &mut scratch).is_ok()
        } else {
            transcode_wys_into(raw, &mut scratch).is_ok()
        };
        if !ok || scratch.len() > out_cap {
            return 0;
        }
        let dst = unsafe { slice::from_raw_parts_mut(out_buf, scratch.len()) };
        dst.copy_from_slice(&scratch);
        scratch.len()
    })
}

/// Evaluates Direct3D9 `D3DFORMAT`, `ColorKey`, `MipLevels`, and `Filter` for a texture load.
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_assets_eval_tex_policy(
    category: u8,
    is_wys: i32,
    alpha_tag: u8,
    tex_index: i32,
    default_d3d_format: u32,
    supports_hw_dxt: i32,
    force_16bit: i32,
    mip_map_setting: i32,
) -> TextureLoadPolicy {
    evaluate_texture_load_policy(
        TextureCategory::from_u8(category),
        is_wys != 0,
        alpha_tag,
        tex_index,
        DeviceTexCaps {
            default_d3d_format,
            supports_hw_dxt: supports_hw_dxt != 0,
            force_16bit: force_16bit != 0,
            mip_map_setting,
        },
    )
}

/// Parses `UI\UITextureSetList.txt` text bytes into thread-local `UI_ATLAS_CACHE`, returning
/// the total coordinate count (`>= 0`) or `-1` on null input.
///
/// # Safety
///
/// `txt_bytes` must reference `txt_len` readable bytes when `txt_len > 0`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_parse_ui_atlas(txt_bytes: *const u8, txt_len: usize) -> i32 {
    if txt_len > 0 && txt_bytes.is_null() {
        return -1;
    }
    let slice = if txt_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(txt_bytes, txt_len) }
    };
    let text = String::from_utf8_lossy(slice);
    let atlas = UiTextureAtlas::parse_text(&text);
    let total = atlas.total_coords() as i32;
    UI_ATLAS_CACHE.with(|c| *c.borrow_mut() = atlas);
    total
}

/// Queries the coordinate count for `set_index` (`0..600`) in `UI_ATLAS_CACHE`, returning
/// `-1` if `set_index` was not defined in `UITextureSetList.txt`, or `0..=N` if present.
/// When `out_coords` is non-null and `out_cap >= count`, copies the coordinates into `out_coords`.
///
/// # Safety
///
/// If `out_coords` is non-null, it must reference `out_cap` writable `TextureCoordRect` items.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_copy_ui_atlas_set(
    set_index: i32,
    out_coords: *mut TextureCoordRect,
    out_cap: usize,
) -> i32 {
    if set_index < 0 || (set_index as usize) >= MAX_UI_TEXTURE_SETS {
        return -1;
    }
    UI_ATLAS_CACHE.with(|c| {
        let atlas = c.borrow();
        let Some(coords) = atlas.get_set(set_index as usize) else {
            return -1;
        };
        if !out_coords.is_null() && out_cap >= coords.len() && !coords.is_empty() {
            let dst = unsafe { slice::from_raw_parts_mut(out_coords, coords.len()) };
            dst.copy_from_slice(coords);
        }
        coords.len() as i32
    })
}

/// Safe bounds-clipped 32-bit dynamic surface blitter (`TextureManager::GenerateTexture`).
///
/// # Safety
///
/// `src` must reference `src_pitch_elems * params.src_surface_h` readable `u32` pixels and
/// `dst` must reference `dst_pitch_elems * params.dst_surface_h` writable `u32` pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_blit_dynamic_32(
    src: *const u32,
    src_pitch_elems: usize,
    dst: *mut u32,
    dst_pitch_elems: usize,
    params: DynamicBlitParams,
) -> usize {
    if src.is_null() || dst.is_null() {
        return 0;
    }
    let Some(src_len) = src_pitch_elems.checked_mul(params.src_surface_h) else {
        return 0;
    };
    let Some(dst_len) = dst_pitch_elems.checked_mul(params.dst_surface_h) else {
        return 0;
    };
    let s = unsafe { slice::from_raw_parts(src, src_len) };
    let d = unsafe { slice::from_raw_parts_mut(dst, dst_len) };
    blit_dynamic_subrect_32(s, src_pitch_elems, d, dst_pitch_elems, params)
}

/// Safe bounds-clipped 16-bit dynamic surface blitter (`TextureManager::GenerateTexture`).
///
/// # Safety
///
/// `src` must reference `src_pitch_elems * params.src_surface_h` readable `u16` pixels and
/// `dst` must reference `dst_pitch_elems * params.dst_surface_h` writable `u16` pixels.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_assets_blit_dynamic_16(
    src: *const u16,
    src_pitch_elems: usize,
    dst: *mut u16,
    dst_pitch_elems: usize,
    params: DynamicBlitParams,
) -> usize {
    if src.is_null() || dst.is_null() {
        return 0;
    }
    let Some(src_len) = src_pitch_elems.checked_mul(params.src_surface_h) else {
        return 0;
    };
    let Some(dst_len) = dst_pitch_elems.checked_mul(params.dst_surface_h) else {
        return 0;
    };
    let s = unsafe { slice::from_raw_parts(src, src_len) };
    let d = unsafe { slice::from_raw_parts_mut(dst, dst_len) };
    blit_dynamic_subrect_16(s, src_pitch_elems, d, dst_pitch_elems, params)
}
