//! Pure-Rust 15-slot BGM `.mp3`/`.bon` track controller and stream sink abstraction.
//!
//! Integrates [`tmclient_assets::bgm_codec`] (`DEFAULT_BGM_TRACKS`, `BgmTrackTable`,
//! `resolve_bgm_bon_path`, `requires_dynamic_bgm_convert`, and `decode_bgm_bon_in_place`)
//! to manage all `15` WYD background music slots (`0..15`), decrypting dynamic `.bon` tracks
//! (`13..14`) purely in memory with **zero temporary `.mp3` files written to disk**.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::io;
use std::sync::Arc;
use tmclient_assets::bgm_codec::{
    BGM_TRACK_COUNT, BgmTrackTable, DEFAULT_BGM_TRACKS, MAX_BGM_PATH_LEN, decode_bgm_bon_in_place,
    requires_dynamic_bgm_convert, resolve_bgm_bon_path,
};

use super::{AudioError, centibels_to_linear_gain};

/// Read-only asset loader callback type (compatible with `AssetVfs::read` closures).
pub type BgmAssetLoader = Box<dyn Fn(&str) -> io::Result<Vec<u8>> + Send + Sync>;

/// Returns the default relative path for BGM `track_idx` (`0..15`), or `None` for empty/out-of-range slots.
#[must_use]
pub fn bgm_track_rel_path(track_idx: usize) -> Option<&'static str> {
    DEFAULT_BGM_TRACKS
        .get(track_idx)
        .copied()
        .filter(|path| !path.is_empty())
}

/// Normalizes a relative asset path (`\` -> `/`, trims leading `./`, ASCII-lowercases).
#[must_use]
pub fn normalize_bgm_lookup_key(rel_path: &str) -> String {
    rel_path
        .trim()
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .split(['/', '\\'])
        .filter(|seg| !seg.is_empty())
        .map(str::to_ascii_lowercase)
        .collect::<Vec<_>>()
        .join("/")
}

/// Output sink receiving decrypted MP3 track payloads and transport events from [`BgmController`].
pub trait BgmStreamSink: Send {
    /// Invoked when a new BGM track begins playing with its raw (or `.bon`-decrypted) MP3 bytes.
    fn on_track_start(&mut self, track_idx: usize, resolved_path: &str, mp3_bytes: Arc<[u8]>, gain: f32, looped: bool);
    /// Invoked when active BGM playback stops.
    fn on_stop(&mut self);
    /// Invoked when master BGM linear gain (`0.0..=1.0`) changes during or between tracks.
    fn on_gain_changed(&mut self, gain: f32) {
        let _ = gain;
    }
    /// Invoked when the active track completes an iteration and loops back to `0:00` (`EC_COMPLETE`).
    fn on_loop_restart(&mut self, track_idx: usize, loop_count: u64) {
        let _ = (track_idx, loop_count);
    }
}

/// Pure-Rust `15`-slot BGM track state machine and in-memory `.bon` decryptor (`DS_SOUND_MANAGER` replacement).
pub struct BgmController {
    tracks: BgmTrackTable,
    staged_assets: BTreeMap<String, Vec<u8>>,
    loader: Option<BgmAssetLoader>,
    sink: Option<Box<dyn BgmStreamSink>>,
    enabled: bool,
    gain: f32,
    current_track: Option<usize>,
    current_resolved_path: Option<String>,
    current_payload: Option<Arc<[u8]>>,
    was_bon_decrypted: bool,
    is_playing: bool,
    loop_count: u64,
}

impl Default for BgmController {
    fn default() -> Self {
        Self::new()
    }
}

impl BgmController {
    /// Creates a new [`BgmController`] populated with [`DEFAULT_BGM_TRACKS`] (`0..15`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            tracks: BgmTrackTable::default(),
            staged_assets: BTreeMap::new(),
            loader: None,
            sink: None,
            enabled: true,
            gain: 1.0,
            current_track: None,
            current_resolved_path: None,
            current_payload: None,
            was_bon_decrypted: false,
            is_playing: false,
            loop_count: 0,
        }
    }

    /// Attaches a [`BgmStreamSink`] receiving decrypted MP3 streams and transport callbacks.
    pub fn set_sink(&mut self, sink: Box<dyn BgmStreamSink>) {
        self.sink = Some(sink);
    }

    /// Installs a backing asset reader callback (e.g. delegating to `AssetVfs::read`).
    pub fn set_asset_loader(&mut self, loader: BgmAssetLoader) {
        self.loader = Some(loader);
    }

    /// Stages an in-memory `.mp3` or `.bon` asset under case-insensitive normalized `rel_path`.
    pub fn stage_asset(&mut self, rel_path: &str, bytes: impl Into<Vec<u8>>) {
        self.staged_assets
            .insert(normalize_bgm_lookup_key(rel_path), bytes.into());
    }

    /// Applies up to `15` line-separated custom track overrides from `Music.txt` (`NewApp::InitMusicList`).
    pub fn load_music_txt(&mut self, music_txt: &str) -> usize {
        let mut applied = 0_usize;
        for (slot, raw_line) in music_txt.lines().take(BGM_TRACK_COUNT).enumerate() {
            let trimmed = raw_line.trim();
            // `D7-18`: only strip a leading numeric slot token (`"0 music\\a b.mp3"`); never split
            // raw paths containing spaces (`"music\\my track.mp3"`)!
            let path = match trimmed.split_once(|c: char| c.is_ascii_whitespace()) {
                Some((head, rest)) if head.parse::<i32>().is_ok() => rest.trim_start(),
                _ => trimmed,
            };
            if !path.is_empty() && path.len() <= MAX_BGM_PATH_LEN {
                let origin = self.tracks.origin_paths[slot].clone();
                applied += usize::from(self.tracks.set_slot(slot, &origin, path));
            }
        }
        applied
    }

    /// Configures `origin` and `custom` media paths for `slot` (`0..15`).
    pub fn set_track_slot(&mut self, slot: usize, origin: &str, custom: &str) -> bool {
        self.tracks.set_slot(slot, origin, custom)
    }

    /// Immutable reference to the `15`-slot [`BgmTrackTable`].
    #[must_use]
    pub const fn track_table(&self) -> &BgmTrackTable {
        &self.tracks
    }

    /// Enables or disables BGM playback, stopping any active track when disabled.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.stop_bgm();
        }
    }

    /// Returns `true` if BGM playback is enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Sets linear BGM gain (`0.0..=1.0`) and notifies any attached [`BgmStreamSink`].
    pub fn set_gain(&mut self, gain: f32) {
        self.gain = if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 0.0 };
        if let Some(sink) = self.sink.as_mut() {
            sink.on_gain_changed(self.gain);
        }
    }

    /// Sets BGM volume from DirectSound centibels (`[-10_000, 0]`).
    pub fn set_volume_cb(&mut self, vol_cb: i32) {
        self.set_gain(centibels_to_linear_gain(vol_cb));
    }

    /// Returns current linear BGM gain (`0.0..=1.0`).
    #[must_use]
    pub const fn gain(&self) -> f32 {
        self.gain
    }

    /// Transitions BGM to `track_idx` (`0..15`), returning `Ok(false)` without restarting if already playing.
    pub fn play_music(&mut self, track_idx: i32) -> Result<bool, AudioError> {
        let (staged, loader, state) = (&self.staged_assets, self.loader.as_ref(), self.state_tuple());
        let (idx, outcome) = resolve_and_decode_track(&self.tracks, state, track_idx, |p| {
            if let Some(buf) = staged.get(&normalize_bgm_lookup_key(p)) {
                return Ok(buf.clone());
            }
            loader.map_or_else(|| Err(io::Error::new(io::ErrorKind::NotFound, "not staged")), |f| f(p))
        })?;
        Ok(outcome.is_some_and(|(path, bytes, dec)| self.activate_track(idx, path, bytes, dec)))
    }

    /// Transitions BGM to `track_idx` (`0..15`) reading raw bytes from an explicit `reader` closure.
    pub fn play_music_with<R: FnMut(&str) -> io::Result<Vec<u8>>>(
        &mut self,
        track_idx: i32,
        mut reader: R,
    ) -> Result<bool, AudioError> {
        let (staged, state) = (&self.staged_assets, self.state_tuple());
        let (idx, outcome) = resolve_and_decode_track(&self.tracks, state, track_idx, |p| {
            staged
                .get(&normalize_bgm_lookup_key(p))
                .cloned()
                .map_or_else(|| reader(p), Ok)
        })?;
        Ok(outcome.is_some_and(|(path, bytes, dec)| self.activate_track(idx, path, bytes, dec)))
    }

    const fn state_tuple(&self) -> (bool, bool, Option<usize>) {
        (self.enabled, self.is_playing, self.current_track)
    }

    fn activate_track(&mut self, idx: usize, resolved_path: String, payload: Arc<[u8]>, decrypted: bool) -> bool {
        if self.is_playing
            && let Some(sink) = self.sink.as_mut()
        {
            sink.on_stop();
        }
        self.current_track = Some(idx);
        self.current_resolved_path = Some(resolved_path.clone());
        self.current_payload = Some(Arc::clone(&payload));
        (self.was_bon_decrypted, self.is_playing, self.loop_count) = (decrypted, true, 0);
        if let Some(sink) = self.sink.as_mut() {
            sink.on_track_start(idx, &resolved_path, payload, self.gain, true);
        }
        true
    }

    /// Stops active BGM playback and clears the active stream payload.
    pub fn stop_bgm(&mut self) {
        let was_active = self.is_playing || self.current_track.is_some();
        (self.is_playing, self.was_bon_decrypted, self.loop_count) = (false, false, 0);
        (self.current_track, self.current_resolved_path, self.current_payload) = (None, None, None);
        if was_active && let Some(sink) = self.sink.as_mut() {
            sink.on_stop();
        }
    }

    /// Records completion of one playback cycle (`EC_COMPLETE`), incrementing and returning [`Self::loop_count`].
    pub fn on_stream_completed(&mut self) -> Option<u64> {
        let idx = self.current_track.filter(|_| self.is_playing)?;
        self.loop_count = self.loop_count.saturating_add(1);
        if let Some(sink) = self.sink.as_mut() {
            sink.on_loop_restart(idx, self.loop_count);
        }
        Some(self.loop_count)
    }

    /// Currently active BGM slot index (`0..15`), if playing.
    #[must_use]
    pub const fn current_track(&self) -> Option<usize> {
        self.current_track
    }

    /// Resolved relative asset path (`.mp3` or `.bon`) of the currently playing track.
    #[must_use]
    pub fn current_resolved_path(&self) -> Option<&str> {
        self.current_resolved_path.as_deref()
    }

    /// Raw (or in-memory `.bon`-decrypted) MP3 byte slice of the active track.
    #[must_use]
    pub fn current_mp3_payload(&self) -> Option<&[u8]> {
        self.current_payload.as_deref()
    }

    /// Returns `true` if the current track payload was decrypted from a `.bon` container in memory.
    #[must_use]
    pub const fn was_current_bon_decrypted(&self) -> bool {
        self.was_bon_decrypted
    }

    /// Returns `true` when a BGM track is actively playing.
    #[must_use]
    pub const fn is_playing(&self) -> bool {
        self.is_playing
    }

    /// Number of completed loop restarts since the current track started.
    #[must_use]
    pub const fn loop_count(&self) -> u64 {
        self.loop_count
    }
}

type DecodedTrackPayload = Option<(String, Arc<[u8]>, bool)>;

fn resolve_and_decode_track<R: FnMut(&str) -> io::Result<Vec<u8>>>(
    tracks: &BgmTrackTable,
    (enabled, is_playing, current_track): (bool, bool, Option<usize>),
    track_idx: i32,
    mut reader: R,
) -> Result<(usize, DecodedTrackPayload), AudioError> {
    if !(0..BGM_TRACK_COUNT as i32).contains(&track_idx) {
        return Err(AudioError::InvalidTrackIndex(track_idx));
    }
    let idx = track_idx as usize;
    if !enabled || (is_playing && current_track == Some(idx)) {
        return Ok((idx, None));
    }
    let (custom, origin) = (tracks.custom_paths[idx].as_str(), tracks.origin_paths[idx].as_str());
    let dyn_bon = requires_dynamic_bgm_convert(track_idx);
    if !custom.is_empty()
        && custom != origin
        && let Ok((p, b, dec)) = load_candidate(custom, dyn_bon, &mut reader)
    {
        return Ok((idx, Some((p, Arc::from(b), dec))));
    }
    let (chosen, convert_bon) = tracks
        .resolve_play_track(track_idx, !origin.is_empty() && custom == origin)
        .ok_or(AudioError::EmptyTrackSlot(idx))?;
    let (path, bytes, dec) = load_candidate(chosen, convert_bon, &mut reader)?;
    Ok((idx, Some((path, Arc::from(bytes), dec))))
}

fn load_candidate<R: FnMut(&str) -> io::Result<Vec<u8>>>(
    candidate: &str,
    convert_bon: bool,
    reader: &mut R,
) -> Result<(String, Vec<u8>, bool), AudioError> {
    let raw = candidate.as_bytes();
    let is_bon = raw.len() >= 4 && raw[raw.len() - 4..].eq_ignore_ascii_case(b".bon");
    if convert_bon || is_bon {
        let bon_path = if is_bon {
            candidate.to_owned()
        } else {
            resolve_bgm_bon_path(candidate)?
        };
        match reader(&bon_path) {
            Ok(mut enc) => {
                decode_bgm_bon_in_place(&mut enc);
                return Ok((bon_path, enc, true));
            }
            Err(err) if is_bon || err.kind() != io::ErrorKind::NotFound => return Err(AudioError::io(bon_path, &err)),
            Err(_) => {}
        }
    }
    reader(candidate)
        .map(|plain| (candidate.to_owned(), plain, false))
        .map_err(|err| AudioError::io(candidate, &err))
}
