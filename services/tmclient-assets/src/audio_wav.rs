//! Safe RIFF/WAVE chunk scanner (`fmt `, `data` chunk finder replacing raw pointer arithmetic in
//! `CWaveFile` / `dsutil.cpp`), PCM buffer filler, DirectSound LRU/3D channel selector, and
//! bounds-checked `SoundList.txt` parser (`CSoundManager::Initialize`).
//!
//! ## Latent C++ Bugs Fixed (`dsutil.cpp`)
//! 1. **Heap corruption UB (`dsutil.cpp:185, 370, 390`)**: `CSound` allocated `new IDirectSoundBuffer*[4 * dwNumBuffers]`
//!    (`new[]` with 4x 32-bit pointer over-allocation) and freed it with scalar `SAFE_DELETE` (`delete`).
//! 2. **Always-false playback check (`dsutil.cpp:580`)**: `CSound::IsSoundPlaying` computed
//!    `((dwStatus % 1) != 0)` instead of `(dwStatus & DSBSTATUS_PLAYING) != 0`, always returning `0`
//!    and causing `TMHouse` waterfalls/fountains to restart sounds every rendered frame.
//! 3. **`WAVEFORMATEX` heap buffer overflow (`dsutil.cpp:766-770`)**: `CWaveFile::ReadMMIO` allocated
//!    an 18-byte `tWAVEFORMATEX` and read up to `65535` `cbExtraBytes` past `&m_pwfx[1]`.
//! 4. **Unbounded `fscanf("%s")` stack/member overflow (`dsutil.cpp:66`)**: `SoundList.txt` paths
//!    are now strictly bounded to `<= 255` bytes (`szFileName[256]`) and `1..=32` channels.

use crate::error::AssetError;

/// Little-endian `"RIFF"` container magic (`0x4646_4952`).
pub const RIFF_FOURCC: u32 = 0x4646_4952;
/// Little-endian `"WAVE"` form type (`0x4556_4157`).
pub const WAVE_FOURCC: u32 = 0x4556_4157;
/// Little-endian `"fmt "` chunk ID (`0x2074_6D66`).
pub const FMT_FOURCC: u32 = 0x2074_6D66;
/// Little-endian `"data"` chunk ID (`0x6174_6164`).
pub const DATA_FOURCC: u32 = 0x6174_6164;
/// Maximum `SoundList.txt` table capacity (`MAX_SOUNDLIST` in `dsutil.h`).
pub const MAX_SOUNDLIST: usize = 512;
/// Maximum NUL-terminated path bytes (`szFileName[256]` minus NUL).
pub const MAX_SOUND_PATH_BYTES: usize = 255;
/// Maximum duplicate DirectSound channels per sound effect.
pub const MAX_SOUND_CHANNELS: u8 = 32;
/// DirectSound `DSBSTATUS_PLAYING` status bit (`0x0000_0001`).
pub const DSBSTATUS_PLAYING_BIT: u32 = 0x01;
/// Minimum DirectSound attenuation in hundredths of a decibel (`DSBVOLUME_MIN`).
pub const DSBVOLUME_MIN: i32 = -10_000;
/// Maximum DirectSound attenuation in hundredths of a decibel (`DSBVOLUME_MAX`).
pub const DSBVOLUME_MAX: i32 = 0;

/// Validated RIFF `WAVEFORMATEX` header parsed without raw pointer casts or heap over-writes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WavFormatHeader {
    pub format_tag: u16,
    pub channels: u16,
    pub samples_per_sec: u32,
    pub avg_bytes_per_sec: u32,
    pub block_align: u16,
    pub bits_per_sample: u16,
    /// Optional codec-specific extra format bytes (capped safely within the `fmt ` chunk).
    pub extra_bytes: Vec<u8>,
}

/// Bounds-checked RIFF/WAVE scan result indexing the PCM/compressed `data` payload slice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParsedWavSlice {
    pub format: WavFormatHeader,
    pub data_offset: usize,
    pub data_len: usize,
}

/// Scans a RIFF/WAVE byte buffer for `fmt ` and `data` sub-chunks with strict bounds & odd-pad checks.
///
/// # Examples
/// ```
/// use tmclient_assets::audio_wav::scan_wav_chunks;
///
/// let mut wav = Vec::new();
/// wav.extend_from_slice(b"RIFF");
/// wav.extend_from_slice(&40_u32.to_le_bytes());
/// wav.extend_from_slice(b"WAVEfmt ");
/// wav.extend_from_slice(&16_u32.to_le_bytes());
/// wav.extend_from_slice(&1_u16.to_le_bytes()); // PCM
/// wav.extend_from_slice(&2_u16.to_le_bytes()); // stereo
/// wav.extend_from_slice(&44100_u32.to_le_bytes());
/// wav.extend_from_slice(&176400_u32.to_le_bytes());
/// wav.extend_from_slice(&4_u16.to_le_bytes());
/// wav.extend_from_slice(&16_u16.to_le_bytes());
/// wav.extend_from_slice(b"data");
/// wav.extend_from_slice(&4_u32.to_le_bytes());
/// wav.extend_from_slice(&[1, 2, 3, 4]);
///
/// let parsed = scan_wav_chunks(&wav).unwrap();
/// assert_eq!((parsed.format.channels, parsed.data_offset, parsed.data_len), (2, 44, 4));
/// ```
pub fn scan_wav_chunks(bytes: &[u8]) -> Result<ParsedWavSlice, AssetError> {
    if bytes.len() < 12 {
        return Err(AssetError::Truncated {
            context: "RIFF/WAVE outer header",
            needed: 12,
            available: bytes.len(),
        });
    }
    let riff_id = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let riff_sz = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let form_id = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    if riff_id != RIFF_FOURCC || form_id != WAVE_FOURCC {
        return Err(AssetError::InvalidHeader {
            reason: "missing RIFF/WAVE magic fourcc",
        });
    }
    let riff_limit = 8_usize.saturating_add(riff_sz).min(bytes.len());
    let mut pos = 12_usize;
    let mut fmt_opt: Option<WavFormatHeader> = None;
    let mut data_span: Option<(usize, usize)> = None;

    while pos.saturating_add(8) <= riff_limit {
        let cid = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        let csz = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]]) as usize;
        let payload_start = pos + 8;
        let Some(payload_end) = payload_start.checked_add(csz) else {
            return Err(AssetError::InvalidHeader {
                reason: "WAV sub-chunk size overflow",
            });
        };
        if cid == FMT_FOURCC {
            if csz < 16 || payload_end > riff_limit {
                return Err(AssetError::Truncated {
                    context: "WAV fmt chunk",
                    needed: payload_start.saturating_add(csz.max(16)),
                    available: riff_limit,
                });
            }
            let fb = &bytes[payload_start..payload_end];
            let format_tag = u16::from_le_bytes([fb[0], fb[1]]);
            let channels = u16::from_le_bytes([fb[2], fb[3]]);
            let samples_per_sec = u32::from_le_bytes([fb[4], fb[5], fb[6], fb[7]]);
            let avg_bytes_per_sec = u32::from_le_bytes([fb[8], fb[9], fb[10], fb[11]]);
            let block_align = u16::from_le_bytes([fb[12], fb[13]]);
            let bits_per_sample = u16::from_le_bytes([fb[14], fb[15]]);
            if channels == 0 || samples_per_sec == 0 {
                return Err(AssetError::InvalidHeader {
                    reason: "WAV fmt has zero channels or sample rate",
                });
            }
            let extra_bytes = if format_tag != 1 && fb.len() >= 18 {
                let cb = (u16::from_le_bytes([fb[16], fb[17]]) as usize).min(4096);
                if 18 + cb > fb.len() {
                    return Err(AssetError::Truncated {
                        context: "WAV fmt cbSize extra payload",
                        needed: 18 + cb,
                        available: fb.len(),
                    });
                }
                fb[18..18 + cb].to_vec()
            } else {
                Vec::new()
            };
            fmt_opt = Some(WavFormatHeader {
                format_tag,
                channels,
                samples_per_sec,
                avg_bytes_per_sec,
                block_align,
                bits_per_sample,
                extra_bytes,
            });
        } else if cid == DATA_FOURCC {
            let clamped_end = payload_end.min(riff_limit);
            data_span = Some((payload_start, clamped_end.saturating_sub(payload_start)));
            if fmt_opt.is_some() {
                break;
            }
        }
        let padded = csz.saturating_add(csz & 1);
        let Some(next_pos) = payload_start.checked_add(padded) else {
            break;
        };
        if next_pos <= pos {
            break;
        }
        pos = next_pos;
    }

    let format = fmt_opt.ok_or(AssetError::InvalidHeader {
        reason: "WAV missing fmt chunk",
    })?;
    let (data_offset, data_len) = data_span.ok_or(AssetError::InvalidHeader {
        reason: "WAV missing data chunk",
    })?;
    Ok(ParsedWavSlice {
        format,
        data_offset,
        data_len,
    })
}

/// Fills `dst` with PCM audio from `wav_bytes[parsed.data_offset..]` (`CSound::FillBufferWithSound`),
/// either repeating looped samples or padding trailing bytes with format-appropriate silence (`0x80` for 8-bit, `0x00` otherwise).
pub fn fill_wav_pcm_buffer(wav_bytes: &[u8], parsed: &ParsedWavSlice, dst: &mut [u8], repeat_loop: bool) -> usize {
    let silence = if parsed.format.bits_per_sample == 8 { 0x80 } else { 0x00 };
    let end = parsed.data_offset.saturating_add(parsed.data_len).min(wav_bytes.len());
    let src = if parsed.data_offset <= end {
        &wav_bytes[parsed.data_offset..end]
    } else {
        &[]
    };
    if src.is_empty() || dst.is_empty() {
        dst.fill(silence);
        return 0;
    }
    if !repeat_loop {
        let n = src.len().min(dst.len());
        dst[..n].copy_from_slice(&src[..n]);
        dst[n..].fill(silence);
        return n;
    }
    let mut written = 0_usize;
    while written < dst.len() {
        let step = src.len().min(dst.len() - written);
        dst[written..written + step].copy_from_slice(&src[..step]);
        written += step;
    }
    written
}

/// Clamps a DirectSound volume value into `[DSBVOLUME_MIN, DSBVOLUME_MAX]` (`[-10000, 0]`).
#[inline]
#[must_use]
pub fn clamp_dsound_volume(vol: i32) -> i32 {
    vol.clamp(DSBVOLUME_MIN, DSBVOLUME_MAX)
}

/// Checks whether any duplicate channel is actively playing (`(status & 1) != 0`, fixing `dsutil.cpp:580` `dwStatus % 1`).
///
/// # Examples
/// ```
/// use tmclient_assets::audio_wav::is_any_channel_playing;
///
/// assert!(!is_any_channel_playing(&[0, 2, 4]));
/// assert!(is_any_channel_playing(&[0, 1, 0]));
/// ```
#[inline]
#[must_use]
pub fn is_any_channel_playing(statuses: &[u32]) -> bool {
    statuses.iter().any(|&s| (s & DSBSTATUS_PLAYING_BIT) != 0)
}

/// Selects the first free DirectSound channel (`(status & 1) == 0`), falling back to deterministic
/// Least-Recently-Used (`min(last_play_ticks)`) eviction when all channels are busy (`CSound::GetFreeBuffer`).
#[must_use]
pub fn select_sound_channel_lru(statuses: &[u32], last_play_ticks: &[u64]) -> Option<usize> {
    if statuses.is_empty() {
        return None;
    }
    if let Some((idx, _)) = statuses
        .iter()
        .enumerate()
        .find(|&(_, &s)| (s & DSBSTATUS_PLAYING_BIT) == 0)
    {
        return Some(idx);
    }
    let mut best_idx = 0_usize;
    let mut best_tick = last_play_ticks.first().copied().unwrap_or(0);
    for (i, &tick) in last_play_ticks.iter().enumerate().take(statuses.len()).skip(1) {
        if tick < best_tick {
            best_tick = tick;
            best_idx = i;
        }
    }
    Some(best_idx)
}

/// Computes distance-attenuated 3D DirectSound volume in `[-10000, 0]`, returning `None` when culled beyond `max_dist`.
#[must_use]
pub fn compute_3d_sound_volume_db(base_vol: i32, dist: f32, min_dist: f32, max_dist: f32) -> Option<i32> {
    let base = clamp_dsound_volume(base_vol);
    if base <= DSBVOLUME_MIN || dist > max_dist || max_dist <= 0.0 {
        return None;
    }
    if dist <= min_dist || max_dist <= min_dist {
        return Some(base);
    }
    let t = ((dist - min_dist) / (max_dist - min_dist)).clamp(0.0, 1.0);
    let atten = (base as f32) - (t * 5_000.0);
    Some(clamp_dsound_volume(atten as i32))
}

/// Struct-of-Arrays representation of `SoundList.txt` (`512` sound slots, `CSoundManager::m_stSoundDataList`).
#[derive(Clone, Debug)]
pub struct SoundListTableSoA {
    pub paths: Vec<String>,
    pub channels: [u8; MAX_SOUNDLIST],
    pub present: [bool; MAX_SOUNDLIST],
    pub valid_count: usize,
}

impl Default for SoundListTableSoA {
    fn default() -> Self {
        Self {
            paths: vec![String::new(); MAX_SOUNDLIST],
            channels: [1; MAX_SOUNDLIST],
            present: [false; MAX_SOUNDLIST],
            valid_count: 0,
        }
    }
}

/// Safely parses `SoundList.txt` triples (`<index> <path> <channels>`) without `fscanf("%s")` buffer overflows.
#[must_use]
pub fn parse_sound_list(text: &str) -> SoundListTableSoA {
    let mut table = SoundListTableSoA::default();
    let mut toks = text.split_ascii_whitespace();
    while let Some(idx_tok) = toks.next() {
        let Ok(idx) = idx_tok.parse::<i32>() else {
            continue;
        };
        let (Some(path_tok), Some(ch_tok)) = (toks.next(), toks.next()) else {
            break;
        };
        if idx <= 0 || (idx as usize) >= MAX_SOUNDLIST || path_tok.len() > MAX_SOUND_PATH_BYTES {
            continue;
        }
        let Ok(raw_ch) = ch_tok.parse::<i32>() else {
            break;
        };
        let slot = idx as usize;
        if !table.present[slot] {
            table.valid_count += 1;
        }
        table.paths[slot].clear();
        table.paths[slot].push_str(path_tok);
        table.channels[slot] = raw_ch.clamp(1, i32::from(MAX_SOUND_CHANNELS)) as u8;
        table.present[slot] = true;
    }
    table
}
