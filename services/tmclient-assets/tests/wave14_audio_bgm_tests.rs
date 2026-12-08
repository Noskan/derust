//! Wave 14 unit, latent-bug regression, and `proptest` tests for `audio_wav` and `bgm_codec`.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_assets::audio_wav::{
    DSBVOLUME_MIN, MAX_SOUND_PATH_BYTES, MAX_SOUNDLIST, clamp_dsound_volume, compute_3d_sound_volume_db,
    fill_wav_pcm_buffer, is_any_channel_playing, parse_sound_list, scan_wav_chunks, select_sound_channel_lru,
};
use tmclient_assets::bgm_codec::{
    BGM_BON_KEY, BgmTrackTable, DEFAULT_BGM_TRACKS, MAX_BGM_PATH_LEN, decode_bgm_bon_in_place, decode_bgm_bon_scalar,
    encode_bgm_bon_in_place, requires_dynamic_bgm_convert, resolve_bgm_bon_path, resolve_bgm_media_path,
    select_directshow_channel,
};

fn build_wav(tag: u16, ch: u16, srate: u32, bits: u16, extra: Option<&[u8]>, junk_odd: bool, pcm: &[u8]) -> Vec<u8> {
    let mut sub = Vec::new();
    if junk_odd {
        sub.extend_from_slice(b"JUNK");
        sub.extend_from_slice(&3_u32.to_le_bytes());
        sub.extend_from_slice(&[0xAA, 0xBB, 0xCC, 0x00]); // 3 payload + 1 RIFF word-alignment pad
    }
    sub.extend_from_slice(b"fmt ");
    let fmt_len = 16 + extra.map_or(0, |e| 2 + e.len());
    sub.extend_from_slice(&(fmt_len as u32).to_le_bytes());
    sub.extend_from_slice(&tag.to_le_bytes());
    sub.extend_from_slice(&ch.to_le_bytes());
    sub.extend_from_slice(&srate.to_le_bytes());
    let blk = ch.saturating_mul((bits / 8).max(1));
    sub.extend_from_slice(&(srate.saturating_mul(u32::from(blk))).to_le_bytes());
    sub.extend_from_slice(&blk.to_le_bytes());
    sub.extend_from_slice(&bits.to_le_bytes());
    if let Some(e) = extra {
        sub.extend_from_slice(&(e.len() as u16).to_le_bytes());
        sub.extend_from_slice(e);
        if fmt_len & 1 == 1 {
            sub.push(0);
        }
    }
    sub.extend_from_slice(b"data");
    sub.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    sub.extend_from_slice(pcm);

    let mut out = Vec::with_capacity(12 + sub.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + sub.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(&sub);
    out
}

#[test]
fn bug2_regression_wav_extra_bytes_playing_bitmask_lru_and_soundlist_bounds() {
    // 1. Non-PCM WAVEFORMATEX with cbSize extra bytes (previously overflowed 18-byte `new tWAVEFORMATEX()`!)
    let adpcm_extra = [0x12_u8, 0x34, 0x56, 0x78, 0x9A];
    let wav = build_wav(2, 1, 22_050, 8, Some(&adpcm_extra), true, &[10, 20, 30]);
    let parsed = scan_wav_chunks(&wav).unwrap();
    assert_eq!(parsed.format.format_tag, 2);
    assert_eq!(parsed.format.extra_bytes, adpcm_extra);
    assert_eq!(parsed.data_len, 3);

    // 8-bit unsigned silence fill uses 0x80 (128), 16-bit uses 0x00, looped fill repeats seamlessly
    let mut dst8 = [0_u8; 6];
    assert_eq!(fill_wav_pcm_buffer(&wav, &parsed, &mut dst8, false), 3);
    assert_eq!(dst8, [10, 20, 30, 0x80, 0x80, 0x80]);
    assert_eq!(fill_wav_pcm_buffer(&wav, &parsed, &mut dst8, true), 6);
    assert_eq!(dst8, [10, 20, 30, 10, 20, 30]);

    let wav16_empty = build_wav(1, 2, 44_100, 16, None, false, &[]);
    let p16 = scan_wav_chunks(&wav16_empty).unwrap();
    let mut dst16 = [0xFF_u8; 4];
    assert_eq!(fill_wav_pcm_buffer(&wav16_empty, &p16, &mut dst16, true), 0);
    assert_eq!(dst16, [0, 0, 0, 0]);

    // Truncated & malformed RIFF/WAVE inputs rejected cleanly
    assert!(scan_wav_chunks(b"short").is_err());
    assert!(scan_wav_chunks(b"NOT_RIFFWAVE").is_err());
    let mut bad_cb = build_wav(2, 1, 22_050, 16, Some(&[1, 2]), false, &[1, 2]);
    // Corrupt cbSize to 500 inside a 20-byte fmt chunk
    bad_cb[36..38].copy_from_slice(&500_u16.to_le_bytes());
    assert!(scan_wav_chunks(&bad_cb).is_err());
    assert!(scan_wav_chunks(&build_wav(1, 0, 44_100, 16, None, false, &[1, 2])).is_err());

    // 2. Playing status bitmask (`(status & 1) != 0` instead of `dwStatus % 1 != 0`) & LRU selector
    assert!(!is_any_channel_playing(&[0, 2, 4]));
    assert!(is_any_channel_playing(&[0, 3, 0]));
    assert_eq!(select_sound_channel_lru(&[], &[]), None);
    assert_eq!(select_sound_channel_lru(&[1, 0, 1], &[99, 50, 10]), Some(1));
    assert_eq!(select_sound_channel_lru(&[1, 1, 1], &[99, 12, 45]), Some(1));

    assert_eq!(clamp_dsound_volume(500), 0);
    assert_eq!(clamp_dsound_volume(-20_000), DSBVOLUME_MIN);
    assert_eq!(compute_3d_sound_volume_db(-200, 30.0, 2.0, 20.0), None);
    assert_eq!(compute_3d_sound_volume_db(-200, 1.5, 2.0, 20.0), Some(-200));
    assert!(compute_3d_sound_volume_db(-200, 11.0, 2.0, 20.0).unwrap() < -200);

    // 3. SoundList.txt parser bounds (ignores index <= 0, >= 512, or >255-byte overflow paths)
    let overlong = "a".repeat(MAX_SOUND_PATH_BYTES + 5);
    let txt =
        format!("0 zero.wav 1\n6 sound\\waterfall.wav 4\n512 oob.wav 2\n7 {overlong} 2\n39 sound\\fountain.wav 99\n");
    let tbl = parse_sound_list(&txt);
    assert_eq!(tbl.valid_count, 2);
    assert!(!tbl.present[0] && !tbl.present[7] && tbl.present[6] && tbl.present[39]);
    assert_eq!(
        (tbl.paths[6].as_str(), tbl.channels[6], tbl.channels[39]),
        ("sound\\waterfall.wav", 4, 32)
    );
    assert_eq!(tbl.paths.len(), MAX_SOUNDLIST);
}

#[test]
fn bug3_regression_convert_bgm_path_resolver_no_format_string_or_crash_and_track_table() {
    // Legacy ConvertBGM crashed immediately via `(char*)szTemp[nLenF + 3]` and used szFileName as printf format!
    let tricky = "music\\special_%s_%n_track13.mp3";
    let bon = resolve_bgm_bon_path(tricky).unwrap();
    assert_eq!(bon, "music\\special_%s_%n_track13.bon");
    assert_eq!(resolve_bgm_media_path(&bon, "mp3").unwrap(), tricky);
    assert_eq!(
        resolve_bgm_media_path(&bon, ".wma").unwrap(),
        "music\\special_%s_%n_track13.wma"
    );

    // Reject empty, dotless, hidden-only `.mp3`, interior NUL, and >255-byte paths
    assert!(resolve_bgm_bon_path("").is_err());
    assert!(resolve_bgm_bon_path("music\\no_ext").is_err());
    assert!(resolve_bgm_bon_path("music\\.mp3").is_err());
    assert!(resolve_bgm_bon_path("music\\trailing.").is_err());
    assert!(resolve_bgm_bon_path("music\\bad\0name.mp3").is_err());
    assert!(resolve_bgm_bon_path(&format!("{}.mp3", "x".repeat(MAX_BGM_PATH_LEN))).is_err());
    assert!(resolve_bgm_media_path("music\\ok.bon", "bad/ext").is_err());

    // BGM track table & DirectShow channel ring
    let mut table = BgmTrackTable::default();
    assert_eq!(table.origin_paths[0], DEFAULT_BGM_TRACKS[0]);
    assert_eq!(table.resolve_play_track(0, false), Some(("music\\login.mp3", false)));
    assert_eq!(table.resolve_play_track(13, true), None);
    assert!(table.set_slot(13, "music\\dyn13.mp3", "music\\custom13.mp3"));
    assert!(!table.set_slot(15, "oob.mp3", "oob.mp3"));
    assert_eq!(table.resolve_play_track(13, true), Some(("music\\custom13.mp3", true)));
    assert_eq!(table.resolve_play_track(13, false), Some(("music\\dyn13.mp3", true)));
    assert!(requires_dynamic_bgm_convert(13) && requires_dynamic_bgm_convert(14) && !requires_dynamic_bgm_convert(12));

    assert_eq!(select_directshow_channel(true, 5, 3), Some((0, 3)));
    assert_eq!(select_directshow_channel(false, 1, 1), None);
    assert_eq!(select_directshow_channel(false, 5, 4), Some((4, 1)));
    assert_eq!(select_directshow_channel(false, 5, 2), Some((2, 3)));
}

proptest! {
    #[test]
    fn prop_bgm_bon_chunked_matches_scalar_and_roundtrips(payload in proptest::collection::vec(any::<u8>(), 0..1200)) {
        let mut enc = payload.clone();
        encode_bgm_bon_in_place(&mut enc);
        if !payload.is_empty() {
            prop_assert_eq!(enc[0], payload[0].wrapping_add(BGM_BON_KEY[0]));
        }
        let mut dec_simd = enc.clone();
        let mut dec_scalar = enc;
        decode_bgm_bon_in_place(&mut dec_simd);
        decode_bgm_bon_scalar(&mut dec_scalar);
        prop_assert_eq!(&dec_simd, &dec_scalar);
        prop_assert_eq!(&dec_simd, &payload);
    }

    #[test]
    fn prop_arbitrary_wav_and_bgm_paths_never_panic(
        raw in proptest::collection::vec(any::<u8>(), 0..512),
        path in "\\PC{0,300}",
    ) {
        let _ = scan_wav_chunks(&raw);
        if let Ok(bon) = resolve_bgm_bon_path(&path) {
            prop_assert!(bon.ends_with(".bon") && bon.len() <= MAX_BGM_PATH_LEN);
        }
    }
}
