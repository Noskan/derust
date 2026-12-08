#![forbid(unsafe_code)]

use std::process::Command;

use proptest::prelude::*;
use tmclient_scene::select_char_fsm::{
    KeypadSubmitOutcome, MAX_KEYPASS_DIGITS, VIRTUAL_KEY_COUNT, VirtualKeypadState, resolve_char_creation_slot,
    resolve_kingdom_flag_texture, resolve_selchar_class_display, validate_char_login, validate_char_slot_index,
    validate_character_name,
};
use tmclient_scene::select_server_fsm::{
    ChannelEntryView, ChannelLoadBand, GroupChannelQuery, classify_channel_load, compute_login_panel_argb,
    compute_server_panel_argb, eval_channel_castle, evaluate_login_attempt, format_channel_label,
    parse_adapter_guid_words, parse_and_classify_group_channels, should_force_enable_login, validate_channel_selection,
};
use tmclient_scene::workload_wave11::{Wave11SceneArena, run_wave11_scene_seed};

#[test]
fn bug2_regression_virtual_keypad_bounds_and_pin_fsm() {
    // Regression for TMSelectCharScene.cpp:1869 overlapping sprintf_s UB + unchecked keybuf[num]
    let mut kp = VirtualKeypadState::default();
    let mut mask = [0_u8; VIRTUAL_KEY_COUNT];
    assert_eq!(kp.push_button(-1, &mut mask), None);
    assert_eq!(kp.push_button(10, &mut mask), None);
    assert_eq!(kp.push_button(i32::MIN, &mut mask), None);
    assert_eq!(kp.push_button(i32::MAX, &mut mask), None);

    // Fewer than 4 digits -> submit ignored
    assert_eq!(kp.push_button(0, &mut mask), Some(1));
    assert_eq!(kp.push_button(1, &mut mask), Some(2));
    assert_eq!(kp.push_button(2, &mut mask), Some(3));
    assert_eq!(kp.submit(false), KeypadSubmitOutcome::Ignored);
    assert_eq!(kp.submit(true), KeypadSubmitOutcome::Ignored);

    // Up to 6 digits accepted, 7th rejected cleanly
    assert_eq!(kp.push_button(3, &mut mask), Some(4));
    assert_eq!(kp.push_button(4, &mut mask), Some(5));
    assert_eq!(kp.push_button(9, &mut mask), Some(6));
    assert_eq!(kp.push_button(5, &mut mask), None);
    assert_eq!(&kp.keypass[..6], b"123450");
    assert_eq!(&mask[..6], b"******");

    // Unlock button (66433) from state 0 -> state 2
    match kp.submit(false) {
        KeypadSubmitOutcome::SendPasswordPacket { password, state } => {
            assert_eq!(&password[..6], b"123450");
            assert_eq!(state, 0);
        }
        other => panic!("unexpected outcome: {other:?}"),
    }
    assert_eq!(kp.account_lock, 2);
    assert_eq!(kp.submit(false), KeypadSubmitOutcome::Ignored);
    assert_eq!(kp.submit(true), KeypadSubmitOutcome::Ignored);

    // Change PIN flow: state 0 -> 3, then server ack sets 4 -> PromptConfirmNewPin (5) -> mismatch / match
    kp.account_lock = 0;
    assert!(matches!(
        kp.submit(true),
        KeypadSubmitOutcome::SendPasswordPacket { state: 0, .. }
    ));
    assert_eq!(kp.account_lock, 3);

    kp.account_lock = 4;
    assert_eq!(kp.submit(true), KeypadSubmitOutcome::PromptConfirmNewPin);
    assert_eq!(kp.account_lock, 5);
    for btn in [8, 8, 8, 8] {
        let _ = kp.push_button(btn, &mut mask);
    }
    assert_eq!(kp.submit(true), KeypadSubmitOutcome::ConfirmMismatchCleared);

    // Re-enter matching 4-digit PIN in state 4 -> 5
    kp.account_lock = 4;
    for btn in [0, 1, 2, 3] {
        let _ = kp.push_button(btn, &mut mask);
    }
    assert_eq!(kp.submit(true), KeypadSubmitOutcome::PromptConfirmNewPin);
    for btn in [0, 1, 2, 3] {
        let _ = kp.push_button(btn, &mut mask);
    }
    assert!(matches!(
        kp.submit(true),
        KeypadSubmitOutcome::SendPasswordPacket { state: 1, .. }
    ));

    // Shuffle permutation contains every digit 0..=9 exactly once
    kp.reset_with_entropy(&[3, 1, 4, 1, 5, 9, 2, 6, 5, 3]);
    let mut seen = [false; 10];
    for &d in &kp.keybuf {
        seen[d as usize] = true;
    }
    assert!(seen.iter().all(|&x| x));
}

#[test]
fn server_channels_login_alpha_guid_and_char_slots() {
    assert!(eval_channel_castle(1, 1, 0, 1));
    assert!(!eval_channel_castle(1, 8, 0, 1));
    assert!(eval_channel_castle(-1, -1, 0, 2));
    assert_eq!(classify_channel_load(-1).0, ChannelLoadBand::Offline);
    assert_eq!(classify_channel_load(0).0, ChannelLoadBand::Normal);
    assert_eq!(classify_channel_load(450).0, ChannelLoadBand::Busy);
    assert_eq!(classify_channel_load(600).0, ChannelLoadBand::Full);

    let mut lbl = [0_u8; 64];
    let n0 = format_channel_label(b"MALECH", b"", 0, 10, &mut lbl);
    assert_eq!(&lbl[..n0], b"MALECH-0");
    let n1 = format_channel_label(b"MALECH", b"NOVATO\0", 1, 700, &mut lbl);
    assert_eq!(&lbl[..n1], b"MALECH-NOVATO");
    let n2 = format_channel_label(b"MALECH", b"", 2, 650, &mut lbl);
    assert_eq!(&lbl[..n2], b"MALECH-2      FULL");

    let empty_ch = ChannelEntryView {
        channel_num: 0,
        clamped_users: 0,
        connected: false,
        is_castle: false,
        texture_set: 0,
        server_age: 0,
        band: ChannelLoadBand::Offline,
        color_argb: 0,
        label: [0; 64],
        label_len: 0,
    };
    let mut entries = [empty_ch; 10];
    let sub_names = [[0_u8; 9]; 10];
    let mut has_ip = [false; 10];
    has_ip[0] = true;
    has_ip[1] = true;
    let q = GroupChannelQuery {
        serv_htm: b"120\n640\n",
        group_idx: 1,
        admit_enabled: false,
        admit_group: 1,
        daily_channel: 1,
        fallback_week: 14,
        group_name: b"ALASTAR",
        sub_names: &sub_names,
        channel_has_ip: &has_ip,
    };
    assert_eq!(parse_and_classify_group_channels(&q, &mut entries), 2);
    assert_eq!(entries[0].texture_set, -1);
    assert_eq!(entries[1].band, ChannelLoadBand::Full);

    assert_eq!(validate_channel_selection(-1, 1, true, 10), Err(24));
    assert_eq!(validate_channel_selection(0, 1, false, 10), Err(24));
    assert_eq!(validate_channel_selection(0, 1, true, 600), Err(25));
    assert_eq!(validate_channel_selection(0, 1, true, 599), Ok(()));

    assert!(matches!(
        evaluate_login_attempt(5000, 1000, b"1234567890123", b"pass"),
        tmclient_scene::select_server_fsm::LoginAttemptOutcome::InvalidInput { msg_table_idx: 4 }
    ));
    assert!(matches!(
        evaluate_login_attempt(5000, 1000, b"hero1", b"123"),
        tmclient_scene::select_server_fsm::LoginAttemptOutcome::InvalidInput { msg_table_idx: 5 }
    ));

    assert_eq!(compute_server_panel_argb(0, 500, 1000, false, true), 0);
    assert_eq!(compute_server_panel_argb(0, 500, 1000, true, false), 0xFFFF_FFFF);
    assert_eq!(compute_server_panel_argb(100, 2000, 1000, false, false), 0xFFFF_FFFF);
    assert_eq!(compute_server_panel_argb(100, 500, 1000, false, false), 0xFFFF_FFFF);
    assert_eq!(compute_login_panel_argb(0, 500, 1000, true), Some(0xFFFF_FFFF));
    assert_eq!(compute_login_panel_argb(100, 2000, 1000, true), None);
    assert!(compute_login_panel_argb(100, 500, 1000, true).is_some());

    let guid = parse_adapter_guid_words(b"{AABBCCDD-0011-2233-4455-66778899AABB}");
    assert_eq!(guid, [0xAABB_CCDD, 0x0011_2233, 0x4455_6677, 0x8899_AABB]);
    assert!(!should_force_enable_login(5000, 1000));
    assert!(should_force_enable_login(8000, 1000));

    // Character name, login, creation, class & kingdom flag
    assert_eq!(validate_character_name(b"", b""), Err(15));
    assert_eq!(validate_character_name(b"a", b"a"), Err(15)); // 1-byte input without strlen-1 wrap!
    assert_eq!(validate_character_name(b"bad!name", b"bad!name"), Err(17));
    assert_eq!(validate_character_name(b"Hero1", b"****1"), Err(17));
    assert_eq!(
        validate_char_login(0, 2500, 1000, &[true, false, false, false]),
        Err(None)
    );
    assert_eq!(
        validate_char_login(4, 5000, 1000, &[true, false, false, false]),
        Err(Some(14))
    );
    assert_eq!(
        validate_char_login(1, 5000, 1000, &[true, false, false, false]),
        Err(None)
    );
    assert_eq!(validate_char_login(0, 5000, 1000, &[true, false, false, false]), Ok(0));

    assert_eq!(resolve_char_creation_slot(&[true; 4], -1), Err(Some(14)));
    assert_eq!(resolve_char_creation_slot(&[true; 4], 2), Err(None));
    assert_eq!(resolve_char_creation_slot(&[true, false, true, false], 2), Ok((1, 2)));
    assert_eq!(validate_char_slot_index(-1), None);
    assert_eq!(validate_char_slot_index(4), None);
    assert_eq!(validate_char_slot_index(3), Some(3));

    assert_eq!(resolve_selchar_class_display(21, 0), (2, false, 21));
    assert_eq!(resolve_selchar_class_display(51, 0), (0, true, 51));
    assert_eq!(resolve_selchar_class_display(7, 9), (1, false, 7));
    assert_eq!(resolve_selchar_class_display(3, 9), (2, false, 9));
    assert_eq!(resolve_kingdom_flag_texture(false, 2, 3503), None);
    assert_eq!(resolve_kingdom_flag_texture(true, 19, 3503), None);
    assert_eq!(resolve_kingdom_flag_texture(true, 2, 3504), Some(33));
    assert_eq!(resolve_kingdom_flag_texture(true, 7, 3504), Some(7));
}

#[test]
fn wave11_scene_workload_and_cli_modes_match() {
    let mut arena = Wave11SceneArena::default();
    for seed in 0..8 {
        assert_eq!(
            run_wave11_scene_seed(seed, &mut arena, true),
            run_wave11_scene_seed(seed, &mut arena, false)
        );
    }
    let bin = env!("CARGO_BIN_EXE_tmclient-scene-cli");
    let out_scalar = Command::new(bin)
        .args(["--bench", "--mode", "scalar", "--seeds", "4", "--iters", "2"])
        .output()
        .expect("run scalar cli");
    assert!(out_scalar.status.success());
    assert!(String::from_utf8_lossy(&out_scalar.stdout).contains("wall_ms="));
    let out_parity = Command::new(bin)
        .args(["--mode", "soa", "--seeds", "4", "--parity"])
        .output()
        .expect("run parity cli");
    assert!(out_parity.status.success());
    assert!(String::from_utf8_lossy(&out_parity.stdout).contains("seed=000"));
}

proptest! {
    #[test]
    fn prop_keypad_never_overflows_or_panics(buttons in prop::collection::vec(-50..50_i32, 0..24)) {
        let mut kp = VirtualKeypadState::default();
        let mut mask = [0_u8; VIRTUAL_KEY_COUNT];
        for b in buttons {
            if let Some(n) = kp.push_button(b, &mut mask) {
                prop_assert!((1..=MAX_KEYPASS_DIGITS).contains(&n));
            }
        }
        prop_assert!(kp.keypass_len <= MAX_KEYPASS_DIGITS);
    }
}
