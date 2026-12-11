//! Safe cross-platform PCM audio streamer (`pw-cat`/`pacat`/`paplay`/`aplay`/`ffplay`) and
//! bounded incremental MP3/BON BGM ring-buffer decoder (`#![forbid(unsafe_code)]`, zero external
//! crates, ~700 KB bounded RAM footprint instead of whole-track buffering, graceful silent fallback).

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use super::{BgmStreamSink, DEFAULT_OUTPUT_SAMPLE_RATE};

/// Maximum buffered stereo `f32` samples in the streaming BGM ring (~2.0 seconds @ 44.1 kHz ≈ 705 KB).
const MAX_BGM_RING_SAMPLES: usize = (DEFAULT_OUTPUT_SAMPLE_RATE as usize) * 2 * 2;
/// Streaming read chunk size from decoder stdout (16 KB = 4,096 `f32` samples ≈ 46 ms).
const DECODE_CHUNK_BYTES: usize = 16 * 1024;
/// Bounded PCM output queue depth (64 blocks ≈ 1.3s headroom eliminating silent frame drops).
const PCM_OUT_QUEUE_CAP: usize = 64;

#[derive(Default)]
struct StreamingBgmRing {
    generation: u64,
    ring: VecDeque<f32>,
    looped: bool,
}

impl StreamingBgmRing {
    fn mix_into(&mut self, dst_lr: &mut [f32], gain: f32) -> bool {
        if self.ring.len() < 2 || gain <= 0.0 {
            return false;
        }
        let mut consumed = false;
        for frame in dst_lr.as_chunks_mut::<2>().0 {
            let (Some(l), Some(r)) = (self.ring.pop_front(), self.ring.pop_front()) else {
                break;
            };
            frame[0] = (frame[0] + l * gain).clamp(-1.0, 1.0);
            frame[1] = (frame[1] + r * gain).clamp(-1.0, 1.0);
            consumed = true;
        }
        consumed
    }
}

struct SharedBgmState {
    inner: Mutex<StreamingBgmRing>,
    space_cv: Condvar,
}

impl Default for SharedBgmState {
    fn default() -> Self {
        Self {
            inner: Mutex::new(StreamingBgmRing::default()),
            space_cv: Condvar::new(),
        }
    }
}

/// [`BgmStreamSink`] streaming decoded `44.1 kHz` stereo `f32` PCM into a bounded ~700 KB ring buffer (`D7-11`).
pub struct DesktopBgmSink {
    shared: Arc<SharedBgmState>,
}

impl BgmStreamSink for DesktopBgmSink {
    fn on_track_start(&mut self, _idx: usize, _path: &str, mp3_bytes: Arc<[u8]>, _gain: f32, looped: bool) {
        let next_gen = {
            let Ok(mut guard) = self.shared.inner.lock() else {
                return;
            };
            guard.generation = guard.generation.wrapping_add(1);
            guard.ring.clear();
            guard.looped = looped;
            self.shared.space_cv.notify_all();
            guard.generation
        };
        let shared = Arc::clone(&self.shared);
        let _ = thread::Builder::new().name("tmclient-bgm-dec".into()).spawn(move || {
            stream_mp3_bytes_into_ring(&mp3_bytes, next_gen, looped, &shared);
        });
    }

    fn on_stop(&mut self) {
        if let Ok(mut guard) = self.shared.inner.lock() {
            guard.generation = guard.generation.wrapping_add(1);
            guard.ring.clear();
            self.shared.space_cv.notify_all();
        }
    }
}

/// Non-blocking desktop `44,100 Hz` stereo `f32le` PCM sink with automatic cross-platform player probing (`D7-11`).
pub struct DesktopAudioOutput {
    bgm_shared: Arc<SharedBgmState>,
    tx: Option<SyncSender<Vec<u8>>>,
    child: Arc<Mutex<Option<Child>>>,
    dropped_chunks: Arc<Mutex<u64>>,
}

impl DesktopAudioOutput {
    /// Attempts to spawn a non-blocking PCM playback pipe and returns `(output, bgm_sink)`.
    #[must_use]
    pub fn try_new() -> Option<(Self, DesktopBgmSink)> {
        let mut child = spawn_pcm_player()?;
        let mut stdin = child.stdin.take()?;
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(PCM_OUT_QUEUE_CAP);
        let _ = thread::Builder::new().name("tmclient-pcm-out".into()).spawn(move || {
            while let Ok(chunk) = rx.recv() {
                if stdin.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        let bgm_shared = Arc::new(SharedBgmState::default());
        let sink = DesktopBgmSink {
            shared: Arc::clone(&bgm_shared),
        };
        Some((
            Self {
                bgm_shared,
                tx: Some(tx),
                child: child_arc,
                dropped_chunks: Arc::new(Mutex::new(0)),
            },
            sink,
        ))
    }

    /// Mixes active streaming BGM PCM into `sfx_lr` (`44.1 kHz` stereo `f32`) and enqueues playback.
    pub fn mix_bgm_and_submit(&self, sfx_lr: &mut [f32], bgm_enabled: bool, bgm_gain: f32) {
        if sfx_lr.is_empty() {
            return;
        }
        let eff_gain = if bgm_enabled && bgm_gain.is_finite() {
            bgm_gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Ok(mut guard) = self.bgm_shared.inner.lock()
            && guard.mix_into(sfx_lr, eff_gain)
        {
            self.bgm_shared.space_cv.notify_one();
        }
        let Some(tx) = &self.tx else {
            return;
        };
        let mut bytes = Vec::with_capacity(sfx_lr.len() * 4);
        for &sample in sfx_lr.iter() {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        if let Err(TrySendError::Full(_)) = tx.try_send(bytes)
            && let Ok(mut dc) = self.dropped_chunks.lock()
        {
            *dc = dc.saturating_add(1);
        }
    }

    /// Returns total chunks dropped under extreme audio thread stall (for diagnostics).
    #[must_use]
    pub fn dropped_chunk_count(&self) -> u64 {
        self.dropped_chunks.lock().map_or(0, |g| *g)
    }
}

impl Drop for DesktopAudioOutput {
    fn drop(&mut self) {
        let _ = self.tx.take();
        if let Ok(mut g) = self.bgm_shared.inner.lock() {
            g.generation = g.generation.wrapping_add(1);
            g.ring.clear();
            self.bgm_shared.space_cv.notify_all();
        }
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// Returns the ordered list of cross-platform raw `f32le` 44.1 kHz stereo playback commands probed (`D7-11`).
#[must_use]
pub fn pcm_player_candidates(rate_str: &str) -> Vec<(&'static str, Vec<String>)> {
    let r = rate_str.to_owned();
    vec![
        (
            "pw-cat",
            vec![
                "--playback".into(),
                "--raw".into(),
                "--format".into(),
                "f32".into(),
                "--rate".into(),
                r.clone(),
                "--channels".into(),
                "2".into(),
                "--latency".into(),
                "40ms".into(),
                "-".into(),
            ],
        ),
        (
            "pacat",
            vec![
                "--playback".into(),
                "--format=float32le".into(),
                format!("--rate={r}"),
                "--channels=2".into(),
                "--latency-msec=40".into(),
            ],
        ),
        (
            "paplay",
            vec![
                "--raw".into(),
                "--format=float32le".into(),
                format!("--rate={r}"),
                "--channels=2".into(),
            ],
        ),
        (
            "aplay",
            vec![
                "-q".into(),
                "-f".into(),
                "FLOAT_LE".into(),
                "-c".into(),
                "2".into(),
                "-r".into(),
                r.clone(),
                "-".into(),
            ],
        ),
        (
            "ffplay",
            vec![
                "-v".into(),
                "quiet".into(),
                "-nodisp".into(),
                "-autoexit".into(),
                "-f".into(),
                "f32le".into(),
                "-ar".into(),
                r,
                "-ch_layout".into(),
                "stereo".into(),
                "-i".into(),
                "pipe:0".into(),
            ],
        ),
    ]
}

fn spawn_pcm_player() -> Option<Child> {
    let rate = DEFAULT_OUTPUT_SAMPLE_RATE.to_string();
    pcm_player_candidates(&rate).into_iter().find_map(|(bin, args)| {
        Command::new(bin)
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}

fn stream_mp3_bytes_into_ring(mp3_bytes: &Arc<[u8]>, gen_id: u64, looped: bool, shared: &Arc<SharedBgmState>) {
    if mp3_bytes.len() < 64 {
        return;
    }
    let rate = DEFAULT_OUTPUT_SAMPLE_RATE.to_string();
    loop {
        if shared.inner.lock().map_or(true, |g| g.generation != gen_id) {
            return;
        }
        let Ok(mut child) = Command::new("ffmpeg")
            .args([
                "-v", "quiet", "-i", "pipe:0", "-f", "f32le", "-ac", "2", "-ar", &rate, "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        else {
            return;
        };
        let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
            let _ = child.kill();
            let _ = child.wait();
            return;
        };
        let payload = Arc::clone(mp3_bytes);
        let writer = thread::spawn(move || {
            let _ = stdin.write_all(&payload);
        });
        let mut buf = vec![0_u8; DECODE_CHUNK_BYTES];
        let mut leftover = [0_u8; 4];
        let mut leftover_len = 0_usize;
        let mut emitted_any = false;
        let mut cancelled = false;
        'read_loop: loop {
            let n = match stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            let mut samples = Vec::with_capacity((n + leftover_len) / 4);
            let mut offset = 0_usize;
            if leftover_len > 0 {
                let need = 4 - leftover_len;
                if n >= need {
                    leftover[leftover_len..4].copy_from_slice(&buf[..need]);
                    samples.push(f32::from_le_bytes(leftover).clamp(-1.0, 1.0));
                    offset = need;
                    leftover_len = 0;
                } else {
                    leftover[leftover_len..leftover_len + n].copy_from_slice(&buf[..n]);
                    leftover_len += n;
                    continue;
                }
            }
            let (chunks, rem) = buf[offset..n].as_chunks::<4>();
            for c in chunks {
                samples.push(f32::from_le_bytes(*c).clamp(-1.0, 1.0));
            }
            if !rem.is_empty() {
                leftover[..rem.len()].copy_from_slice(rem);
                leftover_len = rem.len();
            }
            if samples.is_empty() {
                continue;
            }
            emitted_any = true;
            let Ok(mut guard) = shared.inner.lock() else {
                cancelled = true;
                break 'read_loop;
            };
            while guard.generation == gen_id && guard.ring.len() + samples.len() > MAX_BGM_RING_SAMPLES {
                match shared.space_cv.wait_timeout(guard, Duration::from_millis(50)) {
                    Ok((g, _)) => guard = g,
                    Err(_) => {
                        cancelled = true;
                        break 'read_loop;
                    }
                }
            }
            if guard.generation != gen_id {
                cancelled = true;
                break 'read_loop;
            }
            guard.ring.extend(samples);
        }
        let _ = child.kill();
        let _ = child.wait();
        let _ = writer.join();
        if cancelled || !looped || !emitted_any {
            break;
        }
    }
}
