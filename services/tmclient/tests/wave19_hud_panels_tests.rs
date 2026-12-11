//! Wave 19 Part A integration tests against real `build/derust-cliente/Derust/` + `data/global/`:
//! verifies `.rc.bin` field HUD load (+ fallback), HP/MP/Mount/64-bit EXP + blinking `HudAffectSoA`
//! primitives, multi-tab chat/slash/whisper/flood-guard + `InputCoin` + `PlayerMenu` + `MsgBox`
//! wire packets, and real `Mixlist.bin` `MixTableSoA` + `MixSession` + `CombineItem4` crafting.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use tmclient::hud::{bars_affects::*, chat_modals::*, hud_state::*, panels_mix::*};
use tmclient::scenes::{EnteredFieldState, copy_cstr_fixed, new_wire_pkt};
use tmclient::widgets::{ControlPayload, UiDrawPrimitive};
use tmclient::{bootstrap::ClientBootstrapData, clock_input::UiInputSnapshot, vfs::AssetVfs};
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::effects::{EF_AMOUNT, EF_MOUNTFEED, EF_MOUNTHP};
use tmclient_common::types::{BonusEffect, Item, MAX_CARGO, Mob, Score};
use tmclient_gameplay::mission_combine::{MSG_MISSION_BYTES, MissionCombineRequest, MissionVolumeSlot};
use tmclient_gameplay::mix_types::{COLOR_TEXT_READY, MSG_COMBINE_ITEM_BYTES};
use tmclient_net::header::PacketHeader;
use tmclient_ui::cc_macro::CHAT_BACKDROP_COLORS;
use tmclient_ui::input_coin::SplitItemContext;
use tmclient_ui::msgbox_dispatch::{MsgBoxContext, SellItemSlot};
use tmclient_ui::panel_coordinator::*;
use tmclient_ui::player_menu::{PeerSnapshot, PlayerMenuContext};

#[rustfmt::skip]
fn locate_assets() -> (PathBuf, Option<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    let (loc, shr) = (root.join("build/derust-cliente/Derust"), Path::new("/home/noskan/Documentos/derust/build/derust-cliente/Derust"));
    (root.join("data/global"), loc.is_dir().then_some(loc).or_else(|| shr.is_dir().then(|| shr.to_path_buf())))
}
#[rustfmt::skip]
fn load_atlas(vfs: &AssetVfs) -> UiTextureAtlas {
    UiTextureAtlas::parse_text(&String::from_utf8_lossy(&vfs.read("UI/UITextureSetList.txt").unwrap_or_default()))
}
#[rustfmt::skip]
fn pkt_hdr(pkt: &[u8]) -> PacketHeader {
    let hdr = PacketHeader::decode(pkt).expect("valid 12-byte wire header");
    assert_eq!(usize::from(hdr.size), pkt.len());
    hdr
}

#[rustfmt::skip]
fn mk_entered() -> EnteredFieldState {
    let mut mob = Mob {
        class: 3, learned_skill: [0x00FF_FFFF, 0x0000_00FF],
        current_score: Score { level: 355, max_hp: 20_000, max_mp: 12_000, hp: 15_500, mp: 9_400, str_stat: 420, int_stat: 310, dex_stat: 980, con_stat: 640, special: [180, 195, 200, 200], ..Score::default() },
        ..Mob::default()
    };
    mob.equip[0].index = 31;
    mob.equip[14] = Item { index: 2360, effects: [BonusEffect { effect: EF_MOUNTHP as u8, value: 15 }, BonusEffect { effect: EF_MOUNTFEED as u8, value: 85 }, BonusEffect::default()] };
    EnteredFieldState {
        account_name: copy_cstr_fixed(b"noskan"), secret_code: [0; 16], client_id: 101, slot: 0, world_x: 2100, world_y: 2100,
        weather: 0, short_skill: core::array::from_fn(|i| (72 + (i % 12)) as u8), mob_name: copy_cstr_fixed(b"Tester"),
        coin: 987_654_321, exp: 3_850_000_000, guild: 12, mob, cargo: vec![Item::empty(); MAX_CARGO], cargo_coin: 123_456_789,
        ..EnteredFieldState::default()
    }
}

#[rustfmt::skip]
fn mk_click_snap(cx: i32, cy: i32, down: bool) -> UiInputSnapshot {
    UiInputSnapshot { cursor_x: cx, cursor_y: cy, left_down: down, left_just_pressed: down, left_just_released: !down, ..Default::default() }
}

#[test]
#[rustfmt::skip]
fn wave19_rc_bin_field_hud_bars_64bit_exp_belt_cc_and_blinking_affects() {
    let (global_dir, derust_opt) = locate_assets();
    assert!(global_dir.is_dir(), "expected data/global");
    let vfs = AssetVfs::from_dirs(&global_dir, derust_opt.as_deref()).expect("index VFS");
    let boot = ClientBootstrapData::load(&vfs);
    assert!(boot.has_item_list && boot.has_skill_data && boot.has_mix_list);
    let atlas = load_atlas(&vfs);

    let fb_hud = FieldHudController::boot(&AssetVfs::from_dir(&global_dir).unwrap(), &boot, None);
    assert!(!fb_hud.bars.loaded_rc_bin && fb_hud.bars.widgets.get(ID_HP_BAR).is_some());

    let mut hud = FieldHudController::boot(&vfs, &boot, None);
    if derust_opt.is_some() { assert!(hud.bars.loaded_rc_bin, "expected real UI/FieldScene2.bin load"); }
    for hidden_id in [90_631, 90_624, 589_832, 65_696, 65_670] {
        if let Some(idx) = hud.bars.widgets.find_idx(hidden_id) { assert!(!hud.bars.widgets.is_effectively_visible(idx)); }
    }

    hud.enter_field(&mk_entered(), &boot);
    assert!(hud.bars.gold_text.text().ends_with(b"987,654,321") && hud.bars.cargo_gold_text.text().ends_with(b"123,456,789"));
    for id in [ID_HP_BAR, ID_MP_BAR, ID_MOUNT_HP_BAR, ID_MOUNT_FEED_BAR] {
        if let Some(ControlPayload::ProgressBar(pb)) = hud.bars.widgets.get(id).map(|n| &n.payload) { assert!(pb.current > 0 && pb.max_val > 0); }
    }

    hud.bars.mob_state.mob.equip[0].index = 22;
    let mut sc_pkt = new_wire_pkt(152, OPCODE_UPDATE_SCORE, 101, 2_000);
    sc_pkt[12..14].copy_from_slice(&199_i16.to_le_bytes()); sc_pkt[130..134].copy_from_slice(&[15, 20, 25, 30]); sc_pkt[144] = 42;
    for (o, v) in [(28, 25_000_i32), (32, 15_000), (36, 24_000), (40, 14_500), (136, 24_000), (140, 14_500)] { sc_pkt[o..o + 4].copy_from_slice(&v.to_le_bytes()); }
    assert!(hud.on_packet(&sc_pkt, &boot, 2_000) && hud.bars.mob_state.mob.current_score.hp == 24_000 && hud.bars.mob_state.mob.magic == 42 && hud.bars.mob_state.resist == [15, 20, 25, 30]);

    let mut etc_pkt = new_wire_pkt(44, OPCODE_UPDATE_ETC, 101, 2_010);
    etc_pkt[16..24].copy_from_slice(&4_250_000_000_i64.to_le_bytes());
    etc_pkt[40..44].copy_from_slice(&1_500_000_000_i32.to_le_bytes());
    assert!(hud.on_packet(&etc_pkt, &boot, 2_010) && hud.bars.gold_text.text().ends_with(b"1,500,000,000"));
    if let Some(ControlPayload::ProgressBar(pb0)) = hud.bars.widgets.get(ID_EXP_BAR_BASE).map(|n| &n.payload) { assert!(pb0.max_val > 0); }

    assert!(hud.handle_key_press(0x74, &boot, 2_020) && hud.bars.select_short_skill == 4);
    assert!(hud.handle_key_press(b'Z', &boot, 2_030) && hud.bars.cc_macro.skill_belt_page == 1 && hud.bars.select_short_skill == 14);
    let tex_before = hud.bars.cc_macro.main_button_visual().0;
    for btn_id in [ID_CC_SYSTEM_BTN, ID_CC_MAIN_BTN] {
        if let Some(r) = hud.bars.widgets.screen_rect_by_id(btn_id) {
            let (cx, cy) = ((r.x + 2.0) as i32, (r.y + 2.0) as i32);
            hud.step_frame(&mk_click_snap(cx, cy, true), &boot, 2_040);
            hud.step_frame(&mk_click_snap(cx, cy, false), &boot, 2_050);
        }
    }
    assert!(hud.bars.cc_macro.panel_visible && hud.bars.cc_macro.main_button_visual().0 != tex_before);

    let mut cal_pkt = new_wire_pkt(140, OPCODE_MSG_PANEL, 0, 2_100);
    cal_pkt[12..19].copy_from_slice(b"!#24100");
    assert!(hud.on_packet(&cal_pkt, &boot, 2_100));

    let mut aff_pkt = new_wire_pkt(268, OPCODE_UPDATE_AFFECT, 101, 3_000);
    for (slot, tp, lv, val, tm) in [(0, 4_u8, 10_u8, 200_u16, 120_u32), (1, 8, 5, 1, 1), (2, 34, 0, 1, 6_240_095)] {
        let o = 12 + slot * 8;
        (aff_pkt[o], aff_pkt[o + 1]) = (tp, lv);
        aff_pkt[o + 2..o + 4].copy_from_slice(&val.to_le_bytes());
        aff_pkt[o + 4..o + 8].copy_from_slice(&tm.to_le_bytes());
    }
    assert!(hud.on_packet(&aff_pkt, &boot, 3_000) && (hud.bars.st_affect[0].level, hud.bars.st_affect[0].value) == (10, 200));
    assert_eq!((hud.bars.affect_soa.active_mask.count_ones(), hud.bars.affect_soa.rental_free_days[2]), (3, 25));
    assert!(hud.bars.affect_soa.slot0_food_color.is_some());

    let (mut prims_on, mut prims_off) = (Vec::new(), Vec::new());
    hud.step_frame(&UiInputSnapshot::default(), &boot, 3_050);
    assert!(hud.bars.affect_visible[1]);
    hud.emit_draw_primitives(&atlas, [800, 600], &mut prims_on);
    hud.step_frame(&UiInputSnapshot::default(), &boot, 3_350);
    assert!(!hud.bars.affect_visible[1]);
    hud.emit_draw_primitives(&atlas, [800, 600], &mut prims_off);
    assert!(prims_on.len() > prims_off.len());
    hud.step_frame(&UiInputSnapshot::default(), &boot, 3_700);
    assert!(hud.bars.affect_visible[1]);
}

#[test]
#[rustfmt::skip]
fn wave19_multitab_chat_slash_whisper_flood_guard_input_coin_playermenu_and_msgbox() {
    let (global_dir, derust_opt) = locate_assets();
    let vfs = AssetVfs::from_dirs(&global_dir, derust_opt.as_deref()).unwrap();
    let boot = ClientBootstrapData::load(&vfs);
    let mut hud = FieldHudController::boot(&vfs, &boot, None);
    hud.enter_field(&mk_entered(), &boot);
    (hud.party_count, hud.guild_level) = (2, 9);

    assert_eq!(hud.chat.cycle_backdrop_light(), CHAT_BACKDROP_COLORS[1]);
    for (t, line, want_op, want_len) in CHAT_CASES {
        let _ = hud.submit_chat_line(line, &boot, t);
        let pkts = hud.take_outbound_packets();
        let h = pkt_hdr(&pkts[0]);
        assert_eq!((pkts.len(), h.msg_type, pkts[0].len(), h.id), (1, want_op, want_len, 101));
    }
    let _ = hud.submit_chat_line(b"/relo Ally", &boot, 38_000);
    assert_eq!((&hud.chat.router.summoner2[..4], hud.chat.router.last_relo_state), (&b"Ally"[..], 2));
    assert!(!hud.chat.recall_chat_history(true).is_empty() && (0..5).any(|_| hud.chat.recall_whisper_target() == b"/Rival "));

    let mut in_wh = new_wire_pkt(160, OPCODE_WHISPER, 202, 39_000);
    in_wh[12..28].copy_from_slice(&copy_cstr_fixed::<16>(b"Rival"));
    in_wh[28..40].copy_from_slice(b"segredo\0\0\0\0\0");
    assert!(hud.on_packet(&in_wh, &boot, 39_000) && !hud.chat.tabs[ChatTab::Whisper as usize].items.is_empty());

    for k in 0..4_u32 { let _ = hud.submit_chat_line(format!("burst-{k}").as_bytes(), &boot, 50_000 + k * 200); }
    assert_eq!(hud.take_outbound_packets().len(), 4);
    let blocked = hud.submit_chat_line(b"burst-4", &boot, 50_900);
    assert!(blocked.packet_140.is_none() && hud.take_outbound_packets().is_empty());

    let (my_name, coins) = (hud.bars.mob_state.mob_name, (hud.bars.mob_state.coin, hud.bars.cargo_coin));
    for (mode, txt, split, want_op) in mk_coin_cases() {
        hud.chat.open_input_coin(mode, b"Coin", split);
        hud.chat.input_coin.edit_cp1252 = txt.to_vec();
        let _ = hud.chat.confirm_input_coin(101, &my_name, coins, None, 60_000, &mut hud.panels.trade, &mut hud.panels.autotrade, &mut hud.outbound_packets);
        let out = hud.take_outbound_packets();
        if mode == COIN_MODE_GOLD_DROP {
            assert!(out.is_empty(), "COIN_MODE_GOLD_DROP must not emit invalid sour_type=0 0x0272");
        } else {
            assert_eq!(pkt_hdr(&out[0]).msg_type, want_op);
        }
    }
    hud.chat.open_input_coin(COIN_MODE_GOLD_DROP, b"Overflow", None);
    hud.chat.input_coin.edit_cp1252 = b"9999999999".to_vec();
    let _ = hud.chat.confirm_input_coin(101, &my_name, coins, None, 60_100, &mut hud.panels.trade, &mut hud.panels.autotrade, &mut hud.outbound_packets);
    assert!(hud.take_outbound_packets().is_empty());
    hud.chat.input_coin.visible = false;

    let peer = mk_peer();
    let pm_ctx = mk_pm_ctx(&my_name, peer);
    for (code, ctrl, want_op) in [(641, 0, 0x037F_u16), (643, 0, OPCODE_TRADE), (639, 0x26D, 0x039F), (912, 0, 0x03D5)] {
        hud.chat.open_player_menu(peer, b"PeerKnight", 240.0, 180.0);
        let _ = hud.chat.dispatch_player_menu((code, ctrl), &mut hud.panels.trade, &pm_ctx, &boot.strdef, &mut hud.outbound_packets);
        assert_eq!(pkt_hdr(&hud.take_outbound_packets()[0]).msg_type, want_op);
    }
    hud.chat.open_player_menu(peer, b"PeerKnight", 240.0, 180.0);
    let _ = hud.chat.dispatch_player_menu((MENU_CODE_WHISPER, 0), &mut hud.panels.trade, &pm_ctx, &boot.strdef, &mut hud.outbound_packets);
    assert!(hud.is_chat_typing());
    hud.chat.typing_active = false;

    let sell = Some(mk_sell_slot());
    for (code, want_op) in [(740_u32, 0x02E4_u16), (890, 0x037A)] {
        hud.chat.open_msgbox(code, 0, b"Confirm?", sell);
        let mctx = mk_mb_ctx(code, sell, &hud.bars.mob_state.mob);
        let _ = hud.chat.confirm_msgbox(&mctx, &mut hud.panels.trade, &mut hud.outbound_packets);
        assert_eq!(pkt_hdr(&hud.take_outbound_packets()[0]).msg_type, want_op);
    }
}

#[test]
#[rustfmt::skip]
fn wave19_panels_hotkeys_shop_trade_autotrade_and_real_mixlist_combine_packets() {
    let (global_dir, derust_opt) = locate_assets();
    let vfs = AssetVfs::from_dirs(&global_dir, derust_opt.as_deref()).unwrap();
    let boot = ClientBootstrapData::load(&vfs);
    let atlas = load_atlas(&vfs);
    let mut hud = FieldHudController::boot(&vfs, &boot, None);
    hud.enter_field(&mk_entered(), &boot);
    hud.chat.backdrop_color_argb = 0;

    assert!(!hud.wants_mouse_at(450.0, 220.0) && hud.wants_mouse_at(240.0, 560.0));
    assert!(
        hud.handle_key_press(b'I', &boot, 1_000)
            && hud.panels.is_visible(PNL_INVEN)
            && !hud.wants_mouse_at(250.0, 120.0)
            && hud.wants_mouse_at(600.0, 120.0)
    );
    assert!(hud.handle_key_press(b'C', &boot, 1_010) && hud.panels.is_visible(PNL_CHAR));
    assert!(hud.handle_key_press(b'S', &boot, 1_020) && hud.panels.is_visible(PNL_SKILL));
    assert!(hud.handle_key_press(0x0D, &boot, 1_030) && hud.is_chat_typing());
    assert!(hud.handle_key_press(0x1B, &boot, 1_040) && !hud.is_chat_typing());
    for _ in 0..4 { let _ = hud.handle_key_press(0x1B, &boot, 1_050); }
    assert!(hud.panels.is_visible(PNL_SYSTEM));
    let _ = hud.handle_key_press(0x1B, &boot, 1_060);
    assert!(!hud.panels.is_visible(PNL_SYSTEM));

    hud.panels.request_npc_shop(1050, &mut hud.outbound_packets);
    assert_eq!(pkt_hdr(&hud.take_outbound_packets()[0]).msg_type, OPCODE_REQ_SHOP_LIST);
    let mut shop_pkt = new_wire_pkt(236, OPCODE_SHOP_LIST, 1050, 2_000);
    shop_pkt[12..16].copy_from_slice(&1_i32.to_le_bytes());
    shop_pkt[16..18].copy_from_slice(&413_i16.to_le_bytes());
    assert!(hud.on_packet(&shop_pkt, &boot, 2_000) && hud.panels.is_visible(PNL_SHOP) && hud.panels.shop_items[0].index == 413);

    let mut tr_pkt = new_wire_pkt(156, OPCODE_TRADE, 205, 3_000);
    tr_pkt[148..152].copy_from_slice(&5_000_i32.to_le_bytes());
    tr_pkt[154..156].copy_from_slice(&205_u16.to_le_bytes());
    assert!(hud.on_packet(&tr_pkt, &boot, 3_000) && hud.chat.msgbox.visible && hud.chat.msgbox.message_code == 601);
    hud.confirm_active_msgbox(&boot, 3_010);
    let _ = hud.take_outbound_packets();
    assert!(hud.on_packet(&tr_pkt, &boot, 3_020) && hud.panels.is_visible(PNL_TRADE));
    assert!(hud.panels.toggle_trade_lock(6_000, &mut hud.outbound_packets).is_ok());
    let _ = hud.take_outbound_packets();
    assert!(hud.panels.my_trade_check);
    tr_pkt[148..152].copy_from_slice(&1_i32.to_le_bytes());
    assert!(hud.on_packet(&tr_pkt, &boot, 6_500) && !hud.panels.my_trade_check);
    let _ = hud.handle_key_press(0x1B, &boot, 6_600);
    assert_eq!(pkt_hdr(&hud.take_outbound_packets()[0]).msg_type, OPCODE_CLOSE_TRADE);

    hud.panels.autotrade.desc[..7].copy_from_slice(b"Loja+15");
    (hud.panels.autotrade.items[0].index, hud.panels.autotrade.carry_pos[0], hud.panels.autotrade.trade_money[0]) = (413, 0, 1_000_000);
    assert!(hud.panels.start_autotrade(&mut hud.outbound_packets).is_ok());
    let at_pkt = hud.take_outbound_packets();
    assert_eq!((pkt_hdr(&at_pkt[0]).msg_type, at_pkt[0].len()), (0x0397, 196));

    let (r_idx, npc_tuple, carry, want_mix_op) = build_real_mix_test_case(&hud, &boot);
    hud.panels.sync_carry_and_cargo(&carry, &[], 101);
    assert!(hud.panels.open_mix_npc(npc_tuple, true, &mut hud.outbound_packets) > 0);
    let slot = hud.panels.mix_session.result_slot_recipe.iter().position(|&ri| ri as usize == r_idx).unwrap();
    hud.panels.select_and_scan_mix_recipe(slot, true, &boot, &hud.mix_msgs);
    assert!(hud.panels.mix_session.rows.iter().any(|r| r.name_len > 0 && r.name_color == COLOR_TEXT_READY));
    let mut mix_prims = Vec::new();
    hud.emit_draw_primitives(&atlas, [800, 600], &mut mix_prims);
    assert!(hud.panels.is_visible(PNL_MRMIX) && mix_prims.iter().any(|p| matches!(p, UiDrawPrimitive::TextLabel { .. })));

    let mix_wire = hud.panels.execute_mix_combine(i32::MAX, &boot, &hud.mix_msgs, &mut hud.outbound_packets).unwrap();
    assert_eq!((pkt_hdr(&mix_wire).msg_type, mix_wire.len()), (want_mix_op, MSG_COMBINE_ITEM_BYTES));
    let _ = hud.take_outbound_packets();

    for st in ALL_STATIONS {
        hud.panels.open_combine_station(st, 0, &mut hud.outbound_packets);
        if st.is_three_slot() { assert!(hud.panels.is_visible(PNL_ITEMMIX4) && !hud.panels.bind_station_slot(3, carry[0], 0)); }
        let it413 = Item { index: 413, ..Item::empty() };
        assert!(hud.panels.bind_station_slot(0, it413, 0) && hud.panels.bind_station_slot(1, it413, 1));
        let wire = hud.panels.execute_station_combine(&mut hud.outbound_packets).unwrap().unwrap();
        assert_eq!((pkt_hdr(&wire).msg_type, wire.len()), (st.opcode(), MSG_COMBINE_ITEM_BYTES));
        let _ = hud.take_outbound_packets();
    }
    let m_wire = hud.panels.execute_mission_combine(&mk_mission_req(), &mut hud.outbound_packets).unwrap();
    assert_eq!((pkt_hdr(&m_wire).msg_type, m_wire.len()), (0x02D4, MSG_MISSION_BYTES));
    assert!(hud.on_packet(&new_wire_pkt(12, OPCODE_COMBINE_COMPLETE, 101, 9_000), &boot, 9_000));
    assert!(!hud.panels.is_visible(PNL_ITEMMIX4) && !hud.panels.is_visible(PNL_MRMIX));
}

#[rustfmt::skip]
const ALL_STATIONS: [CombineNpcStation; 6] = [
    CombineNpcStation::TinyCombine4, CombineNpcStation::Agatha, CombineNpcStation::Odin,
    CombineNpcStation::Aylin, CombineNpcStation::Ehre, CombineNpcStation::Shany,
];
#[rustfmt::skip]
const CHAT_CASES: [(u32, &[u8], u16, usize); 6] = [
    (10_000, b"ola armia", OPCODE_CHAT, 140), (15_000, b"/Rival oi", OPCODE_WHISPER, 160),
    (20_000, b"/tab Hero", OPCODE_WHISPER, 160), (25_000, b"@reino", OPCODE_WHISPER, 160),
    (30_000, b"--guilda", OPCODE_WHISPER, 160), (35_000, b"=grupo", OPCODE_WHISPER, 160),
];
#[rustfmt::skip]
fn mk_coin_cases() -> [(i32, &'static [u8], Option<SplitItemContext>, u16); 5] {
    let it = Item { index: 413, effects: [BonusEffect { effect: EF_AMOUNT as u8, value: 10 }, BonusEffect::default(), BonusEffect::default()] };
    let sp = Some(SplitItemContext { item: it, cell_x: 2, cell_y: 0, grid_control_id: 67_072, check_type_result: 1 });
    [(0, b"50000", None, 0x0388), (2, b"25000", None, 0x0387), (1, b"100000", None, OPCODE_TRADE), (12, b"3", sp, 0x02E5), (COIN_MODE_GOLD_DROP, b"all", None, OPCODE_DROP_GOLD_PARM)]
}
#[rustfmt::skip]
fn mk_peer() -> PeerSnapshot { PeerSnapshot { id: 305, pos_x: 2101, pos_y: 2101, guild: 0, guild_level: 0, in_party: false } }
#[rustfmt::skip]
fn mk_sell_slot() -> SellItemSlot { SellItemSlot { item_s_index: 413, cell_x: 1, cell_y: 0, grid_control_id: 67_072, check_type: 1, check_pos: -1 } }
#[rustfmt::skip]
fn mk_pm_ctx<'a>(my_name: &'a [u8; 16], peer: PeerSnapshot) -> PlayerMenuContext<'a> {
    PlayerMenuContext { my_id: 101, my_pos_x: 2100, my_pos_y: 2100, my_dead: false, my_skin_mesh_type: 4, my_level: 355, my_hp: 15_500, my_max_hp: 20_000, my_name, my_guild: 12, my_guild_level: 9, my_coin: 10_000_000, op_id: peer.id, max_cam_len: 18.0, party_slot0_pending: false, trade_panel_visible: false, msgbox_visible: false, peer: Some(peer), op_human: Some(peer) }
}
#[rustfmt::skip]
fn mk_mb_ctx<'a>(message_code: u32, sell_item: Option<SellItemSlot>, mob: &'a Mob) -> MsgBoxContext<'a> {
    MsgBoxContext { message_code, arg: 0, event_server_time: 70_000, timer_server_time: 70_000, my_id: 101, char_id: 101, tid: 0, my_guild: 12, my_name: b"Tester", peer_name: None, trade_panel_visible: false, pos_x: 2100, pos_y: 2100, move_next_x: 0, move_next_y: 0, attr_map: &[], sell_item, has_inv_and_shop: true, merchant_id: 500, dest_type: -1, dest_pos: -1, mob, spells: &[], find_hell_buy_slot: &|_, _, _| None }
}
#[rustfmt::skip]
fn mk_mission_req() -> MissionCombineRequest {
    let (mut items, mut carry_pos) = ([Item::empty(); 8], [-1_i8; 8]);
    (items[0].index, carry_pos[0]) = (413, 2);
    MissionCombineRequest { char_id: 101, opcode: 0x02D4, mission_no: 1, is_2nd_class: true, require_2nd_class: false, player_level: 355, min_level: 100, player_coin: 1_000_000, required_coin: 50_000, items, carry_pos, volumes: [MissionVolumeSlot::default(); 8] }
}

#[rustfmt::skip]
fn build_real_mix_test_case(hud: &FieldHudController, boot: &ClientBootstrapData) -> (usize, (u32, i32, i32), Vec<Item>, u16) {
    let soa = &hud.panels.mix_soa;
    assert!(!soa.npc_spans.is_empty(), "real Mixlist.bin must yield MixTableSoA NPC spans");
    let (r_idx, npc_tuple) = (1..soa.npc_head.len()).find_map(|r| {
        let (h, nx, ny) = (soa.npc_head[r], soa.npc_x[r], soa.npc_y[r]);
        if h == 0 || matches!(h, 54 | 55 | 56 | 67) || soa.msg_opcode[r] == 0 { return None; }
        if !soa.recipes_for_npc(h, nx, ny).iter().take(24).any(|&ri| ri as usize == r) { return None; }
        let valid = soa.need_list[r].iter().all(|nr| match nr.access {
            0 if nr.d_index <= 0 => true,
            0 => (nr.d_index as usize) < boot.items.len() && boot.items[nr.d_index as usize].name[0] != 0 && soa.need_at(nr.d_index).volume <= 1,
            1 if nr.d_index > 0 => {
                let m = &soa.need_meta[nr.d_index as usize];
                let stk_ok = m.grid_item.effects[0].effect != EF_AMOUNT as u8 || m.grid_item.effects[0].value == 1 || matches!(m.grid_item.index, 412 | 413);
                let txt_ok = m.text_num >= 0 && (m.text_num as usize) < hud.mix_msgs.len() && hud.mix_msgs[m.text_num as usize][0] != 0;
                m.no_class_or_pos_filter && m.grid_item.index > 0 && (1..=4).contains(&m.volume) && stk_ok && txt_ok
            }
            _ => false,
        }) && soa.need_list[r].iter().any(|nr| nr.d_index > 0);
        valid.then_some((r, (h, nx, ny)))
    }).expect("find clean real Mixlist.bin recipe");
    let (mut carry, mut cursor) = (vec![Item::empty(); 60], 0_usize);
    for nr in soa.need_list[r_idx] {
        if nr.d_index <= 0 { continue; }
        if nr.access == 0 { carry[cursor].index = nr.d_index as i16; cursor += 1; }
        else if nr.access == 1 {
            let m = &soa.need_meta[nr.d_index as usize];
            for dst in &mut carry[cursor..cursor + m.volume as usize] { *dst = m.grid_item; }
            cursor += m.volume as usize;
        }
    }
    (r_idx, npc_tuple, carry, soa.msg_opcode[r_idx])
}
