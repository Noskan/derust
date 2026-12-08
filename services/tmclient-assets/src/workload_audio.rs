//! Wave 14 deterministic audio workload exercising RIFF/WAVE chunk scanning, PCM buffer filling,
//! LRU/3D channel selection, `SoundList.txt` lookup, safe BGM `.bon` path resolution, and
//! 64 KiB rolling 170-byte `.bon` decoding (`scalar` `% 170` vs `soa` 170-byte SIMD chunks).

use crate::audio_wav::{
    SoundListTableSoA, compute_3d_sound_volume_db, fill_wav_pcm_buffer, is_any_channel_playing, parse_sound_list,
    scan_wav_chunks, select_sound_channel_lru,
};
use crate::bgm_codec::{
    BGM_BON_KEY, BgmTrackTable, decode_bgm_bon_in_place, decode_bgm_bon_scalar, resolve_bgm_bon_path,
    select_directshow_channel,
};
use crate::workload::{Fnv1a64, SplitMix64};

/// Pre-built deterministic Wave 14 audio fixture & reusable scratch buffers.
#[derive(Clone, Debug)]
pub struct AudioWorkloadArena {
    pub sound_list_txt: String,
    pub sound_soa: SoundListTableSoA,
    pub wav_blob: Vec<u8>,
    pub bgm_cipher_template: Vec<u8>,
    pub bgm_scratch: Vec<u8>,
    pub pcm_scratch: Vec<u8>,
    pub track_table: BgmTrackTable,
}

impl Default for AudioWorkloadArena {
    fn default() -> Self {
        let mut txt = String::with_capacity(2048);
        for idx in 1..=64_u32 {
            let ch = (idx % 4) + 1;
            txt.push_str(&format!("{idx} sound\\sfx_{idx:03}.wav {ch}\n"));
        }
        let sound_soa = parse_sound_list(&txt);

        let mut wav_blob = vec![0_u8; 44 + 2048];
        wav_blob[0..4].copy_from_slice(b"RIFF");
        wav_blob[4..8].copy_from_slice(&2084_u32.to_le_bytes());
        wav_blob[8..16].copy_from_slice(b"WAVEfmt ");
        wav_blob[16..20].copy_from_slice(&16_u32.to_le_bytes());
        wav_blob[20..22].copy_from_slice(&1_u16.to_le_bytes());
        wav_blob[22..24].copy_from_slice(&2_u16.to_le_bytes());
        wav_blob[24..28].copy_from_slice(&44_100_u32.to_le_bytes());
        wav_blob[28..32].copy_from_slice(&176_400_u32.to_le_bytes());
        wav_blob[32..34].copy_from_slice(&4_u16.to_le_bytes());
        wav_blob[34..36].copy_from_slice(&16_u16.to_le_bytes());
        wav_blob[36..40].copy_from_slice(b"data");
        wav_blob[40..44].copy_from_slice(&2048_u32.to_le_bytes());
        for (i, slot) in wav_blob[44..].iter_mut().enumerate() {
            *slot = ((i * 29 + 3) & 0xFF) as u8;
        }

        let mut bgm_cipher_template = vec![0_u8; 65_536];
        for (i, slot) in bgm_cipher_template.iter_mut().enumerate() {
            let plain = ((i * 13 + 7) & 0xFF) as u8;
            *slot = plain.wrapping_add(BGM_BON_KEY[i % BGM_BON_KEY.len()]);
        }

        let mut track_table = BgmTrackTable::default();
        track_table.set_slot(13, "music\\dyn_event13.mp3", "music\\dyn_event13.mp3");
        track_table.set_slot(14, "music\\dyn_boss14.wma", "music\\dyn_boss14.wma");

        Self {
            sound_list_txt: txt,
            sound_soa,
            wav_blob,
            bgm_cipher_template,
            bgm_scratch: vec![0_u8; 65_536],
            pcm_scratch: vec![0_u8; 4096],
            track_table,
        }
    }
}

/// Runs Workload 7 (Wave 14 RIFF/WAVE + LRU/3D sound channels + `SoundList` + BGM `.bon` codec).
pub fn run_workload_7_audio(
    seed: u32,
    audio: &mut AudioWorkloadArena,
    scalar_mode: bool,
    rng: &mut SplitMix64,
    fnv: &mut Fnv1a64,
    fsum: &mut f64,
) {
    // 1. SoundList lookup (scalar re-parse vs pre-indexed SoA) + LRU/3D channel selector
    let table_owned = if scalar_mode {
        Some(parse_sound_list(&audio.sound_list_txt))
    } else {
        None
    };
    let tbl = table_owned.as_ref().unwrap_or(&audio.sound_soa);
    let mut statuses = [1_u32, 1, 0, 1];
    let mut ticks = [10_u64, 5, 2, 8];
    for step in 0..16_u32 {
        let idx = ((rng.range(64) + 1) as usize).min(64);
        fnv.u8(tbl.channels[idx]);
        fnv.bytes(tbl.paths[idx].as_bytes());
        statuses[(step as usize) & 3] = rng.next_u32() & 1;
        ticks[(step as usize) & 3] = u64::from(seed) * 32 + u64::from(step);
        let ch = select_sound_channel_lru(&statuses, &ticks).unwrap_or(0);
        let playing = is_any_channel_playing(&statuses);
        let dist = (rng.range(300) as f32) * 0.1;
        let vol = compute_3d_sound_volume_db(-500, dist, 3.0, 25.0).unwrap_or(-10_000);
        fnv.i32((ch as i32) ^ (i32::from(playing) << 4) ^ vol);
        *fsum += f64::from(vol) * 0.0001;
    }

    // 2. RIFF/WAVE chunk scan & PCM buffer fill
    if let Ok(parsed) = scan_wav_chunks(&audio.wav_blob) {
        let copied = if scalar_mode {
            let mut tmp = vec![0_u8; 4096];
            let n = fill_wav_pcm_buffer(&audio.wav_blob, &parsed, &mut tmp, (seed & 1) != 0);
            fnv.u8(tmp[0]);
            fnv.u8(tmp[4095]);
            n
        } else {
            let n = fill_wav_pcm_buffer(&audio.wav_blob, &parsed, &mut audio.pcm_scratch, (seed & 1) != 0);
            fnv.u8(audio.pcm_scratch[0]);
            fnv.u8(audio.pcm_scratch[4095]);
            n
        };
        fnv.u32(copied as u32);
    }

    // 3. Safe BGM path resolution & 64 KiB .bon rolling byte decode (% 170 scalar vs 170-byte SIMD chunks)
    let track_idx = (seed % 15) as i32;
    if let Some((track_path, needs_conv)) = audio.track_table.resolve_play_track(track_idx, true)
        && let Ok(bon_path) = resolve_bgm_bon_path(track_path)
    {
        fnv.bytes(bon_path.as_bytes());
        fnv.u8(u8::from(needs_conv));
    }
    if let Some((ds_ch, next_cur)) = select_directshow_channel((seed & 3) == 0, 5, ((seed % 4) + 1) as i32) {
        fnv.i32((ds_ch as i32) ^ (next_cur << 8));
    }

    if scalar_mode {
        let mut buf = audio.bgm_cipher_template.clone();
        buf[0] = buf[0].wrapping_add(seed as u8);
        decode_bgm_bon_scalar(&mut buf);
        fnv.u32(u32::from(buf[0]) | (u32::from(buf[170]) << 8) | (u32::from(buf[65_535]) << 16));
    } else {
        audio.bgm_scratch.copy_from_slice(&audio.bgm_cipher_template);
        audio.bgm_scratch[0] = audio.bgm_scratch[0].wrapping_add(seed as u8);
        decode_bgm_bon_in_place(&mut audio.bgm_scratch);
        fnv.u32(
            u32::from(audio.bgm_scratch[0])
                | (u32::from(audio.bgm_scratch[170]) << 8)
                | (u32::from(audio.bgm_scratch[65_535]) << 16),
        );
    }
}
