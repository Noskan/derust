//! Safe Linux desktop PCM audio streamer (`pw-cat` / `pacat`) and in-memory `ffmpeg` MP3/BON
//! BGM decoder (`#![forbid(unsafe_code)]`, zero external crates, graceful silent fallback).

#![forbid(unsafe_code)]

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread;

use super::{BgmStreamSink, DEFAULT_OUTPUT_SAMPLE_RATE};

#[derive(Default)]
struct SharedBgmPcm {
    generation: u64,
    samples: Option<Arc<Vec<f32>>>,
    cursor: usize,
    looped: bool,
}

impl SharedBgmPcm {
    fn mix_into(&mut self, dst_lr: &mut [f32], gain: f32) {
        let Some(track) = self.samples.as_ref().filter(|v| v.len() >= 2) else {
            return;
        };
        let len = track.len() & !1;
        if len == 0 || gain <= 0.0 {
            return;
        }
        for frame in dst_lr.as_chunks_mut::<2>().0 {
            if self.cursor + 1 >= len {
                if !self.looped {
                    break;
                }
                self.cursor = 0;
            }
            frame[0] = (frame[0] + track[self.cursor] * gain).clamp(-1.0, 1.0);
            frame[1] = (frame[1] + track[self.cursor + 1] * gain).clamp(-1.0, 1.0);
            self.cursor += 2;
        }
    }
}

/// [`BgmStreamSink`] decoding in-memory MP3 / `.bon`-decrypted tracks into stereo `44.1 kHz` `f32` PCM.
pub struct DesktopBgmSink {
    shared: Arc<Mutex<SharedBgmPcm>>,
}

impl BgmStreamSink for DesktopBgmSink {
    fn on_track_start(&mut self, _idx: usize, _path: &str, mp3_bytes: Arc<[u8]>, _gain: f32, looped: bool) {
        let next_gen = {
            let Ok(mut guard) = self.shared.lock() else {
                return;
            };
            guard.generation = guard.generation.wrapping_add(1);
            guard.samples = None;
            guard.cursor = 0;
            guard.looped = looped;
            guard.generation
        };
        let shared = Arc::clone(&self.shared);
        let _ = thread::Builder::new().name("tmclient-bgm-dec".into()).spawn(move || {
            let Some(pcm) = decode_mp3_bytes_via_ffmpeg(&mp3_bytes) else {
                return;
            };
            if let Ok(mut guard) = shared.lock()
                && guard.generation == next_gen
            {
                guard.samples = Some(Arc::new(pcm));
                guard.cursor = 0;
            }
        });
    }

    fn on_stop(&mut self) {
        if let Ok(mut guard) = self.shared.lock() {
            guard.generation = guard.generation.wrapping_add(1);
            guard.samples = None;
            guard.cursor = 0;
        }
    }
}

/// Non-blocking PipeWire (`pw-cat`) / PulseAudio (`pacat`) `44,100 Hz` stereo `f32le` desktop sink.
pub struct DesktopAudioOutput {
    bgm_shared: Arc<Mutex<SharedBgmPcm>>,
    tx: Option<SyncSender<Vec<u8>>>,
    child: Arc<Mutex<Option<Child>>>,
}

impl DesktopAudioOutput {
    /// Attempts to spawn a non-blocking `pw-cat` or `pacat` playback pipe and returns `(output, bgm_sink)`.
    #[must_use]
    pub fn try_new() -> Option<(Self, DesktopBgmSink)> {
        let mut child = spawn_pcm_player()?;
        let mut stdin = child.stdin.take()?;
        let child_arc = Arc::new(Mutex::new(Some(child)));
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(16);
        let _ = thread::Builder::new().name("tmclient-pcm-out".into()).spawn(move || {
            while let Ok(chunk) = rx.recv() {
                if stdin.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        let bgm_shared = Arc::new(Mutex::new(SharedBgmPcm::default()));
        let sink = DesktopBgmSink {
            shared: Arc::clone(&bgm_shared),
        };
        Some((
            Self {
                bgm_shared,
                tx: Some(tx),
                child: child_arc,
            },
            sink,
        ))
    }

    /// Mixes active BGM PCM into `sfx_lr` (`44.1 kHz` stereo `f32`) and enqueues non-blocking playback.
    pub fn mix_bgm_and_submit(&self, sfx_lr: &mut [f32], bgm_enabled: bool, bgm_gain: f32) {
        if sfx_lr.is_empty() {
            return;
        }
        let eff_gain = if bgm_enabled && bgm_gain.is_finite() {
            bgm_gain.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if let Ok(mut guard) = self.bgm_shared.lock() {
            guard.mix_into(sfx_lr, eff_gain);
        }
        let Some(tx) = &self.tx else {
            return;
        };
        let mut bytes = Vec::with_capacity(sfx_lr.len() * 4);
        for &sample in sfx_lr.iter() {
            bytes.extend_from_slice(&sample.to_le_bytes());
        }
        let _ = tx.try_send(bytes);
    }
}

impl Drop for DesktopAudioOutput {
    fn drop(&mut self) {
        let _ = self.tx.take();
        if let Ok(mut guard) = self.child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn spawn_pcm_player() -> Option<Child> {
    let rate = DEFAULT_OUTPUT_SAMPLE_RATE.to_string();
    let candidates: [(&str, &[&str]); 2] = [
        (
            "pw-cat",
            &[
                "--playback",
                "--raw",
                "--format",
                "f32",
                "--rate",
                &rate,
                "--channels",
                "2",
                "--latency",
                "40ms",
                "-",
            ],
        ),
        (
            "pacat",
            &[
                "--playback",
                "--format=float32le",
                "--rate=44100",
                "--channels=2",
                "--latency-msec=40",
            ],
        ),
    ];
    candidates.into_iter().find_map(|(bin, args)| {
        Command::new(bin)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}

fn decode_mp3_bytes_via_ffmpeg(mp3_bytes: &[u8]) -> Option<Vec<f32>> {
    if mp3_bytes.len() < 64 {
        return None;
    }
    let rate = DEFAULT_OUTPUT_SAMPLE_RATE.to_string();
    let mut child = Command::new("ffmpeg")
        .args([
            "-v", "quiet", "-i", "pipe:0", "-f", "f32le", "-ac", "2", "-ar", &rate, "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let mut stdout = child.stdout.take()?;
    let payload = mp3_bytes.to_vec();
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&payload);
    });
    let mut raw = Vec::new();
    let read_ok = stdout.read_to_end(&mut raw).is_ok();
    let _ = writer.join();
    let status = child.wait().ok()?;
    if !read_ok || !status.success() || raw.len() < 8 {
        return None;
    }
    Some(
        raw.as_chunks::<4>()
            .0
            .iter()
            .map(|c| f32::from_le_bytes(*c).clamp(-1.0, 1.0))
            .collect(),
    )
}
