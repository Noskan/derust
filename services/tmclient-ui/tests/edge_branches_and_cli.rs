//! Rejection-branch coverage tests for `player_menu`, `msgbox_dispatch`, `input_coin`,
//! `controls_dispatch`, and the `tmclient-ui-cli` binary entrypoint.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tmclient_common::types::{Item, Mob, SpellEntry};
use tmclient_ui::chat_router::ChatRouterState;
use tmclient_ui::controls_dispatch::{eval_add_special, eval_party_list_click};
use tmclient_ui::input_coin::{InputOkContext, SplitItemContext, eval_input_ok};
use tmclient_ui::msgbox_dispatch::{MsgBoxContext, SellItemSlot, dispatch_msgbox_event};
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext, eval_player_menu};
use tmclient_ui::wire_packets::{AutoTradePacketState, TradePacketState};

#[test]
fn player_menu_all_rejection_and_modal_branches() {
    let mut trade = TradePacketState {
        opponent_id: 99,
        ..TradePacketState::default()
    };
    let peer = PeerSnapshot {
        id: 202,
        pos_x: 3000,
        pos_y: 3000,
        guild: 12,
        guild_level: 5,
        in_party: true,
    };

    // Far peer, dead self, in_party op, pending slot0, trade busy, msgbox already visible
    for code in [641, 643, 912, 913, 639, 642, 863, 816, 817, 818, 862, 999] {
        for msg_vis in [false, true] {
            let _ = eval_player_menu(
                code,
                0x26D,
                &mut trade,
                &PlayerMenuContext {
                    my_id: 100,
                    my_pos_x: 2610,
                    my_pos_y: 1710,
                    my_dead: false,
                    my_skin_mesh_type: 1,
                    my_level: 50,
                    my_hp: 100,
                    my_max_hp: 100,
                    my_name: b"Hero",
                    my_guild: 77,
                    my_guild_level: 1,
                    my_coin: 100,
                    op_id: 202,
                    max_cam_len: 15.0,
                    party_slot0_pending: true,
                    trade_panel_visible: true,
                    msgbox_visible: msg_vis,
                    peer: Some(peer),
                    op_human: Some(peer),
                },
            );
        }
    }

    // 912 low coin (peer guild == 0), 913 guild==0 / rank 5 / low coin (same guild rank 1), 643 busy
    for (g, gl, coin, px, py) in [
        (0_u16, 0_i16, 500_i32, 2100_i32, 2100_i32),
        (77, 5, 60_000_000, 2100, 2100),
        (77, 1, 1000, 2100, 2100),
    ] {
        let p = PeerSnapshot {
            id: 202,
            pos_x: px,
            pos_y: py,
            guild: g,
            guild_level: gl,
            in_party: false,
        };
        for code in [641, 643, 912, 913, 639] {
            let _ = eval_player_menu(
                code,
                0x26F,
                &mut trade,
                &PlayerMenuContext {
                    my_id: 100,
                    my_pos_x: px,
                    my_pos_y: py,
                    my_dead: false,
                    my_skin_mesh_type: 1,
                    my_level: 50,
                    my_hp: 100,
                    my_max_hp: 100,
                    my_name: b"Hero",
                    my_guild: 77,
                    my_guild_level: 9,
                    my_coin: coin,
                    op_id: 202,
                    max_cam_len: 15.0,
                    party_slot0_pending: true,
                    trade_panel_visible: true,
                    msgbox_visible: false,
                    peer: Some(p),
                    op_human: Some(p),
                },
            );
        }
    }
}

#[test]
fn msgbox_input_coin_and_controls_rejection_branches() {
    let mut trade = TradePacketState::default();
    let mut autotrade = AutoTradePacketState::default();
    let mut chat = ChatRouterState::default();

    // InputOk: empty, "all" on mode 2 & mode 3, negative, mode 4 missing cargo item,
    // mode 8 invalid guild name (0xA1, 0xA1), mode 12 None & check_type != 1
    for (mode, txt, sp_type) in [
        (0, b"".as_slice(), 1_i16),
        (2, b"all", 1),
        (3, b"all", 1),
        (0, b"-50", 1),
        (4, b"1000", 1),
        (8, b"\xA1\xA1bad", 1),
        (12, b"1", 0),
        (99, b"10", 1),
    ] {
        let mut it = Item::empty();
        it.index = 401;
        it.effects[0].effect = 61;
        it.effects[0].value = 5;
        let _ = eval_input_ok(
            txt,
            &mut trade,
            &mut autotrade,
            &mut chat,
            &InputOkContext {
                coin_msg_type: mode,
                my_id: 100,
                char_id: 100,
                my_name: b"Hero",
                peer_name: Some(b"Rival"),
                server_time: 5000,
                inv_coin: 1000,
                cargo_coin: 2000,
                last_autotrade_pos: 2,
                autotrade_slot_occupied: [false; 10],
                cargo_item_at_pos: None,
                split_ctx: if mode == 12 {
                    Some(SplitItemContext {
                        item: it,
                        cell_x: 0,
                        cell_y: 0,
                        grid_control_id: 67_072,
                        check_type_result: sp_type,
                    })
                } else {
                    None
                },
                curse_rules: &[],
                legacy_compat: false,
            },
        );
    }

    // AddSpecial class_tier == 2 branches (TK 205, BM 233, FM 200)
    for cls in [0_u8, 1, 2] {
        let mut mob = Mob {
            class: cls,
            learned_skill: [0x4000_0000, 0xFFFF_FFFF],
            ..Mob::default()
        };
        mob.equip[0].effects[1].value = 1;
        let _ = eval_add_special(0, false, 100, &mob, 10, false);
    }

    // PartyListClick: cooldown, low mana, char_id >= 1000, out-of-range
    let mob_low_mp = Mob::default();
    let spells = vec![
        SpellEntry {
            delay: 5,
            mana_spent: 500,
            ..SpellEntry::default()
        };
        248
    ];
    let mut old_atk = 1000_u32;
    let mut sk_times = [4000_u32; 248];
    let mut shorts = [-1_i8; 20];
    shorts[0] = 27;
    // Cooldown block
    let _ = eval_party_list_click(
        100,
        0,
        202,
        true,
        b"M",
        true,
        false,
        0,
        &shorts,
        0,
        false,
        5000,
        &mut old_atk,
        &mut sk_times,
        &mob_low_mp,
        &spells,
        2100,
        2100,
        false,
    );
    // Low mana block
    let r_low = eval_party_list_click(
        100,
        0,
        202,
        true,
        b"M",
        true,
        false,
        0,
        &shorts,
        0,
        false,
        20_000,
        &mut old_atk,
        &mut sk_times,
        &mob_low_mp,
        &spells,
        2100,
        2100,
        false,
    );
    assert_eq!(r_low.3, Some(30));
    // Ctrl-kick >= 1000 ignored
    let _ = eval_party_list_click(
        100,
        0,
        1500,
        true,
        b"NPC",
        false,
        true,
        0,
        &shorts,
        0,
        false,
        20_000,
        &mut old_atk,
        &mut sk_times,
        &mob_low_mp,
        &spells,
        2100,
        2100,
        false,
    );

    // MsgBox: 601 peer None, 16 no teleport attr, 740 check_type != 1, 890 !has_inv_and_shop,
    // 84 cooldown & low mana, unknown 99999
    let mut atk_ts = 14_500_u32;
    for code in [601, 16, 740, 890, 84, 99_999] {
        let _ = dispatch_msgbox_event(
            &mut trade,
            &mut atk_ts,
            &MsgBoxContext {
                message_code: code,
                arg: 202,
                event_server_time: 15_000,
                timer_server_time: if code == 84 { 20_000 } else { 15_000 },
                my_id: 100,
                char_id: 100,
                tid: 202,
                my_guild: 77,
                my_name: b"Hero",
                peer_name: None,
                trade_panel_visible: false,
                pos_x: 10,
                pos_y: 10,
                move_next_x: 0,
                move_next_y: 0,
                attr_map: &[],
                sell_item: Some(SellItemSlot {
                    item_s_index: 412,
                    cell_x: 0,
                    cell_y: 0,
                    grid_control_id: 67_072,
                    check_type: 0,
                    check_pos: -1,
                }),
                has_inv_and_shop: false,
                merchant_id: 0,
                dest_type: -1,
                dest_pos: -1,
                mob: &mob_low_mp,
                spells: &spells,
                find_hell_buy_slot: &|_, _, _| None,
            },
        );
    }
}

fn find_layer() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .unwrap();
    let local = root.join("build/migration-wave6/client-layer");
    if local.join("ItemList.bin").is_file() {
        return local;
    }
    let tmp = env::temp_dir().join("derust-tmclient-ui-ci-layer");
    if !tmp.join("ItemList.bin").is_file() {
        let _ = fs::create_dir_all(&tmp);
        let st = Command::new("python3")
            .arg(root.join("tools/global_client_data.py"))
            .arg("build")
            .arg(root.join("data/global"))
            .arg(&tmp)
            .arg("--status-url")
            .arg("http://127.0.0.1/serv00.htm")
            .arg("--ip")
            .arg("127.0.0.1")
            .status()
            .unwrap();
        assert!(st.success());
    }
    tmp
}

#[test]
fn cli_binary_parity_and_bench_modes_succeed() {
    let bin = env!("CARGO_BIN_EXE_tmclient-ui-cli");
    let layer = find_layer();
    let p_out = Command::new(bin)
        .arg(&layer)
        .arg("--parity")
        .arg("2")
        .arg("--legacy-compat")
        .output()
        .expect("run cli --parity");
    assert!(p_out.status.success());

    let b_out = Command::new(bin)
        .arg(&layer)
        .arg("--bench")
        .arg("2")
        .output()
        .expect("run cli --bench");
    assert!(b_out.status.success());
}
