//! Pure-Rust WAV PCM sound-effect bank, linear resampler, and LRU polyphonic voice pool.
//!
//! Integrates [`tmclient_assets::audio_wav`] (`parse_sound_list`, `scan_wav_chunks`,
//! `select_sound_channel_lru`, `compute_3d_sound_volume_db`, `is_any_channel_playing`,
//! and `MAX_SOUNDLIST = 512`) to decode `8`-bit unsigned and `16`-bit signed LE Microsoft PCM
//! (`5_512..=48_000 Hz`) into `44_100 Hz` stereo `Arc<[f32]>` clips with `1..=32` LRU voices.

#![forbid(unsafe_code)]

use std::io;
use std::sync::Arc;
use tmclient_assets::audio_wav::{
    DSBSTATUS_PLAYING_BIT, DSBVOLUME_MIN, MAX_SOUND_CHANNELS, MAX_SOUNDLIST, clamp_dsound_volume,
    compute_3d_sound_volume_db, is_any_channel_playing, parse_sound_list, scan_wav_chunks, select_sound_channel_lru,
};

use super::{AudioError, DEFAULT_OUTPUT_SAMPLE_RATE, centibels_to_linear_gain, pan_to_stereo_gains};

/// Microsoft uncompressed WAVE PCM format tag (`WAVE_FORMAT_PCM`).
pub const WAVE_FORMAT_PCM_TAG: u16 = 1;
const MAX_RESAMPLED_SFX_FRAMES: u64 = 44_100 * 600;

/// Decoded and resampled stereo `f32` PCM clip cached in [`SfxBank`].
#[derive(Clone, Debug)]
pub struct DecodedPcmClip {
    /// Interleaved stereo samples (`[L0, R0, L1, R1, ...]`) at [`Self::sample_rate`].
    pub samples_lr: Arc<[f32]>,
    /// Number of stereo frames (`samples_lr.len() / 2`).
    pub frame_count: usize,
    /// Target output sample rate in Hertz (`44_100`).
    pub sample_rate: u32,
    /// Original WAV `(channels, sample_rate_hz, bits_per_sample)` metadata.
    pub source_format: (u16, u32, u16),
}

/// Active or idle polyphony channel within a single [`SfxBank`] sound slot (`1..=32`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SfxVoiceChannel {
    /// Whether this channel is currently emitting samples.
    pub playing: bool,
    /// Whether playback wraps back to frame `0` upon reaching `frame_count`.
    pub looped: bool,
    /// Current stereo frame index into [`DecodedPcmClip::samples_lr`].
    pub cursor_frame: usize,
    /// Linear left-channel gain (`volume_gain * pan_left`).
    pub left_gain: f32,
    /// Linear right-channel gain (`volume_gain * pan_right`).
    pub right_gain: f32,
    /// Client timestamp (`ms`) when this channel was most recently triggered.
    pub last_play_ms: u64,
    lru_order_key: u64,
}

#[derive(Clone, Debug, Default)]
struct SfxSlot {
    path: String,
    max_channels: u8,
    present: bool,
    clip: Option<DecodedPcmClip>,
    channels: Vec<SfxVoiceChannel>,
}

/// Decodes an uncompressed RIFF/WAVE PCM byte buffer (`format_tag == 1`, `8`-bit unsigned or
/// `16`-bit signed LE, mono or stereo) and linearly resamples it to `target_sample_rate` stereo `Arc<[f32]>`.
pub fn decode_wav_pcm_to_stereo_f32(wav_bytes: &[u8], target_sample_rate: u32) -> Result<DecodedPcmClip, AudioError> {
    let parsed = scan_wav_chunks(wav_bytes)?;
    let fmt = &parsed.format;
    if fmt.format_tag != WAVE_FORMAT_PCM_TAG
        || !(1..=2).contains(&fmt.channels)
        || !matches!(fmt.bits_per_sample, 8 | 16)
        || !(1_000..=192_000).contains(&fmt.samples_per_sec)
        || !(1_000..=192_000).contains(&target_sample_rate)
    {
        return Err(AudioError::UnsupportedWavFormat {
            format_tag: fmt.format_tag,
            channels: fmt.channels,
            bits_per_sample: fmt.bits_per_sample,
            sample_rate: fmt.samples_per_sec,
        });
    }
    let u8_f = |b: u8| (f32::from(b) - 128.0) / 128.0;
    let i16_f = |pair: [u8; 2]| f32::from(i16::from_le_bytes(pair)) / 32_768.0;
    let end = parsed.data_offset.saturating_add(parsed.data_len).min(wav_bytes.len());
    let pcm = &wav_bytes[parsed.data_offset.min(end)..end];
    let ((c2, _), (c4, _)) = (pcm.as_chunks::<2>(), pcm.as_chunks::<4>());
    let src_lr: Vec<(f32, f32)> = match (fmt.channels, fmt.bits_per_sample) {
        (1, 8) => pcm.iter().map(|&b| (u8_f(b), u8_f(b))).collect(),
        (2, 8) => c2.iter().map(|&[l, r]| (u8_f(l), u8_f(r))).collect(),
        (1, 16) => c2.iter().map(|&c| (i16_f(c), i16_f(c))).collect(),
        _ => c4
            .iter()
            .map(|&[l0, l1, r0, r1]| (i16_f([l0, l1]), i16_f([r0, r1])))
            .collect(),
    };
    let resampled = resample_stereo_linear(&src_lr, fmt.samples_per_sec, target_sample_rate);
    let frame_count = resampled.len() / 2;
    Ok(DecodedPcmClip {
        samples_lr: Arc::from(resampled),
        frame_count,
        sample_rate: target_sample_rate,
        source_format: (fmt.channels, fmt.samples_per_sec, fmt.bits_per_sample),
    })
}

fn resample_stereo_linear(src: &[(f32, f32)], src_rate: u32, dst_rate: u32) -> Vec<f32> {
    if src.is_empty() || src_rate == dst_rate {
        return src.iter().flat_map(|&(l, r)| [l, r]).collect();
    }
    let out_frames =
        (((src.len() as u64) * u64::from(dst_rate)) / u64::from(src_rate)).clamp(1, MAX_RESAMPLED_SFX_FRAMES) as usize;
    let (step, last_idx) = (f64::from(src_rate) / f64::from(dst_rate), src.len() - 1);
    let mut out = Vec::with_capacity(out_frames * 2);
    for out_frame in 0..out_frames {
        let src_pos = (out_frame as f64) * step;
        let idx0 = (src_pos.floor() as usize).min(last_idx);
        let frac = (src_pos - (idx0 as f64)) as f32;
        let (l0, r0) = src.get(idx0).copied().unwrap_or((0.0, 0.0));
        let (l1, r1) = src.get((idx0 + 1).min(last_idx)).copied().unwrap_or((l0, r0));
        out.extend_from_slice(&[l0 + (l1 - l0) * frac, r0 + (r1 - r0) * frac]);
    }
    out
}

/// Computes distance-attenuated 3D DirectSound volume (`[-10_000, 0]` cB), or `None` beyond `max_dist`.
#[must_use]
pub fn attenuate_3d_sfx_volume_cb(
    base_cb: i32,
    listener: [f32; 3],
    emitter: [f32; 3],
    min_d: f32,
    max_d: f32,
) -> Option<i32> {
    let d2 =
        (emitter[0] - listener[0]).powi(2) + (emitter[1] - listener[1]).powi(2) + (emitter[2] - listener[2]).powi(2);
    compute_3d_sound_volume_db(base_cb, d2.sqrt(), min_d, max_d)
}

/// Pure-Rust `512`-slot WAV PCM bank and LRU polyphony mixer (`CSoundManager` replacement).
pub struct SfxBank {
    slots: Vec<SfxSlot>,
    output_sample_rate: u32,
    muted: bool,
    play_seq: u64,
}

impl Default for SfxBank {
    fn default() -> Self {
        Self::new(DEFAULT_OUTPUT_SAMPLE_RATE)
    }
}

impl SfxBank {
    /// Creates an empty `512`-slot [`SfxBank`] resampling clips to `output_sample_rate`.
    #[must_use]
    pub fn new(output_sample_rate: u32) -> Self {
        Self {
            slots: vec![SfxSlot::default(); MAX_SOUNDLIST],
            output_sample_rate: output_sample_rate.max(1_000),
            muted: false,
            play_seq: 0,
        }
    }

    /// Sets global SFX mute state (`CSoundManager::m_bMute`).
    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    /// Returns `true` when global SFX mute is active.
    #[must_use]
    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    /// Parses `SoundList.txt` (`<index> <path> <channels>`) into the `512` sound slots, returning valid slot count.
    pub fn load_sound_list(&mut self, sound_list_txt: &str) -> usize {
        let t = parse_sound_list(sound_list_txt);
        for ((slot, (path, &ch)), &ok) in self
            .slots
            .iter_mut()
            .zip(t.paths.iter().zip(&t.channels))
            .zip(&t.present)
        {
            slot.path.clone_from(path);
            (slot.max_channels, slot.present, slot.clip) = (ch.clamp(1, MAX_SOUND_CHANNELS), ok, None);
            slot.channels = vec![SfxVoiceChannel::default(); usize::from(slot.max_channels)];
        }
        t.valid_count
    }

    /// Decodes `wav_bytes` and registers it directly into `sound_id` with `max_channels` (`1..=32`).
    pub fn register_wav(&mut self, sound_id: usize, max_channels: u8, wav_bytes: &[u8]) -> Result<(), AudioError> {
        let rate = self.output_sample_rate;
        let Some(slot) = self.slots.get_mut(sound_id) else {
            return Err(AudioError::InvalidSoundId(sound_id));
        };
        let cap = max_channels.clamp(1, MAX_SOUND_CHANNELS);
        slot.clip = Some(decode_wav_pcm_to_stereo_f32(wav_bytes, rate)?);
        (slot.max_channels, slot.present) = (cap, true);
        slot.channels = vec![SfxVoiceChannel::default(); usize::from(cap)];
        Ok(())
    }

    /// Decodes `wav_bytes` into an existing `SoundList.txt` slot `sound_id`, preserving its configured channel cap.
    pub fn load_slot_wav(&mut self, sound_id: usize, wav_bytes: &[u8]) -> Result<(), AudioError> {
        let cap = self.slots.get(sound_id).map(|s| s.max_channels.max(1)).unwrap_or(1);
        self.register_wav(sound_id, cap, wav_bytes)
    }

    /// Preloads all `SoundList.txt` entries available from `reader`, returning the count of decoded clips.
    pub fn preload_all_with<R: FnMut(&str) -> io::Result<Vec<u8>>>(&mut self, mut reader: R) -> usize {
        let (rate, mut loaded) = (self.output_sample_rate, 0_usize);
        for slot in self.slots.iter_mut().filter(|s| s.present && !s.path.is_empty()) {
            if let Ok(b) = reader(&slot.path)
                && let Ok(clip) = decode_wav_pcm_to_stereo_f32(&b, rate)
            {
                slot.channels
                    .resize(usize::from(slot.max_channels.max(1)), SfxVoiceChannel::default());
                (slot.clip, loaded) = (Some(clip), loaded + 1);
            }
        }
        loaded
    }

    /// Triggers a one-shot SFX voice on `sound_id` with LRU eviction across `1..=32` channels.
    pub fn play_sfx(&mut self, sound_id: usize, pan: f32, vol_cb: i32, now_ms: u64) -> Option<usize> {
        self.trigger_voice(sound_id, false, pan, vol_cb, now_ms)
    }

    /// Triggers a continuously looped SFX voice on `sound_id`.
    pub fn play_sfx_looped(&mut self, sound_id: usize, pan: f32, vol_cb: i32, now_ms: u64) -> Option<usize> {
        self.trigger_voice(sound_id, true, pan, vol_cb, now_ms)
    }

    fn trigger_voice(&mut self, sound_id: usize, looped: bool, pan: f32, vol_cb: i32, now_ms: u64) -> Option<usize> {
        let slot = self
            .slots
            .get_mut(sound_id)
            .filter(|_| !self.muted && clamp_dsound_volume(vol_cb) > DSBVOLUME_MIN)?;
        if slot.clip.as_ref()?.frame_count == 0 {
            return None;
        }
        let cap = usize::from(slot.max_channels.clamp(1, MAX_SOUND_CHANNELS));
        slot.channels.resize(cap, SfxVoiceChannel::default());
        let mut statuses = [0_u32; MAX_SOUND_CHANNELS as usize];
        let mut ticks = [0_u64; MAX_SOUND_CHANNELS as usize];
        for ((st, tk), ch) in statuses.iter_mut().zip(&mut ticks).zip(&slot.channels) {
            *st = if ch.playing { DSBSTATUS_PLAYING_BIT } else { 0 };
            *tk = ch.lru_order_key;
        }
        let ch_idx = select_sound_channel_lru(&statuses[..cap], &ticks[..cap])?;
        self.play_seq = self.play_seq.wrapping_add(1);
        let (vol_gain, (pan_l, pan_r)) = (centibels_to_linear_gain(vol_cb), pan_to_stereo_gains(pan));
        if let Some(voice) = slot.channels.get_mut(ch_idx) {
            *voice = SfxVoiceChannel {
                playing: true,
                looped,
                cursor_frame: 0,
                left_gain: vol_gain * pan_l,
                right_gain: vol_gain * pan_r,
                last_play_ms: now_ms,
                lru_order_key: (now_ms.min(0x000F_FFFF_FFFF_FFFF) << 12) | (self.play_seq & 0x0FFF),
            };
        }
        Some(ch_idx)
    }

    /// Stops all playing channels of `sound_id`.
    pub fn stop_sound(&mut self, sound_id: usize) {
        if let Some(slot) = self.slots.get_mut(sound_id) {
            for c in &mut slot.channels {
                (c.playing, c.cursor_frame) = (false, 0);
            }
        }
    }

    /// Stops every active voice across all `512` sound slots.
    pub fn stop_all(&mut self) {
        for c in self.slots.iter_mut().flat_map(|s| &mut s.channels) {
            (c.playing, c.cursor_frame) = (false, 0);
        }
    }

    /// Returns `true` if any channel of `sound_id` is actively playing (`CSound::IsSoundPlaying` fix).
    #[must_use]
    pub fn is_sound_playing(&self, sound_id: usize) -> bool {
        let Some(slot) = self.slots.get(sound_id) else {
            return false;
        };
        let mut statuses = [0_u32; MAX_SOUND_CHANNELS as usize];
        let n = slot.channels.len().min(statuses.len());
        for (dst, ch) in statuses.iter_mut().zip(&slot.channels) {
            *dst = if ch.playing { DSBSTATUS_PLAYING_BIT } else { 0 };
        }
        is_any_channel_playing(&statuses[..n])
    }

    /// Returns the total count of active voices currently playing across all slots.
    #[must_use]
    pub fn active_voice_count(&self) -> usize {
        self.slots
            .iter()
            .map(|s| s.channels.iter().filter(|c| c.playing).count())
            .sum()
    }

    /// Inspects the cached [`DecodedPcmClip`] for `sound_id`, if loaded.
    #[must_use]
    pub fn slot_clip(&self, sound_id: usize) -> Option<&DecodedPcmClip> {
        self.slots.get(sound_id)?.clip.as_ref()
    }

    /// Inspects the channel voice array (`1..=32`) of `sound_id`.
    #[must_use]
    pub fn slot_channels(&self, sound_id: usize) -> Option<&[SfxVoiceChannel]> {
        Some(self.slots.get(sound_id)?.channels.as_slice())
    }

    /// Inspects the configured relative WAV path of `sound_id`, if present.
    #[must_use]
    pub fn slot_path(&self, sound_id: usize) -> Option<&str> {
        self.slots.get(sound_id).filter(|s| s.present).map(|s| s.path.as_str())
    }

    /// Mixes all active SFX voices additively into interleaved stereo `out_lr` (`[L, R, ...]`).
    pub fn mix_into_stereo(&mut self, out_lr: &mut [f32], master_gain: f32) {
        let (out_frames, _) = out_lr.as_chunks_mut::<2>();
        for slot in &mut self.slots {
            let Some(clip) = slot.clip.as_ref() else { continue };
            let (clip_frames, _) = clip.samples_lr.as_chunks::<2>();
            for ch in slot.channels.iter_mut().filter(|c| c.playing) {
                let (lg, rg) = (ch.left_gain * master_gain, ch.right_gain * master_gain);
                for [out_l, out_r] in out_frames.iter_mut() {
                    if let Some(&[src_l, src_r]) = clip_frames.get(ch.cursor_frame) {
                        *out_l += src_l * lg;
                        *out_r += src_r * rg;
                    }
                    ch.cursor_frame += 1;
                    if ch.cursor_frame >= clip.frame_count {
                        ch.cursor_frame = 0;
                        if !ch.looped {
                            ch.playing = false;
                            break;
                        }
                    }
                }
            }
        }
    }
}
