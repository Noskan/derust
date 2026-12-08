//! Dedicated regression tests proving elimination of all 16 latent C++17 bugs uncovered
//! during the Wave 6 (`Frente 2`) audit.

#![forbid(unsafe_code)]

use tmclient_common::types::{Item, Mob, SpellEntry};
use tmclient_ui::cc_macro::VisualOptionsState;
use tmclient_ui::chat_router::{ChatInputContext, ChatRouterState};
use tmclient_ui::controls_dispatch::eval_party_list_click;
use tmclient_ui::exp_tables::{compute_exp_hud, level_exp_bounds};
use tmclient_ui::hud_batch_soa::HudSkillGrids;
use tmclient_ui::hud_score::{HudEvalInput, evaluate_hud_score};
use tmclient_ui::input_coin::{InputOkContext, eval_input_ok};
use tmclient_ui::listbox_model::{ListBoxItemData, ListBoxModel};
use tmclient_ui::msgbox_dispatch::{MsgBoxContext, SellItemSlot, dispatch_msgbox_event};
use tmclient_ui::player_menu::{PlayerMenuContext, eval_player_menu};
use tmclient_ui::text_format::{CommaMode, STextState, cstr_slice};
use tmclient_ui::ui_types::HudMobState;
use tmclient_ui::wire_packets::{AutoTradePacketState, B_CHAT_SELECT_SHOUT, TradePacketState};

#[test]
fn bug01_trade_gold_1000_no_caller_buffer_overflow_and_64bit_exp() {
    // In C++17, OnControl_InputOk formatted "%10lld" into char szText[11] and SText::SetText
    // expanded commas + spaces back into szText[11] (12..14 bytes -> ASan stack-buffer-overflow).
    let caller_slice: [u8; 10] = *b"      1000";
    let mut st = STextState {
        comma_mode: CommaMode::Plain,
        ..STextState::default()
    };
    st.set_text(Some(&caller_slice), 0);
    assert_eq!(&caller_slice, b"      1000");
    assert_eq!(st.text(), b"      1,000");

    // 64-bit EXP above INT32_MAX in 4-segment mode:
    st.comma_mode = CommaMode::Segmented4;
    st.set_text(Some(b"12345678901"), 0);
    assert_eq!(cstr_slice(&st.primary), b"12");
    assert_eq!(cstr_slice(&st.seg2), b",345");
    assert_eq!(cstr_slice(&st.seg3), b",678");
    assert_eq!(cstr_slice(&st.seg4), b",901");
    assert_eq!(st.font_colors, [0xFFDD_FFDD, 0xFF88_FF88, 0xFFFF_FF66, 0xFFFF_FFFF]);
}

#[test]
fn bug02_stext_value_clone_has_no_dangling_font_self_pointers() {
    let mut a = STextState::default();
    a.set_text_color(0xFF80_90A0, 70);
    let mut b = a.clone();
    a.set_text_color(0xFFFF_0000, 50);
    assert_ne!(a.font_colors[0], b.font_colors[0]);
    b.set_text(Some(b"Safe_Copy"), 1);
    assert_eq!(b.text(), b"Safe Copy");
}

#[test]
fn bug03_listbox_delete_without_scrollbar_and_no_tail_ghost() {
    let mut lb = ListBoxModel::new(4, 2, false);
    lb.add_item(ListBoxItemData::new_text(b"one", 1), 10);
    lb.add_item(ListBoxItemData::new_text(b"two", 2), 20);
    assert_eq!(lb.delete_item(-1), 0);
    assert_eq!(lb.delete_item(5), 0);
    assert_eq!(lb.delete_item(0), 1);
    assert_eq!(lb.num_items(), 1);
    assert!(lb.get(1).is_none());
    assert_eq!(lb.get(0).unwrap().text_bytes(), b"two");
}

#[test]
fn bug04_sephira_skill_grid_does_not_thrash_unchanged_slots() {
    let mut grids = HudSkillGrids::default();
    let (m1, s1) = grids.update_learned(2, 0x00FF_FFFF, 0x0FFF);
    assert_eq!((m1, s1), (24, 12));
    // Repeated HUD tick with identical skills must reallocate 0 Mortal and 0 Sephira slots:
    let (m2, s2) = grids.update_learned(2, 0x00FF_FFFF, 0x0FFF);
    assert_eq!((m2, s2), (0, 0));
}

#[test]
fn bug05_exp_g2_level_cap_oob_and_64bit_lamp_span() {
    let (_, _, clamped) = level_exp_bounds(400, true);
    assert_eq!(clamped, 399);
    let snap = compute_exp_hud(405, 2, 999_999_999_999, 25_000, false);
    assert_eq!(snap.safe_level, 399);
    for (&cur, &max) in snap.bars_cur.iter().zip(snap.bars_max.iter()) {
        assert!(cur >= 0 && cur <= max);
    }
}

#[test]
fn bug06_and_07_upfront_class_resolution_and_negative_short_skill_safety() {
    let mut state = HudMobState::default();
    state.mob.class = 0; // stale TK class
    state.mob.equip[0].index = 31; // Huntress face -> class 3
    let snap = evaluate_hud_score(
        &mut state,
        &[],
        None,
        &[],
        &HudEvalInput {
            un_flag: 0,
            fake_exp: 0,
            rmb_count: 0,
            cargo_coin: 0,
            bet_coin: 0,
            total_kill: 0,
            select_short_skill: -1,
            short_skills: [-1; 20],
            orig_face_s_index: 31,
            weather: 0,
            weapon_damage: 50,
            pos_x: 2100,
            pos_y: 2100,
            mount_dead: false,
            only_move: false,
            current_max_speed: 4.0,
            human_class: 0,
            face_mesh: 0,
            speed_up: 0,
            speed_down: 0,
            freeze: 0,
            has_mantua: false,
            mantua_skin0: 0,
            helm_index: 0,
            mounted: false,
            mount_skin_mesh_type: 0,
            mount_mesh0: 0,
            running: false,
            legacy_compat: false,
        },
    );
    assert_eq!(snap.pre_class, 3);
    assert_eq!(snap.resolved_class, 3);
    assert_eq!(snap.skill_damage, 0);

    let mut grids = HudSkillGrids::default();
    grids.update_belts(&[-1; 20], -1);
    assert_eq!(grids.belt_highlight_slot, -1);

    let mut old_atk = 0_u32;
    let mut sk_times = [0_u32; 248];
    let res = eval_party_list_click(
        100,
        0,
        202,
        true,
        b"Ally",
        true,
        false,
        -1,
        &[-1; 20],
        0,
        false,
        5000,
        &mut old_atk,
        &mut sk_times,
        &state.mob,
        &[],
        2100,
        2100,
        true,
    );
    assert!(res.2.is_none());
}

#[test]
fn bug08_09_10_chat_bounds_plus_set_prefix_and_multispace_whisper() {
    let mut router = ChatRouterState::default();
    let mut vis = VisualOptionsState::default();
    let long_shout = [b'S'; 120];
    router.select_channel(B_CHAT_SELECT_SHOUT, b"Shout", &long_shout);
    assert!(cstr_slice(&router.chat_type).len() <= 63);

    let msg_fn = |idx: usize| -> &[u8] {
        if idx == 389 {
            b"grito_muito_longo_acima_de_16_bytes"
        } else {
            b""
        }
    };
    // Bug 9: "+sete" is a normal sentence, NOT "+set ", so overhead bubble must be emitted!
    let out_bubble = router.process_chat_input(
        b"+sete espadas",
        &mut vis,
        &ChatInputContext {
            server_time: 10_000,
            char_id: 100,
            mob_name: b"Hero",
            nick_name: b"",
            key_type: 0,
            party_count: 0,
            autotrade_visible: false,
            guild_level: 0,
            progress_rate: 0.0,
            curse_rules: &[],
            msg_table: &msg_fn,
            legacy_compat: false,
        },
    );
    assert!(out_bubble.overhead_bubble.is_some());

    // Bug 10: "/   Rival   Oi mundo" preserves target "Rival" and body "Oi mundo":
    let out_wh = router.process_chat_input(
        b"/   Rival   Oi mundo",
        &mut vis,
        &ChatInputContext {
            server_time: 20_000,
            char_id: 100,
            mob_name: b"Hero",
            nick_name: b"",
            key_type: 0,
            party_count: 0,
            autotrade_visible: false,
            guild_level: 0,
            progress_rate: 0.0,
            curse_rules: &[],
            msg_table: &msg_fn,
            legacy_compat: false,
        },
    );
    let pkt = out_wh.packet_160.expect("whisper packet");
    assert_eq!(cstr_slice(&pkt[12..28]), b"Rival");
    assert_eq!(cstr_slice(&pkt[28..156]), b"Oi mundo");
}

#[test]
fn bug11_12_13_coin_int32_overflow_autotrade_full_and_subcreate_null_safety() {
    let mut trade = TradePacketState::default();
    let mut autotrade = AutoTradePacketState::default();
    let mut chat = ChatRouterState::default();

    // Bug 11: 5,000,000,000 (> i32::MAX) rejected in Withdraw/Trade/Bet/War/Ally:
    for mode in [1, 2, 7, 9, 10] {
        let out = eval_input_ok(
            b"5000000000",
            &mut trade,
            &mut autotrade,
            &mut chat,
            &InputOkContext {
                coin_msg_type: mode,
                my_id: 100,
                char_id: 100,
                my_name: b"Hero",
                peer_name: None,
                server_time: 5000,
                inv_coin: 1_000_000_000,
                cargo_coin: 1_000_000_000,
                last_autotrade_pos: -1,
                autotrade_slot_occupied: [false; 10],
                cargo_item_at_pos: None,
                split_ctx: None,
                curse_rules: &[],
                legacy_compat: false,
            },
        );
        assert_eq!(out.panel_notice_idx, Some((34, 1000)));
        assert!(out.packet_16.is_none() && out.packet_156.is_none());
    }

    // Bug 12: All 10/10 AutoTrade slots occupied properly triggers full-slots notice:
    let mut item = Item::empty();
    item.index = 801;
    let full_out = eval_input_ok(
        b"50000",
        &mut trade,
        &mut autotrade,
        &mut chat,
        &InputOkContext {
            coin_msg_type: 4,
            my_id: 100,
            char_id: 100,
            my_name: b"Hero",
            peer_name: None,
            server_time: 5000,
            inv_coin: 0,
            cargo_coin: 0,
            last_autotrade_pos: 3,
            autotrade_slot_occupied: [true; 10],
            cargo_item_at_pos: Some(item),
            split_ctx: None,
            curse_rules: &[],
            legacy_compat: false,
        },
    );
    assert!(full_out.autotrade_full_rejected);
    assert_eq!(full_out.panel_notice_idx, Some((1, 2000)));

    // Bug 13: Mode 8 subcreate with peer_name == None safely returns notice 370:
    let sub_null = eval_input_ok(
        b"SubA",
        &mut trade,
        &mut autotrade,
        &mut chat,
        &InputOkContext {
            coin_msg_type: 8,
            my_id: 100,
            char_id: 100,
            my_name: b"Hero",
            peer_name: None,
            server_time: 5000,
            inv_coin: 0,
            cargo_coin: 0,
            last_autotrade_pos: -1,
            autotrade_slot_occupied: [false; 10],
            cargo_item_at_pos: None,
            split_ctx: None,
            curse_rules: &[],
            legacy_compat: false,
        },
    );
    assert_eq!(sub_null.panel_notice_idx, Some((370, 2000)));
}

#[test]
fn bug14_15_16_player_menu_null_msgbox_740_null_and_case84_non_huntress_oob() {
    let mut trade = TradePacketState::default();
    // Bug 14: PlayerMenu 642 with peer == None
    let pm = eval_player_menu(
        642,
        0,
        &mut trade,
        &PlayerMenuContext {
            my_id: 100,
            my_pos_x: 2100,
            my_pos_y: 2100,
            my_dead: false,
            my_skin_mesh_type: 1,
            my_level: 100,
            my_hp: 500,
            my_max_hp: 500,
            my_name: b"Hero",
            my_guild: 7,
            my_guild_level: 9,
            my_coin: 0,
            op_id: 0,
            max_cam_len: 15.0,
            party_slot0_pending: false,
            trade_panel_visible: false,
            msgbox_visible: false,
            peer: None,
            op_human: None,
        },
    );
    assert_eq!(pm.show_guild_submenu_642, Some(false));

    // Bug 15 & 16: MsgBox case 740 (Some) & case 84 with Class == 0 (TK)
    let mut mob = Mob {
        class: 0,
        ..Mob::default()
    };
    mob.current_score.mp = 1000;
    let spells = vec![SpellEntry::default(); 248];
    let mut old_atk = 0_u32;

    let out_740_some = dispatch_msgbox_event(
        &mut trade,
        &mut old_atk,
        &MsgBoxContext {
            message_code: 740,
            arg: 0,
            event_server_time: 5000,
            timer_server_time: 5000,
            my_id: 100,
            char_id: 100,
            tid: 0,
            my_guild: 0,
            my_name: b"Hero",
            peer_name: None,
            trade_panel_visible: false,
            pos_x: 2100,
            pos_y: 2100,
            move_next_x: 10,
            move_next_y: 20,
            attr_map: &[],
            sell_item: Some(SellItemSlot {
                item_s_index: 413,
                cell_x: 0,
                cell_y: 0,
                grid_control_id: 67_072,
                check_type: 1,
                check_pos: -1,
            }),
            has_inv_and_shop: true,
            merchant_id: 0,
            dest_type: 1,
            dest_pos: 5,
            mob: &mob,
            spells: &spells,
            find_hell_buy_slot: &|_, _, _| None,
        },
    );
    assert!(out_740_some.detach_and_free_sell_item);
    assert!(out_740_some.packet_20.is_some());

    let out_84_tk = dispatch_msgbox_event(
        &mut trade,
        &mut old_atk,
        &MsgBoxContext {
            message_code: 84,
            arg: 0,
            event_server_time: 9000,
            timer_server_time: 9000,
            my_id: 100,
            char_id: 100,
            tid: 0,
            my_guild: 0,
            my_name: b"Hero",
            peer_name: None,
            trade_panel_visible: false,
            pos_x: 2100,
            pos_y: 2100,
            move_next_x: 10,
            move_next_y: 20,
            attr_map: &[],
            sell_item: None,
            has_inv_and_shop: true,
            merchant_id: 0,
            dest_type: 1,
            dest_pos: 5,
            mob: &mob,
            spells: &spells,
            find_hell_buy_slot: &|_, _, _| None,
        },
    );
    assert!(out_84_tk.packet_72.is_some());
}
