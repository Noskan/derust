//! Property-based `proptest` invariant suites verifying memory safety, monotonic EXP bars,
//! `STextState` formatting invariants, `ListBoxModel` ring invariants, and `eval_input_ok`
//! 32-bit overflow rejection across arbitrary inputs.

#![forbid(unsafe_code)]

use proptest::prelude::*;
use tmclient_ui::cc_macro::{CcMacroState, VisualOptionsState};
use tmclient_ui::chat_router::ChatRouterState;
use tmclient_ui::exp_tables::compute_exp_hud;
use tmclient_ui::input_coin::{InputOkContext, eval_input_ok};
use tmclient_ui::listbox_model::{ListBoxItemData, ListBoxModel};
use tmclient_ui::text_format::{CommaMode, STextState, compute_bright_text_color, cstr_slice, write_padded_i64};
use tmclient_ui::wire_packets::{AutoTradePacketState, TradePacketState};

proptest! {
    #[test]
    fn prop_stext_never_mutates_input_or_overflows(
        raw in proptest::collection::vec(1_u8..=254, 0..180),
        mode in 0_i8..=2,
        bright in 0_i32..=220,
        col in any::<u32>(),
    ) {
        let copy_before = raw.clone();
        let mut st = STextState {
            comma_mode: CommaMode::from_raw(mode),
            ..STextState::default()
        };
        st.set_text_color(col, bright);
        st.set_text(Some(&raw), 0);
        prop_assert_eq!(raw, copy_before);
        prop_assert!(cstr_slice(&st.primary).len() <= 255);
        prop_assert!(cstr_slice(&st.seg2).len() <= 255);
        prop_assert!(cstr_slice(&st.seg3).len() <= 255);
        prop_assert!(cstr_slice(&st.seg4).len() <= 255);
        let adj = compute_bright_text_color(col, bright);
        prop_assert_eq!(adj & 0xFF00_0000, col & 0xFF00_0000);
    }

    #[test]
    fn prop_stext_numeric_preserves_all_digits(
        val in 1_i64..=999_999_999_999,
        lead_spaces in 0_usize..=8,
        segmented in any::<bool>(),
    ) {
        let mut buf = [0_u8; 64];
        buf[..lead_spaces].fill(b' ');
        let n = write_padded_i64(&mut buf[lead_spaces..56], val, 0, b' ');
        buf[lead_spaces + n] = 0;

        let mut st = STextState {
            comma_mode: if segmented { CommaMode::Segmented4 } else { CommaMode::Plain },
            ..STextState::default()
        };
        st.set_text(Some(&buf), 0);

        let mut recovered = Vec::new();
        for seg in [&st.primary, &st.seg2, &st.seg3, &st.seg4] {
            for &b in cstr_slice(seg) {
                if b.is_ascii_digit() {
                    recovered.push(b);
                }
            }
            if !segmented {
                break;
            }
        }
        prop_assert_eq!(&recovered[..], &buf[lead_spaces..lead_spaces + n]);
    }

    #[test]
    fn prop_listbox_ring_invariants(
        max_c in 2_i32..=16,
        vis_c in 1_i32..=8,
        has_sb in any::<bool>(),
        editable in 0_i32..=1,
        ops in proptest::collection::vec((0_u8..=3, -2_i32..=20), 1..40),
    ) {
        let mut lb = ListBoxModel::new(max_c, vis_c, has_sb);
        lb.editable = editable.min(max_c - 1);
        for (op, arg) in ops {
            match op {
                0 => {
                    lb.add_item(ListBoxItemData::new_text(b"row", 0xFFFF_FFFF), 999);
                }
                1 => {
                    lb.add_wrapped_text(b"texto longo com espacos para testar wrap", 0xFFFF_0000, 14, 999);
                }
                _ => {
                    let _ = lb.delete_item(arg);
                }
            }
            prop_assert!(lb.num_items() >= 0);
            prop_assert!(lb.num_items() <= (lb.max_count - lb.editable).max(1));
            prop_assert!(lb.start_item_index >= 0);
        }
    }

    #[test]
    fn prop_exp_hud_safe_across_all_levels_and_64bit_exp(
        lvl in -20_i32..=450,
        tier in 0_i32..=2,
        exp in 0_i64..=50_000_000_000,
        fake_exp in -100_i32..=500_000,
    ) {
        let snap = compute_exp_hud(lvl, tier, exp, fake_exp, false);
        for &l in &snap.lamps {
            prop_assert!(l == 0 || l == 1);
        }
        for (&cur, &max) in snap.bars_cur.iter().zip(snap.bars_max.iter()) {
            prop_assert!(max >= 0);
            prop_assert!(cur >= 0 && cur <= max);
        }
    }

    #[test]
    fn prop_input_ok_never_truncates_past_i32_max(
        mode in 0_i32..=12,
        raw_num in -1000_i64..=10_000_000_000,
        inv_coin in 0_i32..=500_000_000,
        cargo_coin in 0_i32..=500_000_000,
    ) {
        let mut buf = [0_u8; 32];
        let n = write_padded_i64(&mut buf[..30], raw_num, 0, b' ');
        buf[n] = 0;

        let mut trade = TradePacketState::default();
        let mut autotrade = AutoTradePacketState::default();
        let mut chat = ChatRouterState::default();
        let out = eval_input_ok(
            &buf,
            &mut trade,
            &mut autotrade,
            &mut chat,
            &InputOkContext {
                coin_msg_type: mode,
                my_id: 100,
                char_id: 100,
                my_name: b"Hero",
                peer_name: Some(b"Peer"),
                server_time: 10_000,
                inv_coin,
                cargo_coin,
                last_autotrade_pos: -1,
                autotrade_slot_occupied: [false; 10],
                cargo_item_at_pos: None,
                split_ctx: None,
                curse_rules: &[],
                legacy_compat: false,
            },
        );
        if raw_num > i64::from(i32::MAX) || raw_num < 0 {
            prop_assert!(out.packet_16.is_none());
            prop_assert!(out.packet_156.is_none());
        }
    }

    #[test]
    fn prop_cc_macro_and_visual_bounds(
        auto_m in -5_i32..=10,
        pos_m in -5_i32..=10,
        hp_t in -20_i32..=120,
        mt_t in -20_i32..=120,
        px in 0_i32..=4096,
        py in 0_i32..=4096,
    ) {
        let mut cc = CcMacroState::default();
        cc.set_position_mode(pos_m, Some((px, py)), true);
        cc.set_game_auto(auto_m, Some((px, py)), true);
        cc.set_hp_threshold(hp_t, b"off", b"on %d");
        cc.set_mount_threshold(mt_t, b"off", b"on %d");
        prop_assert!((0..=3).contains(&cc.game_auto));
        prop_assert!((0..=2).contains(&cc.position_mode));
        prop_assert!((0..=95).contains(&cc.hp_threshold));
        prop_assert!((0..=95).contains(&cc.mount_threshold));

        let mut vis = VisualOptionsState::default();
        for _ in 0..7 {
            let _ = vis.cycle_chat_backdrop();
        }
        prop_assert!(vis.chat_backdrop_step < 5);
    }
}
