#![forbid(unsafe_code)]

use std::process::Command;

use proptest::prelude::*;
use tmclient_ui::camera_batch_soa::Wave11UiArenaSoA;
use tmclient_ui::field_input_router::{
    FieldHotkeyAction, FieldKeyDownAction, FieldTransitionTimers, MOTION_NONE, MOTION_PUNEND, MOTION_PUNISH,
    MOTION_PUNISHING, MOTION_SEAT, MOTION_SEATING, MOTION_STAND03, is_transition_input_locked, next_chat_list_metrics,
    resolve_numpad_emote_motion, resolve_short_skill_index, route_accel_command, route_char_hotkey,
    route_keydown_hotkey,
};
use tmclient_ui::key_tracker::{
    CameraStepInput, ESCENE_FIELD, KEY_STATE_LEN, KeyStateTracker, MouseSampleInput, apply_key_transition,
    normalize_mouse_sample, resolve_ctrl_keydown_accel, step_camera_orbit_and_zoom,
};
use tmclient_ui::panel_coordinator::{
    ACT_CLOSE_AUTOTRADE, ACT_CLOSE_GAMBLE, ACT_CLOSE_INPUT_COIN, ACT_CLOSE_TRADE, ACT_SEND_CLOSE_TRADE,
    EscCascadeAction, PNL_AUTOTRADE, PNL_CARGO, PNL_CARGO1, PNL_CHAR, PNL_FIREWORK, PNL_GAMBLE, PNL_HELLGATE, PNL_HELP,
    PNL_INPUTGOLD, PNL_INVEN, PNL_ITEMMIX, PNL_ITEMMIX4, PNL_MISSION, PNL_MRMIX, PNL_MSG, PNL_MSGBOX, PNL_PARTY,
    PNL_PGT, PNL_PORTAL, PNL_QOL, PNL_QUEST, PNL_SERVER, PNL_SHOP, PNL_SKILL, PNL_SYSTEM, PNL_TOTO, PNL_TRADE, PNL_WEB,
    StationPanelKind, eval_esc_cascade, eval_set_commerce_panel, eval_set_station_panel, eval_toggle_inventory,
};
use tmclient_ui::workload_wave11::run_wave11_ui_seed;

#[test]
fn bug3_regression_null_panel_masks_and_all_panel_transitions() {
    // Regression for TMFieldScene_Panels.cpp:79-112: null Gamble/Mix/Mission pointers
    // represented by zero bits in present_mask must never corrupt state or panic.
    let open_nulls = eval_toggle_inventory(PNL_GAMBLE | PNL_AUTOTRADE, PNL_INVEN);
    assert_eq!(open_nulls.visible_mask, PNL_INVEN);
    assert_eq!(open_nulls.actions & ACT_CLOSE_GAMBLE, 0);

    let all_pres = 0x1FFF_FFFF;
    let open_with_gamble = eval_toggle_inventory(PNL_INVEN | PNL_GAMBLE | PNL_AUTOTRADE, all_pres);
    assert_ne!(open_with_gamble.visible_mask & PNL_INVEN, 0);
    assert_ne!(open_with_gamble.actions & (ACT_CLOSE_GAMBLE | ACT_CLOSE_AUTOTRADE), 0);

    let close_with_trade = eval_toggle_inventory(PNL_INVEN | PNL_TRADE | PNL_MRMIX | PNL_MISSION, all_pres);
    assert_eq!(
        close_with_trade.visible_mask & (PNL_INVEN | PNL_TRADE | PNL_MRMIX | PNL_MISSION),
        0
    );
    assert_ne!(close_with_trade.actions & ACT_CLOSE_TRADE, 0);

    for kind in [
        StationPanelKind::AilynMix,
        StationPanelKind::TinyCombine4,
        StationPanelKind::HellGateStore,
        StationPanelKind::MrItemMix,
        StationPanelKind::MissionCombine,
    ] {
        let on = eval_set_station_panel(PNL_INPUTGOLD | PNL_AUTOTRADE | PNL_SKILL, all_pres, kind, true);
        assert_ne!(on.visible_mask & PNL_INVEN, 0);
        assert_ne!(on.actions & (ACT_CLOSE_INPUT_COIN | ACT_CLOSE_AUTOTRADE), 0);
        let off = eval_set_station_panel(on.visible_mask, all_pres, kind, false);
        assert_eq!(off.visible_mask & PNL_INVEN, 0);
    }

    // Commerce panels: Shop, Cargo, Cargo1, Trade, Gamble
    let shop_on = eval_set_commerce_panel(PNL_AUTOTRADE | PNL_TRADE, all_pres, PNL_SHOP, true, false);
    assert_ne!(shop_on.visible_mask & (PNL_SHOP | PNL_INVEN), 0);
    let shop_off = eval_set_commerce_panel(shop_on.visible_mask, all_pres, PNL_SHOP, false, false);
    assert_eq!(shop_off.visible_mask & PNL_SHOP, 0);

    let cargo_blocked = eval_set_commerce_panel(PNL_GAMBLE, all_pres, PNL_CARGO, true, false);
    assert_eq!(cargo_blocked.visible_mask & PNL_CARGO, 0);
    let cargo_on = eval_set_commerce_panel(0, all_pres, PNL_CARGO1, true, false);
    assert_ne!(cargo_on.visible_mask & PNL_CARGO1, 0);

    let trade_on = eval_set_commerce_panel(PNL_TRADE | PNL_AUTOTRADE, all_pres, PNL_TRADE, true, false);
    assert_ne!(trade_on.actions & ACT_CLOSE_AUTOTRADE, 0);
    let trade_off = eval_set_commerce_panel(PNL_TRADE, all_pres, PNL_TRADE, false, true);
    assert_ne!(trade_off.actions & ACT_SEND_CLOSE_TRADE, 0);

    // Gamble busy reel blocks closing
    let g_busy = eval_set_commerce_panel(PNL_GAMBLE, all_pres, PNL_GAMBLE, false, true);
    assert_ne!(g_busy.visible_mask & PNL_GAMBLE, 0);
    let g_on = eval_set_commerce_panel(PNL_INPUTGOLD | PNL_INVEN, all_pres, PNL_GAMBLE, true, false);
    assert_ne!(g_on.visible_mask & PNL_GAMBLE, 0);
    let g_off = eval_set_commerce_panel(PNL_GAMBLE, all_pres, PNL_GAMBLE, false, false);
    assert_eq!(g_off.visible_mask & PNL_GAMBLE, 0);
}

#[test]
fn esc_cascade_hotkeys_accel_and_emotes_cover_all_branches() {
    let ordered = [
        (PNL_WEB, EscCascadeAction::SwitchWebBrowserOff),
        (PNL_QOL, EscCascadeAction::CloseQolHub),
        (PNL_AUTOTRADE, EscCascadeAction::CloseAutoTrade),
        (PNL_PGT, EscCascadeAction::ClosePgt),
        (PNL_QUEST, EscCascadeAction::CloseQuest),
        (PNL_FIREWORK, EscCascadeAction::CloseFireWork),
        (PNL_TOTO, EscCascadeAction::CloseToto),
        (PNL_INVEN, EscCascadeAction::CloseInventory),
        (PNL_SKILL, EscCascadeAction::CloseSkill),
        (PNL_CHAR, EscCascadeAction::CloseCharInfo),
        (PNL_TRADE, EscCascadeAction::CloseTrade),
        (PNL_PARTY, EscCascadeAction::ToggleParty),
        (PNL_SHOP, EscCascadeAction::CloseShop),
        (PNL_CARGO, EscCascadeAction::CloseCargo),
        (PNL_GAMBLE, EscCascadeAction::CloseGamble),
        (PNL_INPUTGOLD, EscCascadeAction::CloseInputGold),
        (PNL_MSG, EscCascadeAction::CloseMsgPanel),
        (PNL_HELP, EscCascadeAction::CloseHelp),
        (PNL_SERVER, EscCascadeAction::CloseServerPanel),
        (PNL_PORTAL, EscCascadeAction::ClosePortal),
        (PNL_MSGBOX, EscCascadeAction::CloseMessageBox),
    ];
    for &(bit, expected) in &ordered {
        assert_eq!(eval_esc_cascade(bit), expected);
    }
    assert_eq!(eval_esc_cascade(0), EscCascadeAction::OpenSystemPanel);
    assert_eq!(eval_esc_cascade(PNL_SYSTEM), EscCascadeAction::CloseSystemPanel);

    let mut t = FieldTransitionTimers::default();
    assert!(is_transition_input_locked(5999, &t));
    assert!(!is_transition_input_locked(6000, &t));
    t.last_whisper_ms = 5000;
    assert!(is_transition_input_locked(10_999, &t));

    assert_eq!(resolve_short_skill_index(b'5', true), Some(14));
    assert_eq!(resolve_short_skill_index(b'?', false), None);

    for &ch in b"\x1b\tqwerty-+=knhvzx]'1sigcmp\r?" {
        let _ = route_char_hotkey(ch, 0, true, true, false);
        let _ = route_char_hotkey(ch, 0, false, false, true);
    }
    assert_eq!(route_char_hotkey(b'q', 1, true, false, false), FieldHotkeyAction::None);
    for &ch in b"!@#$%^&*()" {
        assert!(matches!(
            route_char_hotkey(ch, 0, true, true, false),
            FieldHotkeyAction::AssignSkillShortcut(_)
        ));
    }

    assert_eq!(route_keydown_hotkey(0x2D, false), FieldKeyDownAction::SendWhisperTime);
    assert_eq!(
        route_keydown_hotkey(0x71, false),
        FieldKeyDownAction::SelectInventoryTab(1)
    );
    assert_eq!(route_keydown_hotkey(0x74, false), FieldKeyDownAction::ToggleQolHub);
    assert_eq!(route_keydown_hotkey(0x74, true), FieldKeyDownAction::None);
    assert_eq!(
        route_keydown_hotkey(0x7A, false),
        FieldKeyDownAction::UseTeleportScrollF11
    );
    assert_eq!(route_keydown_hotkey(0x65, false), FieldKeyDownAction::NumpadEmote(0x65));
    assert_eq!(route_keydown_hotkey(0x21, false), FieldKeyDownAction::ScrollChatUp);
    assert_eq!(route_keydown_hotkey(0x22, false), FieldKeyDownAction::ScrollChatDown);

    assert_eq!(route_accel_command(40075, 0, true), FieldHotkeyAction::None);
    for cmd in 40027..=40114 {
        let _ = route_accel_command(cmd, 1, true);
        let _ = route_accel_command(cmd, 1, false);
    }
    assert_eq!(next_chat_list_metrics(2, 1.0), (3, 480.0, 35, false));

    assert_eq!(resolve_numpad_emote_motion(0x5F, false, false, MOTION_NONE, 0), None);
    assert_eq!(resolve_numpad_emote_motion(0x61, true, false, MOTION_NONE, 0), None);
    assert_eq!(
        resolve_numpad_emote_motion(0x61, false, false, MOTION_NONE, MOTION_SEAT),
        None
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x69, false, false, MOTION_NONE, MOTION_SEATING),
        Some(MOTION_STAND03 as i16)
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x69, false, false, MOTION_NONE, MOTION_PUNISHING),
        None
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x69, false, false, MOTION_NONE, 0),
        Some(MOTION_SEAT as i16)
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x60, false, false, MOTION_NONE, MOTION_PUNISHING),
        Some(MOTION_PUNEND as i16)
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x60, false, false, MOTION_NONE, MOTION_SEATING),
        None
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x60, false, false, MOTION_NONE, 0),
        Some(MOTION_PUNISH as i16)
    );
    assert_eq!(
        resolve_numpad_emote_motion(0x62, false, false, MOTION_NONE, 0),
        Some(17)
    );
}

#[test]
fn bug4_regression_key_tracker_mouse_camera_and_cli() {
    // Regression for EventTranslator.cpp:382,394 unchecked m_bKey[iKeyCode] when iKeyCode >= 256
    let mut keys = [0_i32; KEY_STATE_LEN];
    assert!(!apply_key_transition(&mut keys, 256, true, true));
    assert!(!apply_key_transition(&mut keys, u32::MAX, false, true));
    assert!(!apply_key_transition(&mut keys, 65, true, false));
    assert!(apply_key_transition(&mut keys, 65, true, true));
    assert!(!apply_key_transition(&mut keys, 65, true, true));
    assert!(apply_key_transition(&mut keys, 65, false, true));
    assert!(!apply_key_transition(&mut keys, 65, false, true));

    let mut kt = KeyStateTracker::default();
    assert!(!kt.on_key_down(300, true));
    assert!(!kt.on_key_up(300, true));

    assert_eq!(resolve_ctrl_keydown_accel(0x11, true), None);
    assert_eq!(resolve_ctrl_keydown_accel(0xBD, false), None);
    for (vk, cmd) in [
        (0xBD, 40048),
        (0xBB, 40047),
        (0xDB, 40027),
        (0xDD, 40028),
        (0xDE, 40029),
    ] {
        assert_eq!(resolve_ctrl_keydown_accel(vk, true), Some(cmd));
    }

    let m_imgui = normalize_mouse_sample(&MouseSampleInput {
        raw_lx: 10,
        raw_ly: 5,
        raw_lz: 120,
        last_buttons: [0x80, 0x80, 0],
        raw_rgb_buttons: [0x80, 0x80, 0],
        camera_rot: 1,
        imgui_capture_mouse: 1,
        alt_down: 1,
        active_wb: 1,
        pad: 0,
    });
    assert_eq!(
        (m_imgui.dx, m_imgui.wheel, m_imgui.l_released, m_imgui.r_released),
        (-10, 0, 1, 1)
    );

    // Inactive scene camera no-op + wrap + earthquake branches
    let inactive = step_camera_orbit_and_zoom(&CameraStepInput {
        scene_type: 0,
        play_demo: 0,
        ..Default::default()
    });
    assert_eq!(inactive.min_close, 1.2);

    let wrap_neg = step_camera_orbit_and_zoom(&CameraStepInput {
        scene_type: ESCENE_FIELD,
        play_demo: -1,
        has_ground: 1,
        btn2_down: 1,
        dx: -500,
        horizon_angle: 0.1,
        sight_length: 0.5,
        max_cam_len: 18.0,
        ..Default::default()
    });
    assert!(wrap_neg.horizon_angle > 0.0);
    assert!(wrap_neg.sight_length >= 1.2);

    let mut arena = Wave11UiArenaSoA::default();
    for seed in 0..8 {
        let (d_s, f_s) = run_wave11_ui_seed(seed, &mut arena, true);
        let (d_a, f_a) = run_wave11_ui_seed(seed, &mut arena, false);
        assert_eq!(d_s, d_a);
        assert!((f_s - f_a).abs() < 1e-9);
    }

    let bin = env!("CARGO_BIN_EXE_tmclient-ui-cli");
    let out = Command::new(bin)
        .args(["--mode", "soa", "--seeds", "4", "--parity"])
        .output()
        .expect("run ui wave11 cli");
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("seed=000"));
    let out_b = Command::new(bin)
        .args(["--bench", "--mode", "scalar", "--seeds", "4", "--iters", "2"])
        .output()
        .expect("run ui wave11 bench");
    assert!(out_b.status.success());
    assert!(String::from_utf8_lossy(&out_b.stdout).contains("wall_ms="));
}

proptest! {
    #[test]
    fn prop_key_tracker_and_panels_preserve_invariants(
        key_code in any::<u32>(),
        is_down in any::<bool>(),
        vis_mask in any::<u32>(),
        pres_mask in any::<u32>(),
    ) {
        let mut keys = [0_i32; KEY_STATE_LEN];
        let changed = apply_key_transition(&mut keys, key_code, is_down, true);
        if key_code >= KEY_STATE_LEN as u32 {
            prop_assert!(!changed);
        }
        let inv = eval_toggle_inventory(vis_mask, pres_mask);
        prop_assert_eq!(inv.visible_mask & !pres_mask, 0);
        let _ = (PNL_ITEMMIX, PNL_ITEMMIX4, PNL_HELLGATE);
    }
}
