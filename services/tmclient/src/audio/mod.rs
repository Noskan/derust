//! Pure-Rust deterministic audio subsystem for `services/tmclient` (**Wave 15 Part B**).
//!
//! Replaces Win32 DirectSound8 (`CSoundManager`) and DirectShow (`DS_SOUND_MANAGER`) with a
//! `#![forbid(unsafe_code)]`, zero-C-dependency stereo `f32` mixer (`alsa-sys` not required)
//! combining [`SfxBank`], [`BgmController`], and [`AudioEngine::mix_stereo_interleaved`].

#![forbid(unsafe_code)]

use core::fmt;
use tmclient_assets::audio_wav::{DSBVOLUME_MAX, DSBVOLUME_MIN};
use tmclient_assets::error::AssetError;

pub mod bgm_player;
pub mod desktop_sink;
pub mod sfx_bank;

pub use bgm_player::{BgmController, BgmStreamSink, bgm_track_rel_path};
pub use desktop_sink::{DesktopAudioOutput, DesktopBgmSink};
pub use sfx_bank::{
    DecodedPcmClip, SfxBank, SfxVoiceChannel, attenuate_3d_sfx_volume_cb, decode_wav_pcm_to_stereo_f32,
};

/// Default interleaved stereo output sample rate in Hertz (`44.1 kHz`).
pub const DEFAULT_OUTPUT_SAMPLE_RATE: u32 = 44_100;
/// Minimum nominal WAV PCM sample rate verified in WYD `sound/*.wav` (`5,512 Hz`).
pub const MIN_NOMINAL_WAV_SAMPLE_RATE: u32 = 5_512;
/// Maximum nominal WAV PCM sample rate (`48,000 Hz`).
pub const MAX_NOMINAL_WAV_SAMPLE_RATE: u32 = 48_000;

/// Structured errors returned by the `services/tmclient` audio engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioError {
    /// Underlying RIFF/WAVE or `.bon` header validation error from `tmclient-assets`.
    Asset(AssetError),
    /// RIFF/WAVE stream uses a non-PCM codec, unsupported bit depth, channel count, or sample rate.
    UnsupportedWavFormat {
        /// `WAVEFORMATEX::wFormatTag` (`1` = Microsoft PCM).
        format_tag: u16,
        /// Channel count (`1` = mono, `2` = stereo).
        channels: u16,
        /// Bits per sample (`8` or `16`).
        bits_per_sample: u16,
        /// Source sample rate in Hertz.
        sample_rate: u32,
    },
    /// Sound effect slot index exceeded `0..MAX_SOUNDLIST` (`512`).
    InvalidSoundId(usize),
    /// BGM track index was outside `0..15`.
    InvalidTrackIndex(i32),
    /// Requested BGM slot (`0..15`) has an empty media path.
    EmptyTrackSlot(usize),
    /// Asset file read failed during on-demand WAV or BGM loading.
    Io {
        /// Requested relative asset path.
        path: String,
        /// Human-readable I/O failure description.
        message: String,
    },
}

impl fmt::Display for AudioError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asset(err) => write!(f, "audio asset parse error: {err}"),
            Self::UnsupportedWavFormat {
                format_tag,
                channels,
                bits_per_sample,
                sample_rate,
            } => write!(
                f,
                "unsupported WAV format (tag={format_tag}, channels={channels}, bits={bits_per_sample}, rate={sample_rate} Hz)"
            ),
            Self::InvalidSoundId(id) => write!(f, "SFX sound_id {id} outside 0..512"),
            Self::InvalidTrackIndex(idx) => write!(f, "BGM track index {idx} outside 0..15"),
            Self::EmptyTrackSlot(slot) => write!(f, "BGM track slot {slot} has no configured media path"),
            Self::Io { path, message } => write!(f, "failed reading audio asset '{path}': {message}"),
        }
    }
}

impl std::error::Error for AudioError {}

impl From<AssetError> for AudioError {
    fn from(value: AssetError) -> Self {
        Self::Asset(value)
    }
}

impl AudioError {
    pub(crate) fn io(path: impl Into<String>, err: &std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            message: err.to_string(),
        }
    }
}

/// Converts DirectSound attenuation in centibels (`[-10_000, 0]`) into linear gain `0.0..=1.0`.
///
/// Maps `<= -10_000` to `0.0`, `>= 0` to `1.0`, and intermediate values to `10^(vol_cb / 2000.0)`.
#[inline]
#[must_use]
pub fn centibels_to_linear_gain(vol_cb: i32) -> f32 {
    if vol_cb <= DSBVOLUME_MIN {
        0.0
    } else if vol_cb >= DSBVOLUME_MAX {
        1.0
    } else {
        10.0_f32.powf((vol_cb as f32) / 2_000.0)
    }
}

/// Converts normalized stereo balance `pan` (`-1.0` = hard left, `0.0` = center, `+1.0` = hard right)
/// into `(left_gain, right_gain)` multipliers preserving unity `(1.0, 1.0)` at center.
#[inline]
#[must_use]
pub fn pan_to_stereo_gains(pan: f32) -> (f32, f32) {
    let p = if pan.is_finite() { pan.clamp(-1.0, 1.0) } else { 0.0 };
    ((1.0 - p).clamp(0.0, 1.0), (1.0 + p).clamp(0.0, 1.0))
}

/// Converts DirectSound pan attenuation in centibels (`[-10_000, 10_000]`) into normalized `[-1.0, 1.0]`.
#[inline]
#[must_use]
pub fn dsound_pan_cb_to_balance(pan_cb: i32) -> f32 {
    if pan_cb == 0 {
        0.0
    } else if pan_cb < 0 {
        -(1.0 - centibels_to_linear_gain(pan_cb))
    } else {
        1.0 - centibels_to_linear_gain(-pan_cb)
    }
}

/// Runtime configuration for [`AudioEngine`] (`Config.bin` sound/music toggles, master gains, and sample rate).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioConfig {
    /// Whether sound effects (`SfxBank`) are enabled.
    pub sfx_enabled: bool,
    /// Whether background music (`BgmController`) is enabled.
    pub bgm_enabled: bool,
    /// Master linear gain (`0.0..=1.0`) applied to mixed SFX voices.
    pub sfx_gain: f32,
    /// Master linear gain (`0.0..=1.0`) applied to BGM playback.
    pub bgm_gain: f32,
    /// Output mixer sample rate in Hertz (defaults to [`DEFAULT_OUTPUT_SAMPLE_RATE`] = `44_100`).
    pub output_sample_rate: u32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            sfx_enabled: true,
            bgm_enabled: true,
            sfx_gain: 1.0,
            bgm_gain: 1.0,
            output_sample_rate: DEFAULT_OUTPUT_SAMPLE_RATE,
        }
    }
}

impl AudioConfig {
    /// Builds an [`AudioConfig`] from DirectSound centibel volumes (`[-10_000, 0]`).
    #[must_use]
    pub fn from_centibels(sfx_enabled: bool, bgm_enabled: bool, sfx_vol_cb: i32, bgm_vol_cb: i32) -> Self {
        Self {
            sfx_enabled,
            bgm_enabled,
            sfx_gain: centibels_to_linear_gain(sfx_vol_cb),
            bgm_gain: centibels_to_linear_gain(bgm_vol_cb),
            output_sample_rate: DEFAULT_OUTPUT_SAMPLE_RATE,
        }
    }
}

/// Top-level Pure-Rust client audio coordinator combining [`SfxBank`], [`BgmController`],
/// and deterministic interleaved stereo mixing (`[L0, R0, L1, R1, ...]`).
pub struct AudioEngine {
    config: AudioConfig,
    sfx: SfxBank,
    bgm: BgmController,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new(AudioConfig::default())
    }
}

impl AudioEngine {
    /// Creates a new [`AudioEngine`] initialized with `config`.
    #[must_use]
    pub fn new(config: AudioConfig) -> Self {
        let rate = config.output_sample_rate.max(1_000);
        let mut sfx = SfxBank::new(rate);
        sfx.set_muted(!config.sfx_enabled);
        let mut bgm = BgmController::new();
        bgm.set_gain(config.bgm_gain);
        bgm.set_enabled(config.bgm_enabled);
        Self {
            config: AudioConfig {
                output_sample_rate: rate,
                ..config
            },
            sfx,
            bgm,
        }
    }

    /// Returns the active [`AudioConfig`].
    #[must_use]
    pub const fn config(&self) -> &AudioConfig {
        &self.config
    }

    /// Updates [`AudioConfig`], propagating mute/enable flags and gains to [`SfxBank`] and [`BgmController`].
    pub fn set_config(&mut self, config: AudioConfig) {
        self.config.sfx_enabled = config.sfx_enabled;
        self.config.bgm_enabled = config.bgm_enabled;
        self.config.sfx_gain = config.sfx_gain.clamp(0.0, 1.0);
        self.config.bgm_gain = config.bgm_gain.clamp(0.0, 1.0);
        self.sfx.set_muted(!config.sfx_enabled);
        if !config.sfx_enabled {
            self.sfx.stop_all();
        }
        self.bgm.set_gain(self.config.bgm_gain);
        self.bgm.set_enabled(config.bgm_enabled);
    }

    /// Enables or disables SFX playback, stopping active SFX voices when disabled.
    pub fn set_sfx_enabled(&mut self, enabled: bool) {
        self.config.sfx_enabled = enabled;
        self.sfx.set_muted(!enabled);
        if !enabled {
            self.sfx.stop_all();
        }
    }

    /// Enables or disables BGM playback, stopping active BGM track when disabled.
    pub fn set_bgm_enabled(&mut self, enabled: bool) {
        self.config.bgm_enabled = enabled;
        self.bgm.set_enabled(enabled);
    }

    /// Updates master SFX gain from DirectSound centibels (`[-10_000, 0]`).
    pub fn set_sfx_volume_cb(&mut self, vol_cb: i32) {
        self.config.sfx_gain = centibels_to_linear_gain(vol_cb);
    }

    /// Updates master BGM gain from DirectSound centibels (`[-10_000, 0]`).
    pub fn set_bgm_volume_cb(&mut self, vol_cb: i32) {
        self.config.bgm_gain = centibels_to_linear_gain(vol_cb);
        self.bgm.set_gain(self.config.bgm_gain);
    }

    /// Immutable reference to the [`SfxBank`].
    #[must_use]
    pub const fn sfx(&self) -> &SfxBank {
        &self.sfx
    }

    /// Mutable reference to the [`SfxBank`].
    pub fn sfx_mut(&mut self) -> &mut SfxBank {
        &mut self.sfx
    }

    /// Immutable reference to the [`BgmController`].
    #[must_use]
    pub const fn bgm(&self) -> &BgmController {
        &self.bgm
    }

    /// Mutable reference to the [`BgmController`].
    pub fn bgm_mut(&mut self) -> &mut BgmController {
        &mut self.bgm
    }

    /// Triggers a one-shot SFX voice on `sound_id` if SFX is enabled and audible.
    pub fn play_sfx(&mut self, sound_id: usize, pan: f32, vol_cb: i32, now_ms: u64) -> Option<usize> {
        if !self.config.sfx_enabled || self.config.sfx_gain <= 0.0 {
            return None;
        }
        self.sfx.play_sfx(sound_id, pan, vol_cb, now_ms)
    }

    /// Triggers a looped SFX voice on `sound_id` if SFX is enabled and audible.
    pub fn play_sfx_looped(&mut self, sound_id: usize, pan: f32, vol_cb: i32, now_ms: u64) -> Option<usize> {
        if !self.config.sfx_enabled || self.config.sfx_gain <= 0.0 {
            return None;
        }
        self.sfx.play_sfx_looped(sound_id, pan, vol_cb, now_ms)
    }

    /// Transitions BGM playback to `track_idx` (`0..15`), avoiding restart when already playing.
    pub fn play_music(&mut self, track_idx: i32) -> Result<bool, AudioError> {
        self.bgm.play_music(track_idx)
    }

    /// Stops any currently active BGM stream.
    pub fn stop_bgm(&mut self) {
        self.bgm.stop_bgm();
    }

    /// Renders deterministic interleaved stereo `f32` audio (`[L0, R0, L1, R1, ...]`) into `out_lr`.
    pub fn mix_stereo_interleaved(&mut self, out_lr: &mut [f32]) {
        out_lr.fill(0.0);
        let gain = if self.config.sfx_enabled && self.config.sfx_gain.is_finite() {
            self.config.sfx_gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        self.sfx.mix_into_stereo(out_lr, gain);
        for sample in out_lr.iter_mut() {
            *sample = sample.clamp(-1.0, 1.0);
        }
    }
}
