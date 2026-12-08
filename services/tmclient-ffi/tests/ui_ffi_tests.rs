//! ABI size assertions and C ABI FFI integration tests for Wave 6 (`tmclient_ui_*`).

use std::mem::size_of;
use std::ptr;

use tmclient_common::codecs::{ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES};
use tmclient_common::types::{MAX_ITEMLIST, MAX_SPELL_LIST};
use tmclient_ffi::ui_cc_chat_ffi::{
    TmCcSyncC, tmclient_ui_cc_mutate, tmclient_ui_chat_backdrop_color, tmclient_ui_chat_backdrop_step_from_color,
    tmclient_ui_eval_chat_select, tmclient_ui_validate_coin_input,
};
use tmclient_ffi::ui_controls_ffi::{
    tmclient_ui_encode_rps_or_guild, tmclient_ui_eval_add_score, tmclient_ui_eval_add_special,
    tmclient_ui_eval_msgbox_case84, tmclient_ui_eval_page_buttons, tmclient_ui_eval_player_submenu,
};
use tmclient_ffi::ui_hud_ffi::{
    TmCameraPresetC, TmHudAffectsOutC, TmHudEvalInC, TmHudEvalOutC, tmclient_ui_eval_affects_soa,
    tmclient_ui_eval_camera, tmclient_ui_eval_hud_score, tmclient_ui_eval_skill_belts,
};
use tmclient_ffi::ui_widgets_ffi::{
    TmListBoxAddPlanC, TmSTextResultC, tmclient_ui_bright_text_color, tmclient_ui_listbox_plan_add,
    tmclient_ui_listbox_plan_delete, tmclient_ui_stext_format,
};

#[test]
fn c_abi_struct_sizes_match_cpp_static_asserts() {
    assert_eq!(size_of::<TmSTextResultC>(), 1052);
    assert_eq!(size_of::<TmListBoxAddPlanC>(), 32);
    assert_eq!(size_of::<TmHudEvalInC>(), 112);
    assert_eq!(size_of::<TmHudEvalOutC>(), 320);
    assert_eq!(size_of::<TmHudAffectsOutC>(), 332);
    assert_eq!(size_of::<TmCameraPresetC>(), 20);
    assert_eq!(size_of::<TmCcSyncC>(), 260);
}

#[test]
fn stext_and_listbox_ffi_do_not_mutate_input_and_guard_bounds() {
    // Immutable buffer with 11 bytes ("      1000\0") — legacy C++ overflowed szText[11]!
    let caller_buf = *b"      1000\0";
    let mut res = TmSTextResultC {
        changed: 0,
        split_active: 0,
        check_zero_flag: 0,
        seg_colors: [0; 4],
        primary: [0; 256],
        seg2: [0; 256],
        seg3: [0; 256],
        seg4: [0; 256],
    };
    let changed = unsafe { tmclient_ui_stext_format(caller_buf.as_ptr(), 1, 0, c"".as_ptr().cast(), &mut res) };
    assert_eq!(changed, 1);
    assert_eq!(&caller_buf, b"      1000\0");
    assert_eq!(&res.primary[..11], b"      1,000");

    assert_eq!(tmclient_ui_bright_text_color(0xFFFF_8040, 80), 0xFFD7_5818);

    let mut plan = TmListBoxAddPlanC::default();
    assert_eq!(
        unsafe { tmclient_ui_listbox_plan_add(4, 4, 3, 1, 0, 1, 1, &mut plan) },
        1
    );
    assert_eq!(plan.evict_head, 1);
    assert_eq!(plan.new_num_item, 4);

    let mut new_num = 0_i32;
    assert_eq!(unsafe { tmclient_ui_listbox_plan_delete(4, 4, &mut new_num) }, 0);
    assert_eq!(unsafe { tmclient_ui_listbox_plan_delete(4, 2, &mut new_num) }, 1);
    assert_eq!(new_num, 3);
}

#[test]
fn hud_affects_belts_camera_and_controls_ffi_roundtrip() {
    let mob = vec![0_u8; 1024];
    let items = vec![0_u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    let spells = vec![0_u8; MAX_SPELL_LIST * SPELL_ENTRY_BYTES];
    let inp = TmHudEvalInC {
        exp: 5_000_000_000,
        un_flag: 0,
        fake_exp: 1000,
        rmb_count: 50,
        cargo_coin: 120_000,
        bet_coin: 0,
        weather: 1,
        weapon_damage: 100,
        pos_x: 2112,
        pos_y: 2100,
        human_class: 0,
        mount_skin_mesh_type: 31,
        current_max_speed: 6.0,
        total_kill: 12,
        orig_face_s_index: 1,
        helm_index: 0,
        score_bonus: 10,
        special_bonus: 5,
        skill_bonus: 3,
        resist: [10, 20, 30, 40],
        select_short_skill: -1, // Bug #7 negative short skill!
        short_skills: [-1; 20],
        mount_dead: 0,
        only_move: 0,
        face_mesh: 0,
        speed_up: 0,
        speed_down: 0,
        freeze: 0,
        has_mantua: 1,
        mantua_skin0: 55,
        mounted: 1,
        mount_mesh0: 0,
        running: 1,
        pad0: [0; 4],
    };
    let mut out = unsafe { std::mem::zeroed::<TmHudEvalOutC>() };
    assert_eq!(
        unsafe { tmclient_ui_eval_hud_score(mob.as_ptr(), items.as_ptr(), spells.as_ptr(), &inp, &mut out,) },
        1
    );
    assert_eq!(out.has_exp_hud, 1);
    assert_eq!(out.mount_run_enabled, 1);

    let mut us = [0_u16; 32];
    us[0] = 4 << 8;
    let mut st = [0_u8; 256];
    st[0] = 4;
    st[4..8].copy_from_slice(&180_u32.to_le_bytes());
    let mut aff_out = unsafe { std::mem::zeroed::<TmHudAffectsOutC>() };
    assert_eq!(
        unsafe { tmclient_ui_eval_affects_soa(us.as_ptr(), st.as_ptr(), 26, 100, &mut aff_out) },
        1
    );
    assert_eq!(aff_out.active_mask, 1);
    assert_eq!(aff_out.has_slot0_color, 1);

    let short = [5_i8; 20];
    let mut b1 = [0_i16; 10];
    let mut b2 = [0_i16; 10];
    let mut hl = 0_i8;
    assert_eq!(
        unsafe { tmclient_ui_eval_skill_belts(short.as_ptr(), -1, b1.as_mut_ptr(), b2.as_mut_ptr(), &mut hl) },
        1
    );
    assert_eq!(b1[0], 5005);
    assert_eq!(hl, -1);

    let mut cam = TmCameraPresetC {
        new_mode: 0,
        vertical_angle: 0.0,
        horizon_angle: 0.0,
        sight_length: 0.0,
        cam_height: 0.0,
    };
    assert_eq!(
        unsafe { tmclient_ui_eval_camera(0, 2, 0, 2112, 2100, 15.0, &mut cam) },
        1
    );
    assert_eq!(cam.new_mode, 2);

    // CC state sync & coin validation (> INT32_MAX rejected!)
    let mut cc = unsafe { std::mem::zeroed::<TmCcSyncC>() };
    cc.position_mode = 1;
    assert_eq!(
        unsafe { tmclient_ui_cc_mutate(2, 2, 1, 2150, 2090, 0, ptr::null(), ptr::null(), &mut cc) },
        1
    );
    assert_eq!(cc.game_auto, 2);
    assert_eq!((cc.anchor_x, cc.anchor_y), (2150, 2090));

    let col2 = tmclient_ui_chat_backdrop_color(2);
    assert_eq!(tmclient_ui_chat_backdrop_step_from_color(col2), 2);

    let mut ct = [0_u8; 32];
    let mut cs = [0_u8; 32];
    assert_eq!(
        unsafe {
            tmclient_ui_eval_chat_select(
                90_136, // B_CHAT_SELECT_SHOUT
                c"Rival".as_ptr().cast(),
                c"grito_muito_longo_acima_de_32_bytes_para_teste".as_ptr().cast(),
                c"Shout".as_ptr().cast(),
                ct.as_mut_ptr(),
                cs.as_mut_ptr(),
            )
        },
        1
    );
    assert_eq!(ct[31], 0);

    let mut val = 0_i32;
    let mut status = 0_i32;
    assert_eq!(
        unsafe {
            tmclient_ui_validate_coin_input(
                c"3000000000".as_ptr().cast(),
                1,
                100_000,
                100_000,
                &mut val,
                &mut status,
            )
        },
        0
    );
    assert_eq!(status, -2);

    let learned = [0_u32, 0_u32];
    let mut pkt20 = [0_u8; 20];
    assert_eq!(
        unsafe { tmclient_ui_eval_add_special(0, 0, 5, 10, 0, 50, 0, learned.as_ptr(), 100, pkt20.as_mut_ptr()) },
        1
    );
    assert_eq!(
        unsafe { tmclient_ui_eval_add_score(1, 0, 10, 1, 100, pkt20.as_mut_ptr()) },
        1
    );

    let mut tex4 = [0_i32; 4];
    assert_eq!(
        unsafe { tmclient_ui_eval_page_buttons(0, 2, 3467, 0, tex4.as_mut_ptr()) },
        2
    );
    assert_eq!(tex4[2], 527);

    let mut pkt160 = [0_u8; 160];
    let mut gflag = 0_i8;
    assert_eq!(
        unsafe { tmclient_ui_encode_rps_or_guild(0, 100, 0, 0, &mut gflag, pkt160.as_mut_ptr()) },
        160
    );
    assert_eq!(
        unsafe { tmclient_ui_encode_rps_or_guild(3, 100, 0, 0, &mut gflag, pkt160.as_mut_ptr()) },
        140
    );

    let mut vis16 = [0_u8; 16];
    assert_eq!(
        unsafe { tmclient_ui_eval_player_submenu(0, 1, 77, 9, 0, 0, 0, vis16.as_mut_ptr()) },
        1
    );

    let sp4 = [100_i16; 4];
    let mut atk72 = [0_u8; 72];
    let mut sell20 = [0_u8; 20];
    assert_eq!(
        unsafe {
            tmclient_ui_eval_msgbox_case84(
                spells.as_ptr(),
                0, // Class 0 (non-Huntress!) — legacy read Special[11] OOB!
                0,
                500,
                sp4.as_ptr(),
                100,
                2100,
                2100,
                1,
                5,
                atk72.as_mut_ptr(),
                sell20.as_mut_ptr(),
            )
        },
        1
    );
}
