//! Comprehensive branch-coverage tests across `camera_preset`, `hud_score`, `hud_batch_soa`,
//! `chat_router`, `chat_slash`, `input_coin`, `controls_dispatch`, `player_menu`, `cc_macro`,
//! and `msgbox_dispatch`.

#![forbid(unsafe_code)]

use tmclient_common::effects::EF_SANC;
use tmclient_common::types::{BonusEffect, CurseRule, Item, Mob, SpellEntry};
use tmclient_ui::camera_preset::{
    compute_camera_cycle, compute_effective_weather, compute_hp_bar_tex, is_2nd_class, resolve_class_from_face,
    unset_citizen_mantle,
};
use tmclient_ui::cc_macro::{CcMacroState, VisualOptionsState};
use tmclient_ui::chat_router::{ChatInputContext, ChatRouterState};
use tmclient_ui::controls_dispatch::{
    eval_add_score, eval_add_special, eval_cargo_page, eval_chat_list_open, eval_guild_onoff, eval_help_tab,
    eval_inv_page, eval_party_list_click, eval_quest_tab, eval_rps, eval_server_select, eval_sys_quit,
};
use tmclient_ui::hud_batch_soa::{HudAffectSoA, HudSkillGrids, compute_rental_free_days, resolve_food_color};
use tmclient_ui::hud_score::{HudEvalInput, compute_mastery_caps, evaluate_hud_score};
use tmclient_ui::input_coin::{
    InputOkContext, SplitItemContext, eval_autotrade_start, eval_cargo_money_button, eval_input_ok, eval_money_button,
    eval_trade_check,
};
use tmclient_ui::msgbox_dispatch::{MsgBoxContext, SellItemSlot, dispatch_msgbox_event};
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext, eval_player_menu};
use tmclient_ui::text_format::{copy_cstr, cstr_slice, format_c_int_template};
use tmclient_ui::ui_types::{AffectEntry, HudMobState};
use tmclient_ui::wire_packets::{AutoTradePacketState, TradePacketState};

#[test]
fn camera_mantle_hpbar_and_hud_branches() {
    for base in (30..=200).step_by(10) {
        let _ = unset_citizen_mantle(base + 3);
    }
    assert_eq!(is_2nd_class(0, 0xFFFF_FFFF), 0);
    assert_eq!(is_2nd_class(1, 0), 1);
    assert_eq!(is_2nd_class(1, 0x4000_0000), 2);
    assert_eq!(resolve_class_from_face(55, 2), 2);

    let mut eq13 = Item::empty();
    assert_eq!(compute_hp_bar_tex(&eq13), 538);
    eq13.index = 769;
    for (sanc, expected) in [(0, 538), (2, 547), (5, 546), (8, 545)] {
        eq13.effects[0] = BonusEffect {
            effect: EF_SANC as u8,
            value: sanc,
        };
        assert_eq!(compute_hp_bar_tex(&eq13), expected);
    }
    assert_eq!(compute_effective_weather(3, 100, 100), 2);
    assert_eq!(compute_effective_weather(0, 28 << 7, 22 << 7), 2);

    // Camera modes 0, 1, 2 inside and outside desert sector
    let c1 = compute_camera_cycle(0, false, 28 << 7, 22 << 7, 15.0);
    assert_eq!(c1.new_mode, 1);
    let c2 = compute_camera_cycle(1, false, 1000, 1000, 15.0);
    assert_eq!(c2.new_mode, 2);
    let c0 = compute_camera_cycle(2, false, 28 << 7, 22 << 7, 15.0);
    assert_eq!(c0.new_mode, 0);

    // Mastery cap branches across all learned skills
    for cls in 0..=3 {
        let _ = compute_mastery_caps(cls, 200, 2, [0xFFFF_FFFF, 0xFFFF_FFFF]);
        let _ = compute_mastery_caps(cls, 50, 0, [0xFFFF_FFFF, 0]);
    }

    // HUD score fast-exit flag 0x10 and human_class / helm / mount branches
    let mut state = HudMobState::default();
    state.mob.current_score.hp = 999;
    state.mob.current_score.max_hp = 500;
    let base_inp = HudEvalInput {
        un_flag: 0x10,
        fake_exp: 0,
        rmb_count: 0,
        cargo_coin: 0,
        bet_coin: 0,
        total_kill: 5,
        select_short_skill: 0,
        short_skills: [0; 20],
        orig_face_s_index: 1,
        weather: 0,
        weapon_damage: 50,
        pos_x: 28 << 7,
        pos_y: 22 << 7,
        mount_dead: true,
        only_move: true,
        current_max_speed: 5.0,
        human_class: 26,
        face_mesh: 0,
        speed_up: 1,
        speed_down: 0,
        freeze: 1,
        has_mantua: true,
        mantua_skin0: 2,
        helm_index: 3504,
        mounted: true,
        mount_skin_mesh_type: 20,
        mount_mesh0: 3,
        running: true,
        legacy_compat: false,
    };
    let fast = evaluate_hud_score(&mut state, &[], None, &[], &base_inp);
    assert!(fast.exp_hud.is_none());
    assert_eq!(fast.clamped_hp, 500);

    for hc in [26, 33, 40, 63] {
        for fm in [0_u8, 1] {
            state.mob.learned_skill[0] = 0x00FF_FFFF;
            let mut inp = base_inp;
            inp.un_flag = 0;
            inp.human_class = hc;
            inp.face_mesh = fm;
            inp.only_move = false;
            let full = evaluate_hud_score(&mut state, &[], None, &[], &inp);
            assert!(full.kingdom_flag_visible);
            assert_eq!(full.kingdom_flag_tex_idx, 33);
            assert!(full.mount_run_enabled);
        }
    }
}

#[test]
fn affect_soa_rental_food_and_template_branches() {
    assert_eq!(compute_rental_free_days(999_999, 26, 100), (false, 0));
    assert_eq!(compute_rental_free_days(4_240_100, 24, 102), (true, 5));
    assert_eq!(compute_rental_free_days(5_250_100, 25, 105), (true, 10));
    assert_eq!(compute_rental_free_days(6_250_100, 26, 100), (true, -335));
    for t in [50, 150, 300, 1000, 3500, 5000, 7000, 8000] {
        let _ = resolve_food_color(t);
    }

    let mut us = [0_u16; 32];
    let mut aff = [AffectEntry::default(); 32];
    us[0] = 60 << 8; // >= 50 -> -1
    aff[0] = AffectEntry {
        affect_type: 55,
        level: 1,
        value: 1,
        time: 5_240_050,
    };
    let mut soa_a = HudAffectSoA::default();
    soa_a.load_from_aos(&us, &aff);
    soa_a.evaluate_soa(24, 55);
    let mut soa_b = HudAffectSoA::default();
    soa_b.evaluate_scalar(&us, &aff, 24, 55);
    assert_eq!(soa_a.active_mask, soa_b.active_mask);
    assert_eq!(soa_a.rental_free_days, soa_b.rental_free_days);
    assert_eq!(soa_a.icon_tex[0], 0);

    let mut grids = HudSkillGrids::default();
    let mut shorts = [-1_i8; 20];
    shorts[0] = 10;
    shorts[1] = 110; // >= 105 branch (+5295)
    grids.update_belts(&shorts, 1);
    assert_eq!(grids.belt_bar1[0], 5010);
    assert_eq!(grids.belt_bar1[1], 5405);

    let mut out = [0_u8; 64];
    format_c_int_template(b"HP:%03d/%I64d%%", &[7, -42], &mut out);
    assert_eq!(cstr_slice(&out), b"HP:007/-42%");
}

#[test]
fn chat_slash_coin_and_cc_branches() {
    let mut router = ChatRouterState::default();
    let mut vis = VisualOptionsState::default();
    let mut rule = CurseRule {
        original: [0; 16],
        replacement: [0; 16],
    };
    copy_cstr(&mut rule.original, b"bad");
    copy_cstr(&mut rule.replacement, b"***");
    let rules = [rule];

    let msg_fn = |idx: usize| -> &[u8] {
        match idx {
            61 => b"Reply",
            191 => b"/noop",
            234 => b"ir",
            386 => b"criar",
            387 => b"transferir",
            389 => b"grito",
            390 => b"guerra",
            391 => b"sair",
            496 => b"trancar",
            497 => b"destrancar",
            _ => b"msg",
        }
    };

    let mut t = 10_000_u32;
    let inputs: &[&[u8]] = &[
        b"",
        b"/noop",
        b"/help",
        b"effect",
        b"effectold",
        b"=party sem grupo",
        b"*balao longo bad",
        b"/relo Amigo",
        b"/summonguild agora",
        b"/king aviso",
        b"/grito ola",
        b"/criar GuildaNova",
        b"/criar Nome Invalido",
        b"/transferir Vice",
        b"/sair tchau",
        b"/guerra Rival",
        b"/srv",
        b"/trancar 1234",
        b"/destrancar 1234",
        b"/tab NovoNick",
        b"/re resposta",
    ];
    for &inp in inputs {
        t += 5000;
        let _ = router.process_chat_input(
            inp,
            &mut vis,
            &ChatInputContext {
                server_time: t,
                char_id: 100,
                mob_name: b"Hero",
                nick_name: b"OldNick",
                key_type: 0,
                party_count: if inp.starts_with(b"=party") { 0 } else { 2 },
                autotrade_visible: false,
                guild_level: if inp.starts_with(b"/transferir") { 9 } else { 0 },
                progress_rate: 0.0,
                curse_rules: &rules,
                msg_table: &msg_fn,
                legacy_compat: false,
            },
        );
    }

    // Coin & AutoTrade branches
    assert_eq!(eval_money_button(true, true, false, false, 0).return_code, 1);
    assert!(eval_money_button(false, false, false, false, 0).close_panel);
    assert_eq!(eval_money_button(false, false, false, true, 500).return_code, 1);
    assert!(!eval_cargo_money_button(true, false, true).opened);

    let mut trade = TradePacketState::default();
    let mut autotrade = AutoTradePacketState::default();
    assert_eq!(eval_autotrade_start(&mut autotrade, 100), Err(145));
    let mut btn = false;
    let mut last_chk = 5000_u32;
    assert_eq!(eval_trade_check(&mut trade, &mut btn, &mut last_chk, 6000), Err(41));

    for (mode, txt) in [
        (4, b"2500000000".as_slice()),
        (6, b"ok"),
        (8, b"SubGuild"),
        (11, b"pass%1"),
        (12, b"abc"),
        (12, b"99"),
    ] {
        let mut sp_it = Item::empty();
        sp_it.index = 401;
        let _ = eval_input_ok(
            txt,
            &mut trade,
            &mut autotrade,
            &mut router,
            &InputOkContext {
                coin_msg_type: mode,
                my_id: 100,
                char_id: 100,
                my_name: b"Hero",
                peer_name: Some(b"Rival"),
                server_time: 10_000,
                inv_coin: 1000,
                cargo_coin: 1000,
                last_autotrade_pos: -1,
                autotrade_slot_occupied: [false; 10],
                cargo_item_at_pos: None,
                split_ctx: Some(SplitItemContext {
                    item: sp_it,
                    cell_x: 0,
                    cell_y: 0,
                    grid_control_id: 99_999,
                    check_type_result: 1,
                }),
                curse_rules: &rules,
                legacy_compat: false,
            },
        );
    }

    let mut cc = CcMacroState::default();
    assert!(cc.toggle_panel(b"HP %d Mount %d").is_some());
    assert!(cc.toggle_panel(b"HP %d Mount %d").is_none());
}

#[test]
fn controls_player_menu_and_msgbox_all_arms() {
    let mut mob = Mob::default();
    mob.current_score.mp = 5000;
    mob.current_score.special = [250, 250, 250, 250];
    assert_eq!(eval_add_special(0, true, 100, &mob, 5, false).return_code, 1);
    assert_eq!(eval_add_special(0, false, 100, &mob, 0, false).return_code, 0);
    assert_eq!(
        eval_add_special(0, false, 100, &mob, 5, false).panel_notice_idx,
        Some((39, 2000))
    );
    assert_eq!(eval_add_score(0, true, 100, 5).return_code, 1);
    assert_eq!(eval_add_score(0, false, 100, 0).return_code, 0);

    for t in 0..=4 {
        let _ = eval_quest_tab(t);
        let _ = eval_help_tab(t);
        let _ = eval_inv_page(t, 0, 3467);
        let _ = eval_cargo_page(t);
    }
    let mut g_flag = 0_i8;
    let _ = eval_guild_onoff(100, None, &mut g_flag);
    let _ = eval_guild_onoff(100, None, &mut g_flag);
    let mut quit_t = 0_u32;
    assert!(eval_sys_quit(100, &mut quit_t, 5000).is_some());
    assert!(eval_sys_quit(100, &mut quit_t, 6000).is_none());
    assert!(eval_server_select(1, 200, 5000).is_ok());
    assert_eq!(eval_server_select(1, 500, 5000), Err((25, 4000)));
    assert!(eval_chat_list_open(false, 100).is_some());
    assert!(eval_chat_list_open(true, 100).is_none());

    // Party list click: accept, ctrl-kick, right-click heal (27), self-42 error
    let mut old_atk = 0_u32;
    let mut sk_times = [0_u32; 248];
    let spells = vec![
        SpellEntry {
            delay: 2,
            mana_spent: 10,
            ..SpellEntry::default()
        };
        248
    ];
    let mut shorts = [-1_i8; 20];
    shorts[0] = 27;
    shorts[1] = 42;
    assert!(
        eval_party_list_click(
            100,
            1,
            202,
            true,
            b"Leader",
            false,
            false,
            0,
            &shorts,
            9,
            true,
            5000,
            &mut old_atk,
            &mut sk_times,
            &mob,
            &spells,
            2100,
            2100,
            true
        )
        .0
        .is_some()
    );
    assert_eq!(
        eval_party_list_click(
            100,
            0,
            202,
            true,
            b"Member",
            false,
            true,
            0,
            &shorts,
            9,
            true,
            5000,
            &mut old_atk,
            &mut sk_times,
            &mob,
            &spells,
            2100,
            2100,
            true
        )
        .1,
        Some(202)
    );
    assert!(
        eval_party_list_click(
            100,
            0,
            202,
            true,
            b"Member",
            true,
            false,
            0,
            &shorts,
            9,
            true,
            5000,
            &mut old_atk,
            &mut sk_times,
            &mob,
            &spells,
            2100,
            2100,
            true
        )
        .2
        .is_some()
    );
    assert_eq!(
        eval_party_list_click(
            100,
            0,
            100,
            true,
            b"Hero",
            true,
            false,
            1,
            &shorts,
            0,
            false,
            9000,
            &mut old_atk,
            &mut sk_times,
            &mob,
            &spells,
            2100,
            2100,
            true
        )
        .3,
        Some(40)
    );

    // PlayerMenu all codes
    let mut trade = TradePacketState::default();
    let peer = PeerSnapshot {
        id: 202,
        pos_x: 2101,
        pos_y: 2101,
        guild: 77,
        guild_level: 1,
        in_party: false,
    };
    for code in [641, 643, 912, 913, 639, 642, 863, 816, 817, 818, 862, 620] {
        let _ = eval_player_menu(
            code,
            0x26E,
            &mut trade,
            &PlayerMenuContext {
                my_id: 100,
                my_pos_x: 2100,
                my_pos_y: 2100,
                my_dead: false,
                my_skin_mesh_type: 2,
                my_level: 100,
                my_hp: 500,
                my_max_hp: 500,
                my_name: b"Hero",
                my_guild: 77,
                my_guild_level: 9,
                my_coin: 60_000_000,
                op_id: 202,
                max_cam_len: 15.0,
                party_slot0_pending: false,
                trade_panel_visible: false,
                msgbox_visible: false,
                peer: Some(peer),
                op_human: Some(peer),
            },
        );
    }

    // Remaining MsgBox codes
    let mut attr_map = vec![0_u8; 1024 * 1024];
    attr_map[(2100 / 4) * 1024 + (2100 / 4)] = 0x10;
    for code in [
        6194, 6196, 818, 16, 883, 60, 65_859, 6_434, 81_923, 86_019, 51, 890, 271,
    ] {
        let _ = dispatch_msgbox_event(
            &mut trade,
            &mut old_atk,
            &MsgBoxContext {
                message_code: code,
                arg: 0x0001_0002,
                event_server_time: 15_000,
                timer_server_time: 15_000,
                my_id: 100,
                char_id: 100,
                tid: 202,
                my_guild: 77,
                my_name: b"Hero",
                peer_name: None,
                trade_panel_visible: false,
                pos_x: 2100,
                pos_y: 2100,
                move_next_x: 0,
                move_next_y: 0,
                attr_map: &attr_map,
                sell_item: Some(SellItemSlot {
                    item_s_index: 500,
                    cell_x: 0,
                    cell_y: 0,
                    grid_control_id: 65_556,
                    check_type: 0,
                    check_pos: 6,
                }),
                has_inv_and_shop: true,
                merchant_id: 404,
                dest_type: -1,
                dest_pos: -1,
                mob: &mob,
                spells: &spells,
                find_hell_buy_slot: &|_, _, _| None,
            },
        );
    }

    let _ = eval_rps(100, 0);
    let _ = eval_rps(100, 1);
    let _ = eval_rps(100, 2);
}
