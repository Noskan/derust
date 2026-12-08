//! Deterministic unit and integration tests for `services/tmclient::audio` (**Wave 15 Part B**).
//!
//! Verifies DirectSound centibel-to-linear gain curves, 8-bit unsigned and 16-bit signed LE
//! mono/stereo RIFF/WAVE PCM decoding, linear resampling (`5_512..=48_000 Hz` -> `44_100 Hz`),
//! `mix_stereo_interleaved` waveform accuracy, LRU polyphony voice stealing, 3D distance
//! attenuation, and `.bon` -> in-memory MP3 170-byte rolling cipher roundtrips on `BgmController`.

#![forbid(unsafe_code)]

use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tmclient::audio::{
    AudioConfig, AudioEngine, AudioError, BgmStreamSink, DEFAULT_OUTPUT_SAMPLE_RATE, attenuate_3d_sfx_volume_cb,
    bgm_track_rel_path, centibels_to_linear_gain, decode_wav_pcm_to_stereo_f32, dsound_pan_cb_to_balance,
    pan_to_stereo_gains,
};
use tmclient_assets::bgm_codec::encode_bgm_bon_in_place;

/// Builds a canonical RIFF/WAVE byte container with the given format tag, channels, sample rate, bit depth, and data.
fn build_riff_wav(format_tag: u16, channels: u16, sample_rate: u32, bits_per_sample: u16, data: &[u8]) -> Vec<u8> {
    let block_align = channels.saturating_mul(bits_per_sample / 8).max(1);
    let byte_rate = sample_rate.saturating_mul(u32::from(block_align));
    let riff_size = 36_u32.saturating_add(data.len() as u32);
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&format_tag.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(data);
    out
}

fn assert_approx(actual: f32, expected: f32, tol: f32) {
    assert!(
        (actual - expected).abs() <= tol,
        "expected {expected} (+/- {tol}), got {actual}"
    );
}

#[test]
fn centibels_to_linear_gain_and_pan_laws_match_directsound_spec() {
    assert_eq!(centibels_to_linear_gain(i32::MIN), 0.0);
    assert_eq!(centibels_to_linear_gain(-15_000), 0.0);
    assert_eq!(centibels_to_linear_gain(-10_000), 0.0);
    assert_approx(centibels_to_linear_gain(-4_000), 0.01, 1e-6);
    assert_approx(centibels_to_linear_gain(-2_000), 0.1, 1e-6);
    assert_approx(centibels_to_linear_gain(-600), 0.501_187_2, 1e-5);
    assert_eq!(centibels_to_linear_gain(0), 1.0);
    assert_eq!(centibels_to_linear_gain(500), 1.0);
    assert_eq!(centibels_to_linear_gain(i32::MAX), 1.0);

    let mut prev = 0.0_f32;
    for step in (-9_900..=0).step_by(300) {
        let g = centibels_to_linear_gain(step);
        assert!(g > prev && g <= 1.0, "non-monotonic gain {g} after {prev} at {step} cB");
        prev = g;
    }

    assert_eq!(pan_to_stereo_gains(0.0), (1.0, 1.0));
    assert_eq!(pan_to_stereo_gains(-1.0), (1.0, 0.0));
    assert_eq!(pan_to_stereo_gains(1.0), (0.0, 1.0));
    assert_eq!(pan_to_stereo_gains(f32::NAN), (1.0, 1.0));

    let (l_pan, r_pan) = pan_to_stereo_gains(dsound_pan_cb_to_balance(-2_000));
    assert_approx(l_pan, 1.0, 1e-6);
    assert_approx(r_pan, 0.1, 1e-6);
}

#[test]
fn wav_pcm_8bit_and_16bit_mono_stereo_decode_resample_and_mix_waveforms() {
    // 1. 8-bit unsigned mono @ 44,100 Hz: 128 => 0.0, 0 => -1.0, 192 => +0.5, 64 => -0.5.
    let wav_u8_mono = build_riff_wav(1, 1, 44_100, 8, &[128, 0, 192, 64]);
    let clip_u8 = decode_wav_pcm_to_stereo_f32(&wav_u8_mono, DEFAULT_OUTPUT_SAMPLE_RATE).unwrap();
    assert_eq!((clip_u8.frame_count, clip_u8.source_format), (4, (1, 44_100, 8)));
    assert_eq!(&*clip_u8.samples_lr, &[0.0, 0.0, -1.0, -1.0, 0.5, 0.5, -0.5, -0.5]);

    // 2. 8-bit unsigned stereo @ 44,100 Hz with distinct L/R channels.
    let wav_u8_stereo = build_riff_wav(1, 2, 44_100, 8, &[192, 64, 128, 0]);
    let clip_u8_st = decode_wav_pcm_to_stereo_f32(&wav_u8_stereo, DEFAULT_OUTPUT_SAMPLE_RATE).unwrap();
    assert_eq!(&*clip_u8_st.samples_lr, &[0.5, -0.5, 0.0, -1.0]);

    // 3. Linear resampling: 16-bit mono @ 22,050 Hz -> 44,100 Hz (2x upsample with exact midpoint).
    let mut pcm_22k = Vec::new();
    for s in [0_i16, 16_384, -16_384] {
        pcm_22k.extend_from_slice(&s.to_le_bytes());
    }
    let wav_22k = build_riff_wav(1, 1, 22_050, 16, &pcm_22k);
    let clip_22k = decode_wav_pcm_to_stereo_f32(&wav_22k, 44_100).unwrap();
    assert_eq!(clip_22k.frame_count, 6);
    assert_approx(clip_22k.samples_lr[0], 0.0, 1e-6);
    assert_approx(clip_22k.samples_lr[2], 0.25, 1e-6); // midpoint between 0.0 and 0.5
    assert_approx(clip_22k.samples_lr[4], 0.5, 1e-6);
    assert_approx(clip_22k.samples_lr[6], 0.0, 1e-6); // midpoint between +0.5 and -0.5
    assert_approx(clip_22k.samples_lr[8], -0.5, 1e-6);

    // 4. Arbitrary extreme WYD sample rates: 5,512 Hz upsample & 48,000 Hz downsample, plus non-PCM rejection.
    let wav_5512 = build_riff_wav(1, 1, 5_512, 16, &[0_u8; 20]);
    let clip_5512 = decode_wav_pcm_to_stereo_f32(&wav_5512, 44_100).unwrap();
    assert_eq!(clip_5512.frame_count, (10 * 44_100) / 5_512);

    let wav_48k = build_riff_wav(1, 2, 48_000, 16, &[0_u8; 480 * 4]);
    let clip_48k = decode_wav_pcm_to_stereo_f32(&wav_48k, 44_100).unwrap();
    assert_eq!(clip_48k.frame_count, 441);

    let wav_adpcm = build_riff_wav(2, 1, 22_050, 4, &[0_u8; 16]);
    assert!(matches!(
        decode_wav_pcm_to_stereo_f32(&wav_adpcm, 44_100),
        Err(AudioError::UnsupportedWavFormat { format_tag: 2, .. })
    ));

    // 5. Full AudioEngine::mix_stereo_interleaved waveform verification (16-bit stereo + gain + pan).
    let mut pcm_st = Vec::new();
    for (l, r) in [(16_384_i16, -16_384_i16), (-32_768_i16, 8_192_i16)] {
        pcm_st.extend_from_slice(&l.to_le_bytes());
        pcm_st.extend_from_slice(&r.to_le_bytes());
    }
    let wav_st = build_riff_wav(1, 2, 44_100, 16, &pcm_st);
    let mut engine = AudioEngine::new(AudioConfig::default());
    engine.sfx_mut().register_wav(7, 2, &wav_st).unwrap();
    // Play at -2000 cB (0.1 linear) and pan -0.5 (left=1.0, right=0.5 => lg=0.1, rg=0.05).
    assert_eq!(engine.play_sfx(7, -0.5, -2_000, 10), Some(0));
    assert!(engine.sfx().is_sound_playing(7));

    let mut out = [99.0_f32; 6]; // 3 stereo frames; clip has 2 frames so frame 3 must be 0.0 silence!
    engine.mix_stereo_interleaved(&mut out);
    assert_approx(out[0], 0.5 * 0.1, 1e-6);
    assert_approx(out[1], -0.5 * 0.05, 1e-6);
    assert_approx(out[2], -0.1, 1e-6);
    assert_approx(out[3], 0.25 * 0.05, 1e-6);
    assert_eq!(&out[4..6], &[0.0, 0.0]);
    assert!(!engine.sfx().is_sound_playing(7));
}

#[test]
fn sfx_lru_voice_stealing_and_3d_distance_attenuation() {
    let sound_list = "53 sound\\click.wav 3\n102 sound\\ambient_loop.wav 1\n";
    let mut pcm = Vec::new();
    for _ in 0..8 {
        pcm.extend_from_slice(&16_384_i16.to_le_bytes());
    }
    let wav_8f = build_riff_wav(1, 1, 44_100, 16, &pcm);

    let mut engine = AudioEngine::default();
    assert_eq!(engine.sfx_mut().load_sound_list(sound_list), 2);
    assert_eq!(engine.sfx().slot_path(53), Some("sound\\click.wav"));
    let loaded = engine.sfx_mut().preload_all_with(|_| Ok(wav_8f.clone()));
    assert_eq!(loaded, 2);

    // Fill all 3 channels of slot 53 at timestamps 100, 200, 300 ms.
    assert_eq!(engine.play_sfx(53, -1.0, 0, 100), Some(0));
    assert_eq!(engine.play_sfx(53, 0.0, 0, 200), Some(1));
    assert_eq!(engine.play_sfx(53, 1.0, 0, 300), Some(2));
    assert_eq!(engine.sfx().active_voice_count(), 3);

    // Advance all 3 active voices by 3 frames so cursor_frame == 3.
    let mut mix_buf = [0.0_f32; 6];
    engine.mix_stereo_interleaved(&mut mix_buf);
    for ch in engine.sfx().slot_channels(53).unwrap() {
        assert_eq!((ch.playing, ch.cursor_frame), (true, 3));
    }

    // 4th voice at 400 ms must steal LRU channel 0 (oldest timestamp 100 ms), resetting cursor to 0.
    assert_eq!(engine.play_sfx(53, 0.0, 0, 400), Some(0));
    let chs = engine.sfx().slot_channels(53).unwrap();
    assert_eq!((chs[0].cursor_frame, chs[0].last_play_ms), (0, 400));
    assert_eq!((chs[1].cursor_frame, chs[1].last_play_ms), (3, 200));
    assert_eq!((chs[2].cursor_frame, chs[2].last_play_ms), (3, 300));

    // 5th voice at 500 ms must steal channel 1 (200 ms), then 6th at 500 ms steals channel 2 (300 ms).
    assert_eq!(engine.play_sfx(53, 0.0, 0, 500), Some(1));
    assert_eq!(engine.play_sfx(53, 0.0, 0, 500), Some(2));
    // Same-millisecond tie-breaking: channels [0@400ms, 1@500ms(seq5), 2@500ms(seq6)] -> 400ms then seq5!
    assert_eq!(engine.play_sfx(53, 0.0, 0, 500), Some(0));
    assert_eq!(engine.play_sfx(53, 0.0, 0, 500), Some(1));

    // Looped playback wraps continuously beyond 8 frames until stopped.
    assert_eq!(engine.play_sfx_looped(102, 0.0, 0, 600), Some(0));
    let mut long_buf = [0.0_f32; 40]; // 20 stereo frames > 8-frame clip
    engine.mix_stereo_interleaved(&mut long_buf);
    assert!(engine.sfx().is_sound_playing(102));
    assert_approx(long_buf[38], 0.5, 1e-6);

    // 3D distance attenuation helper checks.
    assert_eq!(
        attenuate_3d_sfx_volume_cb(0, [0.0, 0.0, 0.0], [3.0, 4.0, 0.0], 10.0, 50.0),
        Some(0)
    );
    assert_eq!(
        attenuate_3d_sfx_volume_cb(0, [0.0, 0.0, 0.0], [30.0, 0.0, 0.0], 10.0, 50.0),
        Some(-2_500)
    );
    assert_eq!(
        attenuate_3d_sfx_volume_cb(0, [0.0, 0.0, 0.0], [51.0, 0.0, 0.0], 10.0, 50.0),
        None
    );
}

#[derive(Default)]
struct RecordedBgmEvents {
    starts: Vec<(usize, String, Vec<u8>, f32)>,
    stops: usize,
    loops: Vec<(usize, u64)>,
}

struct SharedTestSink(Arc<Mutex<RecordedBgmEvents>>);

impl BgmStreamSink for SharedTestSink {
    fn on_track_start(
        &mut self,
        track_idx: usize,
        resolved_path: &str,
        mp3_bytes: Arc<[u8]>,
        gain: f32,
        _looped: bool,
    ) {
        self.0
            .lock()
            .unwrap()
            .starts
            .push((track_idx, resolved_path.to_owned(), mp3_bytes.to_vec(), gain));
    }

    fn on_stop(&mut self) {
        self.0.lock().unwrap().stops += 1;
    }

    fn on_loop_restart(&mut self, track_idx: usize, loop_count: u64) {
        self.0.lock().unwrap().loops.push((track_idx, loop_count));
    }
}

#[test]
fn bgm_controller_track_transitions_looping_and_in_memory_bon_mp3_roundtrip() {
    assert_eq!(bgm_track_rel_path(0), Some("music\\login.mp3"));
    assert_eq!(bgm_track_rel_path(12), Some("music\\khepraBoss.mp3"));
    assert_eq!(bgm_track_rel_path(13), None);

    let events = Arc::new(Mutex::new(RecordedBgmEvents::default()));
    let mut engine = AudioEngine::default();
    engine.set_bgm_volume_cb(-2_000); // 0.1 linear gain
    engine.bgm_mut().set_sink(Box::new(SharedTestSink(Arc::clone(&events))));

    // Stage Linux mixed-case `music/KhepraBoss.mp3` while slot 12 requests `music\khepraBoss.mp3`.
    let khepra_mp3 = b"ID3\x03\x00KhepraBoss-MPEG-Layer3-Stream".to_vec();
    engine.bgm_mut().stage_asset("music/KhepraBoss.mp3", khepra_mp3.clone());
    assert_eq!(engine.play_music(12), Ok(true));
    assert!(!engine.bgm().was_current_bon_decrypted());
    assert_eq!(engine.bgm().current_mp3_payload(), Some(khepra_mp3.as_slice()));

    // Idempotent re-trigger of already playing track 12 must NOT restart playback.
    assert_eq!(engine.play_music(12), Ok(false));
    assert_eq!(events.lock().unwrap().starts.len(), 1);
    assert_eq!(engine.bgm_mut().on_stream_completed(), Some(1));
    assert_eq!(engine.bgm_mut().on_stream_completed(), Some(2));
    assert_eq!(engine.bgm().loop_count(), 2);

    // Build a 600-byte MP3 payload spanning >3 170-byte rolling cipher blocks for dynamic `.bon` slot 13.
    let mut original_mp3 = b"ID3\x03\x00\x00\x00\x00\x00\x1F\xFF\xFB\x90\x64".to_vec();
    for step in 0_u16..586 {
        original_mp3.push((step.wrapping_mul(37) & 0xFF) as u8);
    }
    let mut encrypted_bon = original_mp3.clone();
    encode_bgm_bon_in_place(&mut encrypted_bon);
    assert_ne!(encrypted_bon, original_mp3);

    let virtual_mp3_path = "music\\derust_wave15_event13.mp3";
    let virtual_bon_path = "music\\derust_wave15_event13.bon";
    assert!(engine.bgm_mut().set_track_slot(13, virtual_mp3_path, virtual_mp3_path));
    engine.bgm_mut().set_asset_loader(Box::new(move |rel| {
        if rel.eq_ignore_ascii_case(virtual_bon_path) {
            Ok(encrypted_bon.clone())
        } else {
            Err(io::Error::new(io::ErrorKind::NotFound, "unexpected path"))
        }
    }));

    assert_eq!(engine.play_music(13), Ok(true));
    assert!(engine.bgm().is_playing());
    assert_eq!(engine.bgm().current_track(), Some(13));
    assert!(engine.bgm().was_current_bon_decrypted());
    assert_eq!(engine.bgm().current_mp3_payload(), Some(original_mp3.as_slice()));
    assert!(!Path::new(virtual_mp3_path).exists() && !Path::new("music/derust_wave15_event13.mp3").exists());

    engine.stop_bgm();
    assert!(!engine.bgm().is_playing());
    assert_eq!(engine.bgm().current_mp3_payload(), None);

    let log = events.lock().unwrap();
    assert_eq!(log.starts.len(), 2);
    assert_eq!(log.starts[1].0, 13);
    assert_eq!(log.starts[1].2, original_mp3);
    assert_approx(log.starts[1].3, 0.1, 1e-6);
    assert_eq!(log.stops, 2); // 1 on track 12 -> 13 switch + 1 on explicit stop_bgm()
    assert_eq!(log.loops, vec![(12, 1), (12, 2)]);
}

#[test]
fn audio_config_mute_toggles_and_music_txt_override_fallback() {
    let cfg = AudioConfig::from_centibels(true, true, 0, -2_000);
    assert_eq!((cfg.sfx_gain, cfg.output_sample_rate), (1.0, 44_100));
    assert_approx(cfg.bgm_gain, 0.1, 1e-6);

    let mut engine = AudioEngine::new(cfg);
    let wav = build_riff_wav(1, 1, 44_100, 8, &[255, 255, 255, 255]);
    engine.sfx_mut().register_wav(1, 2, &wav).unwrap();
    assert_eq!(engine.play_sfx_looped(1, 0.0, 0, 10), Some(0));
    engine.set_sfx_enabled(false);
    assert_eq!(engine.sfx().active_voice_count(), 0);
    assert_eq!(engine.play_sfx(1, 0.0, 0, 20), None);
    let mut silent = [1.0_f32; 4];
    engine.mix_stereo_interleaved(&mut silent);
    assert_eq!(silent, [0.0; 4]);

    // Music.txt override on slot 0 falls back to origin `music\login.mp3` when override file is absent.
    assert_eq!(engine.bgm_mut().load_music_txt("music\\missing_override.mp3\r\n"), 1);
    engine
        .bgm_mut()
        .stage_asset("music\\login.mp3", b"ID3-LoginDefault".to_vec());
    assert_eq!(engine.play_music(0), Ok(true));
    assert_eq!(engine.bgm().current_mp3_payload(), Some(b"ID3-LoginDefault".as_slice()));

    // Real 2-column `Music.txt` (`<key> <path>`) strips the key column and resolves the custom track path.
    engine.stop_bgm();
    engine
        .bgm_mut()
        .stage_asset("music/town01.mp3", b"ID3-TwoColArmia".to_vec());
    let two_col = "Thema            music\\\\login.mp3\r\nArmia            music\\\\town01.mp3\r\n";
    assert_eq!(engine.bgm_mut().load_music_txt(two_col), 2);
    assert_eq!(engine.play_music(1), Ok(true));
    assert_eq!(engine.bgm().current_mp3_payload(), Some(b"ID3-TwoColArmia".as_slice()));

    engine.set_bgm_enabled(false);
    assert!(!engine.bgm().is_playing());
    assert_eq!(engine.play_music(0), Ok(false));
    assert_eq!(engine.play_music(15), Err(AudioError::InvalidTrackIndex(15)));
}
