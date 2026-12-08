#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_common::app_config::{
    CONFIG_BIN_BYTES, DEMO_ACTOR_BYTES, DemoActorRecord, MAX_ITEMLIST_LEN, MAX_RES_PRESETS, RES_LIST,
    adjust_mipmap_for_vram, bgm_volume_db, clamp_res_index, compute_group_schedule, decode_app_config,
    decode_demo_actors, encode_app_config, font_size_for_width, is_castle, map_group_row_to_index, parse_sn_bin,
    resolve_demo_mount, resolve_resolution, sanitize_item_index, sound_volume_db, trim_music_config_line,
};

#[test]
fn bug1_regression_truncated_config_and_oob_res_index() {
    // Regression for NewApp.cpp:267-273, 297, 356-358:
    // Missing/truncated Config.bin (< 30 bytes) must never read uninitialized stack or OOB stResList.
    let empty_cfg = decode_app_config(&[], 1);
    assert_eq!(empty_cfg.version, 7000);
    assert_eq!(empty_cfg.res_index, 7);
    assert_eq!(
        (empty_cfg.screen_width, empty_cfg.screen_height, empty_cfg.color_bit),
        (800, 600, 32)
    );
    assert_eq!(empty_cfg.fullscreen, 0);

    let mut auto_fs_words = empty_cfg.raw_config;
    auto_fs_words[8] = -1;
    let auto_fs_cfg = decode_app_config(&encode_app_config(7000, &auto_fs_words), 1);
    assert_eq!(auto_fs_cfg.fullscreen, 1);

    let short_cfg = decode_app_config(&[0x58, 0x1B, 0x00, 0x00], 0);
    assert_eq!(short_cfg.res_index, 7);
    assert_eq!(short_cfg.fullscreen, 0);

    // Crafted Config.bin with negative / >11 nResIndex and out-of-range brightness
    let mut words = [0_i16; 14];
    words[0] = 0; // Legacy NewApp.cpp read stResList[-1]!
    words[1] = 9; // smooth > 2
    words[2] = 80;
    words[3] = 50;
    words[5] = -40; // bright < 0
    words[6] = 1; // cursor_type 0
    words[8] = 0; // fullscreen (raw == 0 => true)
    words[10] = 1; // camera_rot
    words[11] = 1; // dxt disabled
    let encoded = encode_app_config(7001, &words);
    assert_eq!(encoded.len(), CONFIG_BIN_BYTES);
    let dec = decode_app_config(&encoded, 0);
    assert_eq!(dec.version, 7001);
    assert_eq!(dec.res_index, 1);
    assert_eq!((dec.screen_width, dec.screen_height), (640, 480));
    assert_eq!(dec.font_size, 10);
    assert_eq!(dec.smooth, 2);
    assert_eq!(dec.bright, 0);
    assert_eq!(dec.cursor_type, 0);
    assert_eq!(dec.fullscreen, 1);
    assert_eq!(dec.camera_rot, 1);
    assert_eq!(dec.dxt_enabled, 0);

    // Upper-bound clamp nResIndex = 999 -> 11 (3200x2400, font 24)
    words[0] = 999;
    words[5] = 999;
    words[6] = 2;
    words[8] = 1;
    let dec_hi = decode_app_config(&encode_app_config(7000, &words), 1);
    assert_eq!(dec_hi.res_index, 11);
    assert_eq!((dec_hi.screen_width, dec_hi.screen_height), (3200, 2400));
    assert_eq!(dec_hi.font_size, 24);
    assert_eq!(dec_hi.bright, 100);
    assert_eq!(dec_hi.cursor_type, 2);
    assert_eq!(dec_hi.fullscreen, 0);
}

#[test]
fn font_vram_audio_and_music_line_helpers_cover_all_tiers() {
    assert_eq!(font_size_for_width(640), 10);
    assert_eq!(font_size_for_width(800), 12);
    assert_eq!(font_size_for_width(1024), 14);
    assert_eq!(font_size_for_width(1280), 20);
    assert_eq!(font_size_for_width(1600), 24);

    assert_eq!(adjust_mipmap_for_vram(128, 35), 35);
    assert_eq!(adjust_mipmap_for_vram(60, 35), 20);
    assert_eq!(adjust_mipmap_for_vram(60, 15), 15);
    assert_eq!(adjust_mipmap_for_vram(52, 15), 10);
    assert_eq!(adjust_mipmap_for_vram(32, 15), 0);

    assert_eq!(sound_volume_db(0), -2500);
    assert_eq!(sound_volume_db(100), 0);
    assert_eq!(sound_volume_db(500), 0);
    assert_eq!(bgm_volume_db(-500), -10_000);
    assert_eq!(bgm_volume_db(100), 0);

    // Regression for NewApp.cpp:646 stack over-read on short MusicConfig.txt lines
    assert_eq!(trim_music_config_line(b""), b"");
    assert_eq!(trim_music_config_line(b"short\r\n"), b"");
    assert_eq!(trim_music_config_line(b"0123456789ABCDEFG\r\n"), b"");
    assert_eq!(
        trim_music_config_line(b"TITLE_BGM_FILE = sound\\bgm01.mp3\r\n\0garbage"),
        b"sound\\bgm01.mp3"
    );
}

#[test]
fn sn_bin_group_schedule_row_mapping_castle_and_demo_actors() {
    let mut raw_sn = [0_u8; 143];
    for (idx, slot) in raw_sn[..99].as_chunks_mut::<9>().0.iter_mut().enumerate() {
        slot.fill(b'A' + idx as u8);
    }
    let counts_in = [3_i32, 1, 2, 0, 0, 0, 0, 0, 0, 4, 0];
    for (chunk, &c) in raw_sn[99..].as_chunks_mut::<4>().0.iter_mut().zip(counts_in.iter()) {
        *chunk = c.to_le_bytes();
    }
    let sn = parse_sn_bin(&raw_sn);
    for slot in &sn.group_names {
        assert_eq!(slot[8], 0);
    }
    assert_eq!(sn.server_counts, counts_in);

    // Short sn.bin (< 99 bytes) safely zero-fills counts
    let sn_short = parse_sn_bin(&[b'Z'; 12]);
    assert_eq!(sn_short.server_counts, [0; 11]);

    let mut has_url = [true, true, true, true, false, false, false, false, false, true, false];
    let sub_counts = [4_u8, 5, 3, 2, 0, 0, 0, 0, 0, 6];
    let sched = compute_group_schedule(&sn.server_counts, &has_url, &sub_counts, 12);
    assert_eq!(sched.admit_group, 3);
    assert_eq!(sched.max_group, 9);
    assert_eq!(sched.daily_channel[0], 4); // 12 % 4 == 0 -> count (4)
    assert_eq!(sched.daily_channel[1], 2); // 12 % 5 == 2

    has_url = [true; 11];
    has_url[9] = false;
    let sched_all = compute_group_schedule(&[1, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0], &has_url, &sub_counts, 5);
    assert_eq!(sched_all.max_group, 8);

    assert_eq!(map_group_row_to_index(3, 0, &sn.server_counts), Some(1));
    assert_eq!(map_group_row_to_index(3, -1, &sn.server_counts), None);
    assert_eq!(map_group_row_to_index(3, 9, &sn.server_counts), None);
    assert_eq!(map_group_row_to_index(4, 0, &sn.server_counts), None); // count == 0 -> -1

    assert!(is_castle(0, 1));
    assert!(!is_castle(0, 0));
    assert!(is_castle(14, 0));
    assert!(is_castle(14, 1));
    assert!(!is_castle(5, 1));

    // Demo mount & 60-byte actor decoder with OOB item clamping
    assert_eq!(resolve_demo_mount(100), None);
    assert_eq!(resolve_demo_mount(2367), Some((322, 7, 2)));
    assert_eq!(resolve_demo_mount(2373), Some((328, 13, 3)));
    assert_eq!(resolve_demo_mount(2970), Some((925, 610, 0)));

    let mut rec = [0_u8; DEMO_ACTOR_BYTES + 7];
    let fields: [i32; 8] = [101, -55, 99999, 412, 801, 802, 300, 2367];
    for (dst, &v) in rec[..32].as_chunks_mut::<4>().0.iter_mut().zip(fields.iter()) {
        *dst = v.to_le_bytes();
    }
    rec[32..36].copy_from_slice(&2112.5_f32.to_le_bytes());
    rec[36..40].copy_from_slice(&2048.0_f32.to_le_bytes());
    rec[40..44].copy_from_slice(&2120.0_f32.to_le_bytes());
    rec[44..48].copy_from_slice(&2050.0_f32.to_le_bytes());
    rec[48..52].copy_from_slice(&90_i32.to_le_bytes());
    rec[52..56].copy_from_slice(&4_i32.to_le_bytes());
    rec[56..60].copy_from_slice(&1_i32.to_le_bytes());

    let mut out = [DemoActorRecord::default(); 2];
    let n = decode_demo_actors(&rec, &mut out);
    assert_eq!(n, 1);
    assert_eq!(out[0].equip, [101, 0, 0, 412, 801, 802]);
    assert_eq!(out[0].sanc, 255);
    assert_eq!(out[0].mount, 2367);
    assert_eq!(out[0].pos, [2112.5, 2048.0]);
    assert_eq!(out[0].angle_deg, 90);
}

proptest! {
    #[test]
    fn prop_resolution_and_config_never_out_of_bounds(
        raw_res in any::<i32>(),
        blob in prop::collection::vec(any::<u8>(), 0..64),
        def_fs in 0..=1_i32,
        raw_item in any::<i32>(),
    ) {
        let clamped = clamp_res_index(raw_res);
        prop_assert!((1..=MAX_RES_PRESETS).contains(&clamped));
        let (w, h, bpp) = resolve_resolution(raw_res);
        prop_assert!(RES_LIST.contains(&(w, h, bpp)));

        let cfg = decode_app_config(&blob, def_fs);
        prop_assert!((1..=MAX_RES_PRESETS).contains(&cfg.res_index));
        prop_assert!((0..=100).contains(&cfg.bright));
        prop_assert!((0..=2).contains(&cfg.smooth));

        let idx = sanitize_item_index(raw_item);
        prop_assert!(idx < MAX_ITEMLIST_LEN as usize);
    }
}
