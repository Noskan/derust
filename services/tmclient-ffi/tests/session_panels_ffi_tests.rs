//! Integration tests verifying C ABI struct layouts (`tmclient_session_panels_ffi.h`),
//! null-pointer/capacity safety guards, and regression fixes for all Wave 11 (`Frente 1`)
//! FFI entry points (`session_panels_ffi` & `session_input_ffi`).

use core::mem::size_of;
use core::ptr::{null, null_mut};

use tmclient_common::app_config::{AppConfig, DemoActorRecord, GroupSchedule};
use tmclient_ffi::session_input_ffi::{
    tmclient_w11_apply_key_transition, tmclient_w11_eval_esc_cascade, tmclient_w11_eval_panel_transition,
    tmclient_w11_init_mission_resource, tmclient_w11_is_transition_locked, tmclient_w11_next_chat_metrics,
    tmclient_w11_normalize_mouse_sample, tmclient_w11_resolve_ctrl_accel, tmclient_w11_resolve_numpad_emote,
    tmclient_w11_resolve_short_skill, tmclient_w11_step_camera, tmclient_w11_toggle_inventory,
    tmclient_w11_validate_char_name, tmclient_w11_validate_char_slot, tmclient_w11_validate_combine_slots,
    tmclient_w11_validate_mission_combine,
};
use tmclient_ffi::session_panels_ffi::{
    tmclient_w11_adjust_mipmap_vram, tmclient_w11_bgm_volume_db, tmclient_w11_compute_group_schedule,
    tmclient_w11_decode_app_config, tmclient_w11_decode_demo_actors, tmclient_w11_encode_app_config,
    tmclient_w11_eval_channel_castle, tmclient_w11_eval_login_attempt, tmclient_w11_format_channel_label,
    tmclient_w11_is_castle, tmclient_w11_login_panel_argb, tmclient_w11_map_group_row, tmclient_w11_push_virtual_key,
    tmclient_w11_resolve_resolution, tmclient_w11_server_panel_argb, tmclient_w11_sound_volume_db,
    tmclient_w11_trim_music_line,
};
use tmclient_gameplay::mission_combine::{MissionResourceInit, MissionVolumeSlot};
use tmclient_ui::field_input_router::FieldTransitionTimers;
use tmclient_ui::key_tracker::{CameraStepInput, CameraStepOutput, ESCENE_FIELD, MouseSampleInput, MouseSampleOutput};
use tmclient_ui::panel_coordinator::{PNL_GAMBLE, PNL_INVEN, PNL_MISSION, PNL_MRMIX, PanelTransitionOutcome};

#[test]
fn c_abi_struct_sizes_match_tmclient_session_panels_ffi_header() {
    assert_eq!(size_of::<AppConfig>(), 92);
    assert_eq!(size_of::<GroupSchedule>(), 52);
    assert_eq!(size_of::<DemoActorRecord>(), 60);
    assert_eq!(size_of::<PanelTransitionOutcome>(), 16);
    assert_eq!(size_of::<FieldTransitionTimers>(), 32);
    assert_eq!(size_of::<MouseSampleInput>(), 32);
    assert_eq!(size_of::<MouseSampleOutput>(), 32);
    assert_eq!(size_of::<CameraStepInput>(), 80);
    assert_eq!(size_of::<CameraStepOutput>(), 28);
    assert_eq!(size_of::<MissionResourceInit>(), 24);
    assert_eq!(size_of::<MissionVolumeSlot>(), 12);
}

#[test]
fn null_pointer_and_undersized_capacity_guards_reject_safely() {
    unsafe {
        assert_eq!(tmclient_w11_decode_app_config(null(), 0, 1, null_mut()), 0);
        assert_eq!(tmclient_w11_encode_app_config(7000, null(), null_mut(), 30), 0);
        assert_eq!(
            tmclient_w11_resolve_resolution(0, null_mut(), null_mut(), null_mut()),
            0
        );
        assert_eq!(tmclient_w11_trim_music_line(null(), 0, null_mut(), 0), 0);
        assert_eq!(
            tmclient_w11_compute_group_schedule(null(), null(), null(), 1, null_mut()),
            0
        );
        assert_eq!(tmclient_w11_map_group_row(3, 0, null()), -1);
        assert_eq!(
            tmclient_w11_format_channel_label(null(), null(), 1, 10, null_mut(), 32),
            0
        );
        assert_eq!(tmclient_w11_decode_demo_actors(null(), 0, null_mut(), 0), 0);
        assert_eq!(tmclient_w11_eval_login_attempt(0, 0, null(), null(), null_mut()), 0);
        assert_eq!(tmclient_w11_login_panel_argb(0, 0, 1000, 0, null_mut()), 0);
        assert_eq!(tmclient_w11_push_virtual_key(null(), null_mut(), null_mut(), 0), 0);
        assert_eq!(tmclient_w11_validate_char_name(null(), null(), null_mut()), 0);
        assert_eq!(tmclient_w11_toggle_inventory(0, 0, null_mut()), 0);
        assert_eq!(tmclient_w11_eval_panel_transition(0, 0, 99, 1, 0, null_mut()), 0);
        assert_eq!(
            tmclient_w11_init_mission_resource(1, 1.0, 1.0, 1, null_mut(), null_mut(), 10),
            0
        );
        assert_eq!(tmclient_w11_validate_combine_slots(1, null(), null(), null_mut()), 0);
        assert_eq!(tmclient_w11_apply_key_transition(null_mut(), 10, 65, 1, 1), 0);
        assert_eq!(tmclient_w11_normalize_mouse_sample(null(), null_mut()), 0);
        assert_eq!(tmclient_w11_step_camera(null(), null_mut()), 0);
        assert_eq!(tmclient_w11_is_transition_locked(0, null()), 0);
        assert_eq!(
            tmclient_w11_next_chat_metrics(0, 1.0, null_mut(), null_mut(), null_mut()),
            -1
        );
        assert_eq!(
            tmclient_w11_validate_mission_combine(1, 1, 0, null(), null(), null(), null(), null_mut(), 10),
            0
        );
    }
}

#[test]
fn bug1_and_session_ffi_regression_roundtrips() {
    unsafe {
        // Bug #1: truncated Config.bin + OOB nResIndex (-77 and +999)
        let mut cfg = core::mem::zeroed::<AppConfig>();
        let short = [0x58_u8, 0x1B];
        assert_eq!(
            tmclient_w11_decode_app_config(short.as_ptr(), short.len(), 0, &mut cfg),
            1
        );
        assert_eq!((cfg.version, cfg.res_index, cfg.screen_width), (7000, 7, 800));

        let mut words = cfg.raw_config;
        words[0] = -77;
        words[5] = 400;
        let mut raw30 = [0_u8; 30];
        assert_eq!(
            tmclient_w11_encode_app_config(7000, words.as_ptr(), raw30.as_mut_ptr(), 30),
            1
        );
        assert_eq!(tmclient_w11_decode_app_config(raw30.as_ptr(), 30, 1, &mut cfg), 1);
        assert_eq!((cfg.res_index, cfg.screen_width, cfg.bright), (1, 640, 100));

        let (mut w, mut h, mut bpp) = (0, 0, 0);
        assert_eq!(tmclient_w11_resolve_resolution(999, &mut w, &mut h, &mut bpp), 1);
        assert_eq!((w, h, bpp), (3200, 2400, 32));
        assert_eq!(tmclient_w11_adjust_mipmap_vram(60, 30), 20);
        assert_eq!(tmclient_w11_sound_volume_db(50), -1250);
        assert_eq!(tmclient_w11_bgm_volume_db(50), -1500);

        let line = b"BGM_PATH_01     =BGM\\theme01.mp3\r\n";
        let mut trimmed = [0_u8; 64];
        let tlen = tmclient_w11_trim_music_line(line.as_ptr(), line.len(), trimmed.as_mut_ptr(), 64);
        assert_eq!(&trimmed[..tlen as usize], b"BGM\\theme01.mp3");

        // Group schedule + channel FULL padding + demo clamping + login handshake
        let counts = [1, 2, 3, 0, 0, 0, 0, 0, 0, 0, 0];
        let urls = [1_u8, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        let subs = [4_u8, 5, 2, 0, 0, 0, 0, 0, 0, 0];
        let mut sched = core::mem::zeroed::<GroupSchedule>();
        assert_eq!(
            tmclient_w11_compute_group_schedule(counts.as_ptr(), urls.as_ptr(), subs.as_ptr(), 7, &mut sched),
            1
        );
        assert_eq!(sched.admit_group, 2);
        assert_eq!(tmclient_w11_map_group_row(3, 99, counts.as_ptr()), -1);
        assert_eq!(tmclient_w11_map_group_row(3, 0, counts.as_ptr()), 2);
        assert_eq!(tmclient_w11_is_castle(14, 0), 1);
        assert_eq!(tmclient_w11_eval_channel_castle(1, 8, 14, 2), 1);

        let mut lbl = [0_u8; 64];
        let n = tmclient_w11_format_channel_label(
            c"MALECH".as_ptr().cast(),
            c"".as_ptr().cast(),
            2,
            700,
            lbl.as_mut_ptr(),
            64,
        );
        assert_eq!(&lbl[..n as usize], b"MALECH-2      FULL");

        let mut demo_raw = [0_u8; 60];
        demo_raw[0..4].copy_from_slice(&99_999_i32.to_le_bytes()); // OOB item index -> clamped to 0
        let mut actor = DemoActorRecord::default();
        assert_eq!(tmclient_w11_decode_demo_actors(demo_raw.as_ptr(), 60, &mut actor, 1), 1);
        assert_eq!(actor.equip[0], 0);

        let mut msg = 0_u16;
        assert_eq!(
            tmclient_w11_eval_login_attempt(5000, 1000, c"ab".as_ptr().cast(), c"pass".as_ptr().cast(), &mut msg),
            -1
        );
        assert_eq!(msg, 3);
        assert_ne!(tmclient_w11_server_panel_argb(1000, 3000, 12_000, 0, 1), 0);
        let mut argb = 0_u32;
        assert_eq!(tmclient_w11_login_panel_argb(1000, 1500, 1000, 0, &mut argb), 1);
    }
}

#[test]
fn bugs_2_3_4_keypad_panels_mission_and_keytracker_regressions() {
    unsafe {
        // Bug #2: Virtual keypad overlapping sprintf_s UB & OOB button index
        let keybuf: [u8; 10] = [9, 8, 7, 6, 5, 4, 3, 2, 1, 0];
        let mut keypass = [0_u8; 10];
        let mut mask = [0_u8; 10];
        assert_eq!(
            tmclient_w11_push_virtual_key(keybuf.as_ptr(), keypass.as_mut_ptr(), mask.as_mut_ptr(), -1),
            0
        );
        assert_eq!(
            tmclient_w11_push_virtual_key(keybuf.as_ptr(), keypass.as_mut_ptr(), mask.as_mut_ptr(), 10),
            0
        );
        assert_eq!(
            tmclient_w11_push_virtual_key(keybuf.as_ptr(), keypass.as_mut_ptr(), mask.as_mut_ptr(), 0),
            1
        );
        assert_eq!(
            tmclient_w11_push_virtual_key(keybuf.as_ptr(), keypass.as_mut_ptr(), mask.as_mut_ptr(), 9),
            2
        );
        assert_eq!(&keypass[..2], b"90");
        assert_eq!(&mask[..2], b"**");

        let mut err_code = 0_u16;
        assert_eq!(
            tmclient_w11_validate_char_name(c"".as_ptr().cast(), c"".as_ptr().cast(), &mut err_code),
            0
        );
        assert_eq!(err_code, 15);
        assert_eq!(tmclient_w11_validate_char_slot(4), 0);
        assert_eq!(tmclient_w11_validate_char_slot(3), 1);

        // Bug #3: Panel coordinator null-presence safety on Gamble/MrMix/Mission
        let mut out = core::mem::zeroed::<PanelTransitionOutcome>();
        assert_eq!(
            tmclient_w11_toggle_inventory(PNL_INVEN | PNL_GAMBLE | PNL_MRMIX | PNL_MISSION, PNL_INVEN, &mut out),
            1
        );
        assert_eq!(out.visible_mask & PNL_INVEN, 0);
        assert_eq!(
            tmclient_w11_eval_panel_transition(0, PNL_INVEN | PNL_MISSION, 4, 1, 0, &mut out),
            1
        );
        assert_ne!(out.visible_mask & PNL_MISSION, 0);

        for k in [0_u8, 1, 2, 3, 4, 10, 11, 12, 13] {
            assert_eq!(tmclient_w11_eval_panel_transition(0, 0x1FFF_FFFF, k, 1, 0, &mut out), 1);
        }
        assert_eq!(
            tmclient_w11_eval_panel_transition(0, 0x1FFF_FFFF, 99, 1, 0, &mut out),
            0
        );

        // Bug #4: Mission resource + combine validation + 256-key OOB guard
        let mut minit = core::mem::zeroed::<MissionResourceInit>();
        let mut pkt = [0_u8; 88];
        assert_eq!(
            tmclient_w11_init_mission_resource(42, 1.0, 1.0, 0x03B5, &mut minit, pkt.as_mut_ptr(), 88),
            1
        );
        assert_eq!(minit.carry_pos, [-1_i8; 8]);

        let params = [1, 1, 200, 100, 50_000, 10_000];
        let mut items64 = [0_u8; 64];
        items64[0..2].copy_from_slice(&413_i16.to_le_bytes());
        let carry8: [i8; 8] = [3, -1, -1, -1, -1, -1, -1, -1];
        let vols = [MissionVolumeSlot {
            have_volume: 2,
            need_volume: [1, 0],
        }; 8];
        assert_eq!(
            tmclient_w11_validate_mission_combine(
                42,
                0x03B5,
                1,
                params.as_ptr(),
                items64.as_ptr(),
                carry8.as_ptr(),
                vols.as_ptr(),
                pkt.as_mut_ptr(),
                88
            ),
            1
        );
        assert_eq!(
            tmclient_w11_validate_mission_combine(
                42,
                0x03B5,
                -1,
                params.as_ptr(),
                items64.as_ptr(),
                carry8.as_ptr(),
                vols.as_ptr(),
                pkt.as_mut_ptr(),
                88
            ),
            -1
        );
        let idxs: [i16; 8] = [413, 413, 0, 0, 0, 0, 0, 0];
        let empty_carry = [-1_i8; 8];
        assert_eq!(
            tmclient_w11_validate_combine_slots(-1, idxs.as_ptr(), carry8.as_ptr(), &mut err_code),
            1
        );
        assert_eq!(
            tmclient_w11_validate_combine_slots(0, idxs.as_ptr(), empty_carry.as_ptr(), &mut err_code),
            0
        );
        assert_eq!(
            tmclient_w11_validate_combine_slots(1, idxs.as_ptr(), carry8.as_ptr(), &mut err_code),
            -1
        );

        let mut keys = [0_i32; 256];
        assert_eq!(tmclient_w11_apply_key_transition(keys.as_mut_ptr(), 256, 256, 1, 1), 0);
        assert_eq!(tmclient_w11_apply_key_transition(keys.as_mut_ptr(), 256, 9999, 1, 1), 0);
        assert_eq!(tmclient_w11_apply_key_transition(keys.as_mut_ptr(), 256, 65, 1, 1), 1);
        assert_eq!(tmclient_w11_apply_key_transition(keys.as_mut_ptr(), 256, 65, 0, 1), 1);

        let ms_in = MouseSampleInput {
            raw_lx: 10,
            camera_rot: 1,
            ..Default::default()
        };
        let mut ms_out = MouseSampleOutput::default();
        assert_eq!(tmclient_w11_normalize_mouse_sample(&ms_in, &mut ms_out), 1);
        assert_eq!(ms_out.dx, -10);

        let cam_in = CameraStepInput {
            scene_type: ESCENE_FIELD,
            play_demo: -1,
            sight_length: 8.0,
            max_cam_len: 18.0,
            ..Default::default()
        };
        let mut cam_out = CameraStepOutput::default();
        assert_eq!(tmclient_w11_step_camera(&cam_in, &mut cam_out), 1);
        assert_eq!(tmclient_w11_resolve_ctrl_accel(0xBD, 1), 40048);
        let timers = FieldTransitionTimers::default();
        assert_eq!(tmclient_w11_is_transition_locked(1000, &timers), 1);
        assert_eq!(tmclient_w11_eval_esc_cascade(0), 22);
        let (mut ns, mut px, mut vc) = (0, 0.0, 0);
        assert_eq!(tmclient_w11_next_chat_metrics(0, 1.0, &mut ns, &mut px, &mut vc), 1);
        assert_eq!(tmclient_w11_resolve_short_skill(0xA8, 1), 15);
        assert_eq!(tmclient_w11_resolve_numpad_emote(0x69, 0, 0, -1, 0), 13);
    }
}
