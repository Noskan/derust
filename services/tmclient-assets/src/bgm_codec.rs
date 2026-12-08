//! Safe BGM `.mp3`/`.wma` <-> `.bon` path resolver, 170-byte chunked rolling byte decoder
//! (`ConvertBGM` in `DirShow.cpp`), 15-slot BGM track table, and DirectShow SFX channel ring.
//!
//! ## Critical Latent C++ Bug Fixed (`DirShow.cpp:57-61`)
//! Legacy `ConvertBGM(const char* szFileName)` executed:
//! ```text
//! sprintf_s(szTemp, szFileName);                     // 1. Format-string vulnerability + MAX_PATH overflow
//! sprintf_s((char*)szTemp[nLenF + 3], 256, "bon");   // 2. +3 past NUL stack over-read + char->char* SIGSEGV!
//! ```
//! Indexing `szTemp[nLenF + 3]` read 3 bytes past the NUL terminator instead of `&szTemp[nLenF - 3]`,
//! and casting the `char` byte value to `(char*)` caused an immediate Access Violation crash whenever
//! dynamic tracks `13` or `14` triggered `ConvertBGM`. [`resolve_bgm_bon_path`] performs bounds-checked
//! extension replacement in Safe Rust without format strings, stack over-reads, or pointer casts.

use crate::error::AssetError;
use crate::object_mask::OBJECT_MASK_ENC_KEYS;

/// Number of BGM slots in `DS_SOUND_MANAGER::m_szMusicPathOrigin[15]` (`DirShow.h:79-80`).
pub const BGM_TRACK_COUNT: usize = 15;
/// Maximum safe NUL-terminated path byte length (`255` chars + NUL <= `256` / `MAX_PATH = 260`).
pub const MAX_BGM_PATH_LEN: usize = 255;
/// Exact 170-byte rolling cipher key (`byte_801BB0` in `DirShow.cpp:45-55`).
pub const BGM_BON_KEY: [u8; 170] = OBJECT_MASK_ENC_KEYS;

/// Default 15-track BGM table matching `DS_SOUND_MANAGER::m_szMusicPathOrigin` (`DirShow.cpp:7-23`).
pub const DEFAULT_BGM_TRACKS: [&str; BGM_TRACK_COUNT] = [
    "music\\login.mp3",
    "music\\town01.mp3",
    "music\\field01.mp3",
    "music\\town02.mp3",
    "music\\field02.mp3",
    "music\\dungeon01.mp3",
    "music\\kingdom.mp3",
    "music\\dungeon02.mp3",
    "music\\town03.mp3",
    "music\\field03.mp3",
    "music\\CastleWar.mp3",
    "music\\kepra.mp3",
    "music\\khepraBoss.mp3",
    "",
    "",
];

fn split_verified_stem(path: &str) -> Result<&str, AssetError> {
    if path.is_empty() || path.len() > MAX_BGM_PATH_LEN || path.as_bytes().contains(&0) {
        return Err(AssetError::InvalidHeader {
            reason: "BGM path empty, contains interior NUL, or exceeds 255 bytes",
        });
    }
    let last_sep = path.rfind(['\\', '/']).map_or(0, |idx| idx + 1);
    let Some(dot_rel) = path[last_sep..].rfind('.') else {
        return Err(AssetError::InvalidHeader {
            reason: "BGM path missing file extension",
        });
    };
    let dot_idx = last_sep + dot_rel;
    if dot_idx == last_sep || dot_idx + 1 >= path.len() {
        return Err(AssetError::InvalidHeader {
            reason: "BGM path has empty stem or empty extension",
        });
    }
    Ok(&path[..dot_idx])
}

/// Safely replaces a BGM track extension (`.mp3`, `.wma`, etc.) with `.bon` without stack over-read or crash.
///
/// # Examples
/// ```
/// use tmclient_assets::bgm_codec::resolve_bgm_bon_path;
///
/// assert_eq!(resolve_bgm_bon_path("music\\event%s13.mp3").unwrap(), "music\\event%s13.bon");
/// assert_eq!(resolve_bgm_bon_path("music/boss14.WMA").unwrap(), "music/boss14.bon");
/// assert!(resolve_bgm_bon_path("no_extension").is_err());
/// ```
pub fn resolve_bgm_bon_path(media_path: &str) -> Result<String, AssetError> {
    let stem = split_verified_stem(media_path)?;
    if stem.len() + 4 > MAX_BGM_PATH_LEN {
        return Err(AssetError::InvalidHeader {
            reason: "resolved .bon BGM path exceeds 255 bytes",
        });
    }
    let mut out = String::with_capacity(stem.len() + 4);
    out.push_str(stem);
    out.push_str(".bon");
    Ok(out)
}

/// Safely replaces a `.bon` BGM container extension with `target_ext` (e.g. `"mp3"` or `"wma"`).
pub fn resolve_bgm_media_path(bon_path: &str, target_ext: &str) -> Result<String, AssetError> {
    let stem = split_verified_stem(bon_path)?;
    let ext = target_ext.strip_prefix('.').unwrap_or(target_ext);
    if ext.is_empty()
        || !ext.bytes().all(|b| b.is_ascii_alphanumeric())
        || stem.len() + 1 + ext.len() > MAX_BGM_PATH_LEN
    {
        return Err(AssetError::InvalidHeader {
            reason: "invalid or overlong target BGM media extension",
        });
    }
    let mut out = String::with_capacity(stem.len() + 1 + ext.len());
    out.push_str(stem);
    out.push('.');
    out.push_str(ext);
    Ok(out)
}

/// Scalar reference `ConvertBGM` rolling byte decoder (`buf[i] -= BGM_BON_KEY[i % 170]`).
#[inline]
pub fn decode_bgm_bon_scalar(buf: &mut [u8]) {
    for (i, byte) in buf.iter_mut().enumerate() {
        *byte = byte.wrapping_sub(BGM_BON_KEY[i % BGM_BON_KEY.len()]);
    }
}

/// Fast 170-byte chunked SIMD-auto-vectorized `ConvertBGM` rolling decoder (`0` `% 170` divisions).
///
/// # Examples
/// ```
/// use tmclient_assets::bgm_codec::{decode_bgm_bon_in_place, encode_bgm_bon_in_place};
///
/// let plain = b"ID3-WYD-BGM-Audio-Payload-Across-170-Byte-Boundaries!".to_vec();
/// let mut buf = plain.clone();
/// encode_bgm_bon_in_place(&mut buf);
/// assert_ne!(buf, plain);
/// decode_bgm_bon_in_place(&mut buf);
/// assert_eq!(buf, plain);
/// ```
#[inline]
pub fn decode_bgm_bon_in_place(buf: &mut [u8]) {
    let (chunks, rem) = buf.as_chunks_mut::<170>();
    for block in chunks {
        for (b, &k) in block.iter_mut().zip(&BGM_BON_KEY) {
            *b = b.wrapping_sub(k);
        }
    }
    for (b, &k) in rem.iter_mut().zip(&BGM_BON_KEY) {
        *b = b.wrapping_sub(k);
    }
}

/// Inverse 170-byte chunked BGM `.bon` encoder (`buf[i] += BGM_BON_KEY[i % 170]`).
pub fn encode_bgm_bon_in_place(buf: &mut [u8]) {
    let (chunks, rem) = buf.as_chunks_mut::<170>();
    for block in chunks {
        for (b, &k) in block.iter_mut().zip(&BGM_BON_KEY) {
            *b = b.wrapping_add(k);
        }
    }
    for (b, &k) in rem.iter_mut().zip(&BGM_BON_KEY) {
        *b = b.wrapping_add(k);
    }
}

/// Returns `true` when `track_index` is a dynamic slot (`13` or `14`) requiring `.bon` decoding (`DirShow.cpp:355-358`).
#[inline]
#[must_use]
pub const fn requires_dynamic_bgm_convert(track_index: i32) -> bool {
    track_index == 13 || track_index == 14
}

/// Safe 15-track BGM table managing default (`m_szMusicPathOrigin`) and override (`m_szMusicPath`) slots.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BgmTrackTable {
    pub origin_paths: [String; BGM_TRACK_COUNT],
    pub custom_paths: [String; BGM_TRACK_COUNT],
}

impl Default for BgmTrackTable {
    fn default() -> Self {
        Self {
            origin_paths: DEFAULT_BGM_TRACKS.map(str::to_owned),
            custom_paths: DEFAULT_BGM_TRACKS.map(str::to_owned),
        }
    }
}

impl BgmTrackTable {
    /// Updates dynamic slot `index` (`0..15`) if `path` fits within `MAX_BGM_PATH_LEN`.
    pub fn set_slot(&mut self, index: usize, origin: &str, custom: &str) -> bool {
        if index >= BGM_TRACK_COUNT || origin.len() > MAX_BGM_PATH_LEN || custom.len() > MAX_BGM_PATH_LEN {
            return false;
        }
        self.origin_paths[index].clear();
        self.origin_paths[index].push_str(origin);
        self.custom_paths[index].clear();
        self.custom_paths[index].push_str(custom);
        true
    }

    /// Resolves `(chosen_path, should_convert_bon)` for `PlayMusic` / `PlayMusic2` (`DirShow.cpp:347-393`).
    #[must_use]
    pub fn resolve_play_track(&self, track_index: i32, custom_file_exists: bool) -> Option<(&str, bool)> {
        if !(0..BGM_TRACK_COUNT as i32).contains(&track_index) {
            return None;
        }
        let idx = track_index as usize;
        let chosen = if custom_file_exists && !self.custom_paths[idx].is_empty() {
            self.custom_paths[idx].as_str()
        } else {
            self.origin_paths[idx].as_str()
        };
        (!chosen.is_empty()).then_some((chosen, requires_dynamic_bgm_convert(track_index)))
    }
}

/// Selects the DirectShow graph channel `(play_channel, next_cur_channel)` (`DS_SOUND_MANAGER::PlaySoundA`).
#[must_use]
pub fn select_directshow_channel(bgm_flag: bool, channel_num: i32, cur_channel: i32) -> Option<(usize, i32)> {
    if channel_num < 1 {
        return None;
    }
    if bgm_flag {
        return Some((0, cur_channel.clamp(1, channel_num.max(1))));
    }
    if channel_num < 2 {
        return None;
    }
    let play = cur_channel.clamp(1, channel_num - 1);
    let next = if play + 1 >= channel_num { 1 } else { play + 1 };
    Some((play as usize, next))
}
