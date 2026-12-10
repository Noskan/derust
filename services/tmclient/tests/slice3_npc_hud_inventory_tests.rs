//! Slice 3 functional recovery integration tests verified against real `tmsrv-core` wire decoders:
//! 1. Full WYD NPC click dispatch (`is_trade_mannequin`, Shop `1`, local Cargo `2` + close bug fix,
//!    SkillMaster `3`/`19` + Sephirot `1742`, Quest `4`/`13`/`15`, Challenge `6`, Mix/Combine `head 54..68`).
//! 2. `.rc.bin` duplicate IDs (`65686`/`65687`/`73729`), corrected grid IDs (`trade_op`, `auto_trade`,
//!    `combine_slots`, `trash_slot`, `PNL_SKILL` grids), and Sephira `5295 + sk` icon offset.
//! 3. HUD button dispatch (`+STR/DEX` & mastery `0x0277`, inv/cargo tabs, PK `0x0399`, `InputCoin` OK click,
//!    chat size/light/channel buttons).
//! 4. `SkillMaster` `MsgBox 4`, `SkillBelt` select + `.` delete (`0x0378`), `MSG_UseItem` `(0,0)` & mount feed
//!    `(0,14)` decoded by `MsgUseItemWire::decode`, Shop sell without Ctrl (`MsgBox 890` -> `MsgSellWire`),
//!    and Trash (`67080` -> `MsgBox 740` -> `MsgDeleteItemWire`).
//! 5. `field_input_router.rs` hotkeys (`G`/`P`/`H`/`K`/`N`/`V`/`F1..F4`/Numpad emote) + 5s `/relo` & `/king` timers.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};

use tmclient::{
    ClientLaunchOptions, TmClientEngine,
    clock_input::MouseButtonId,
    entities_render::{ActorId, actors_arena::OPCODE_MOTION},
    hud::{
        GridContainerId,
        chat_modals::{ChatTab, input_coin_button_rects},
        grids_view::{OPCODE_SHOP_LIST, short_skill_to_item_index},
    },
    scenes::{
        CNF_ACCOUNT_LOGIN_WIRE_BYTES, CNF_CHARACTER_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE,
        MSG_CNF_CHARACTER_LOGIN_OPCODE, copy_cstr_fixed, new_wire_pkt,
    },
    widgets::ScreenRect,
};
use tmclient_assets::rc_bin_parser::RcControlKind;
use tmclient_common::{effects::EF_VOLATILE, item_ability::get_item_ability, item_sanc::set_item_amount, types::Item};
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_wire::OPCODE_CREATE_MOB;
use tmclient_ui::{
    panel_coordinator::{
        PNL_CARGO, PNL_HELP, PNL_INVEN, PNL_ITEMMIX4, PNL_PARTY, PNL_SHOP, PNL_SKILL, eval_set_commerce_panel,
    },
    wire_packets::{
        MSG_APPLY_BONUS_OPCODE, MSG_CHALLENGE_OPCODE, MSG_DELETE_ITEM_OPCODE, MSG_DEPOSIT_OPCODE,
        MSG_MESSAGE_WHISPER_OPCODE, MSG_QUEST_OPCODE, MSG_REQ_TRADE_LIST_OPCODE, MSG_SELL_OPCODE,
        MSG_SET_PK_MODE_OPCODE,
    },
};
use tmsrv_core::packets::{
    client_packets::MsgMotionWire, item_shop_wire::MsgSellWire, item_wire::MsgDeleteItemWire,
    trade_wire::MsgReqShopListWire, use_item_wire::MsgUseItemWire,
};

fn locate_assets() -> (PathBuf, Option<PathBuf>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let loc = root.join("build/derust-cliente/Derust");
    let shr = Path::new("/home/noskan/Documentos/derust/build/derust-cliente/Derust");
    let overlay = loc
        .is_dir()
        .then_some(loc)
        .or_else(|| shr.is_dir().then(|| shr.to_path_buf()));
    (root.join("data/global"), overlay)
}

fn pkt_op(pkt: &[u8]) -> u16 {
    PacketHeader::decode(pkt).expect("valid 12B packet header").msg_type
}

fn center_of(r: ScreenRect) -> (i32, i32) {
    ((r.x + r.width * 0.5) as i32, (r.y + r.height * 0.5) as i32)
}

fn boot_field_engine(now_ms: u32) -> TmClientEngine {
    let (base_dir, overlay_dir) = locate_assets();
    let opts = ClientLaunchOptions {
        base_dir,
        overlay_dir,
        headless: false,
        headless_ticks: 1,
        connect_addr: None,
    };
    let mut eng = TmClientEngine::boot(&opts).expect("boot TmClientEngine");
    let mut acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 0, now_ms);
    acc[12..16].copy_from_slice(&[0x11, 0x22, 0x33, 0x44]);
    eng.inject_server_packet(&acc, now_ms);

    let mut ch = new_wire_pkt(
        CNF_CHARACTER_LOGIN_WIRE_BYTES,
        MSG_CNF_CHARACTER_LOGIN_OPCODE,
        101,
        now_ms,
    );
    ch[12..14].copy_from_slice(&2100_i16.to_le_bytes());
    ch[14..16].copy_from_slice(&2100_i16.to_le_bytes());
    ch[16..22].copy_from_slice(b"Tester");
    ch[36] = 3; // Huntress
    ch[40..44].copy_from_slice(&50_000_i32.to_le_bytes()); // Coin
    let sc = 108_usize;
    ch[sc..sc + 2].copy_from_slice(&200_i16.to_le_bytes()); // level
    ch[sc + 13] = 0x24;
    ch[sc + 16..sc + 20].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 20..sc + 24].copy_from_slice(&800_i32.to_le_bytes());
    ch[sc + 24..sc + 28].copy_from_slice(&1_000_i32.to_le_bytes());
    ch[sc + 28..sc + 32].copy_from_slice(&800_i32.to_le_bytes());
    ch[156..158].copy_from_slice(&31_i16.to_le_bytes()); // equip[0]
    ch[796..800].copy_from_slice(&0x0000_0007_u32.to_le_bytes()); // learned_skill[0]
    ch[800..804].copy_from_slice(&0x0000_0003_u32.to_le_bytes()); // learned_skill[1] (Sephira)
    ch[812..816].copy_from_slice(&[72, 73, 255, 255]); // short_skill[0..4]
    ch[1046..1062].fill(255);
    ch[1042..1044].copy_from_slice(&101_i16.to_le_bytes());
    eng.inject_server_packet(&ch, now_ms);
    let _ = eng.scene_bridge.drain_unsent_outbound();
    assert!(eng.scene_bridge.field_scene().is_some());
    eng
}

fn encode_npc_pkt(id: u16, pos: [i16; 2], name: &[u8], head: u16, merchant: u8, now_ms: u32) -> Vec<u8> {
    let mut pkt = new_wire_pkt(232, OPCODE_CREATE_MOB, id, now_ms);
    pkt[12..14].copy_from_slice(&pos[0].to_le_bytes());
    pkt[14..16].copy_from_slice(&pos[1].to_le_bytes());
    pkt[16..18].copy_from_slice(&id.to_le_bytes());
    pkt[18..34].copy_from_slice(&copy_cstr_fixed::<16>(name));
    pkt[34..36].copy_from_slice(&head.to_le_bytes());
    pkt[136..138].copy_from_slice(&200_i16.to_le_bytes()); // level
    pkt[148] = merchant; // Score.Merchant at score+12 (136+12=148)
    pkt[152..156].copy_from_slice(&5_000_i32.to_le_bytes());
    pkt[160..164].copy_from_slice(&5_000_i32.to_le_bytes());
    pkt
}

fn step_field(eng: &mut TmClientEngine, now_ms: u32) -> Vec<Vec<u8>> {
    let (snap, vp) = (eng.input.take_frame_snapshot(), eng.viewport_dimensions());
    let f = eng.scene_bridge.field_scene_mut().unwrap();
    f.step_frame(
        &snap,
        vp,
        &eng.vfs,
        &eng.bootstrap,
        &mut eng.tex_cache,
        None,
        now_ms,
        &mut eng.audio,
    );
    f.take_outbound_packets()
}

#[test]
fn slice3_npc_click_dispatch_covers_shop_cargo_skillmaster_quest_challenge_mannequin_and_mix() {
    let mut now_ms = 10_000_u32;
    let mut eng = boot_field_engine(now_ms);
    let _ = step_field(&mut eng, now_ms);

    // 1. Regression check for `eval_set_commerce_panel` PNL_CARGO close bug:
    //    closing Cargo MUST NOT open `PNL_SKILL | PNL_SHOP`!
    let cargo_on = eval_set_commerce_panel(0, 0xFFFF_FFFF, PNL_CARGO, true, false);
    assert_ne!(cargo_on.visible_mask & PNL_CARGO, 0);
    let cargo_off = eval_set_commerce_panel(cargo_on.visible_mask, 0xFFFF_FFFF, PNL_CARGO, false, false);
    assert_eq!(cargo_off.visible_mask & PNL_CARGO, 0);
    assert_eq!(
        cargo_off.visible_mask & (PNL_SKILL | PNL_SHOP),
        0,
        "closing Cargo must NOT open PNL_SKILL or PNL_SHOP"
    );

    // Spawn representative NPCs across all merchant categories:
    eng.inject_server_packet(&encode_npc_pkt(1101, [2102, 2100], b"AkiShop", 200, 1, now_ms), now_ms);
    eng.inject_server_packet(&encode_npc_pkt(1102, [2103, 2100], b"CargoNpc", 201, 2, now_ms), now_ms);
    eng.inject_server_packet(
        &encode_npc_pkt(1103, [2104, 2100], b"SkillMaster", 202, 19, now_ms),
        now_ms,
    );
    eng.inject_server_packet(&encode_npc_pkt(1104, [2105, 2100], b"QuestNpc", 203, 4, now_ms), now_ms);
    eng.inject_server_packet(&encode_npc_pkt(1105, [2106, 2100], b"Guard13", 204, 13, now_ms), now_ms);
    eng.inject_server_packet(&encode_npc_pkt(1106, [2107, 2100], b"DuelNpc", 205, 6, now_ms), now_ms);
    eng.inject_server_packet(&encode_npc_pkt(1107, [2108, 2100], b"TinyNpc", 68, 0, now_ms), now_ms);
    // Player AutoTrade mannequin (ID < 1000 with trade_desc set)
    eng.inject_server_packet(&encode_npc_pkt(205, [2101, 2101], b"Seller", 21, 0, now_ms), now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let a = f.actors.get_mut(ActorId(205)).unwrap();
        a.is_trade_mannequin = true;
        a.trade_desc[..4].copy_from_slice(b"Shop");
    }

    // AutoTrade mannequin -> 0x0398 (MSG_ReqTradeList, 16B)
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(205), &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        assert!(
            pkts.iter()
                .any(|p| p.len() == 16 && pkt_op(p) == MSG_REQ_TRADE_LIST_OPCODE),
            "AutoTrade mannequin click must emit 16B 0x0398 MSG_ReqTradeList"
        );
    }

    // Shop NPC (merchant = 1) -> 0x027B decoded by tmsrv-core::MsgReqShopListWire
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1101), &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        let p = pkts
            .iter()
            .find(|p| pkt_op(p) == 0x027B)
            .expect("Shop NPC must emit 0x027B MSG_REQShopList");
        let dec = MsgReqShopListWire::decode(p).expect("tmsrv-core must decode MSG_REQShopList");
        assert_eq!(dec.target_id, 1101);
    }

    // Cargo NPC (merchant = 2) -> opens PNL_CARGO locally, stores cargo_id, emits NO 0x027B!
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1102), &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        assert!(pkts.is_empty(), "Cargo NPC must NOT send 0x027B");
        assert!(f.ui.hud.panels.is_visible(PNL_CARGO));
        assert_eq!(f.ui.hud.panels.cargo_id, 1102);
        // Close Cargo via ESC -> PNL_SKILL and PNL_SHOP remain closed!
        let _ =
            f.ui.hud
                .panels
                .set_commerce_panel(PNL_CARGO, false, &mut f.ui.hud.outbound_packets);
        assert!(!f.ui.hud.panels.is_visible(PNL_CARGO));
        assert!(!f.ui.hud.panels.is_visible(PNL_SKILL | PNL_SHOP));
    }

    // SkillMaster (merchant = 19, 19 & 0xF == 3) -> emits 0x027B & sets skill_master_id
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1103), &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        assert_eq!(f.ui.hud.panels.skill_master_id, 1103);
        assert!(pkts.iter().any(|p| pkt_op(p) == 0x027B));
    }

    // Quest NPC (merchant = 4) -> emits 20B 0x028B (MSG_Quest)
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1104), &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        let q = pkts
            .iter()
            .find(|p| p.len() == 20 && pkt_op(p) == MSG_QUEST_OPCODE)
            .expect("Quest NPC (merchant=4) must emit 20B 0x028B MSG_Quest");
        assert_eq!(i32::from_le_bytes(q[12..16].try_into().unwrap()), 1104);
    }

    // Quest NPC (merchant = 13) -> opens MsgBox 13, confirming emits 0x028B
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1105), &eng.bootstrap, now_ms));
        assert!(f.ui.hud.chat.msgbox.visible && f.ui.hud.chat.msgbox.message_code == 13);
        f.ui.hud.confirm_active_msgbox(&eng.bootstrap, now_ms);
        let pkts = f.ui.take_outbound_packets();
        assert!(pkts.iter().any(|p| p.len() == 20 && pkt_op(p) == MSG_QUEST_OPCODE));
    }

    // Challenge NPC (merchant = 6) -> emits 16B 0x028E (MSG_Challange)
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1106), &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        assert!(
            pkts.iter().any(|p| p.len() == 16 && pkt_op(p) == MSG_CHALLENGE_OPCODE),
            "Challenge NPC (merchant=6) must emit 16B 0x028E MSG_Challange"
        );
    }

    // Tiny Combine NPC (head = 68) -> opens PNL_ITEMMIX4 locally
    now_ms += 2_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(f.dispatch_npc_click(ActorId(1107), &eng.bootstrap, now_ms));
        assert!(f.ui.hud.panels.is_visible(PNL_ITEMMIX4));
    }
}

#[test]
fn slice3_rc_duplicate_ids_grids_and_sephira_skill_icon_offsets() {
    let now_ms = 12_000_u32;
    let eng = boot_field_engine(now_ms);
    let f = eng.scene_bridge.field_scene().unwrap();

    // 1. Sephira short-skill icon index formula (`5295 + sk` for `105..248`, `5000 + sk` for `0..105`).
    assert_eq!(short_skill_to_item_index(0), Some(5000));
    assert_eq!(short_skill_to_item_index(104), Some(5104));
    assert_eq!(short_skill_to_item_index(105), Some(5400));
    assert_eq!(short_skill_to_item_index(110), Some(5405));
    assert_eq!(short_skill_to_item_index(255), None);

    // 2. Corrected `.rc.bin` grid control IDs across TradeOp, AutoTrade, Combine, Trash, and PNL_SKILL.
    assert_eq!(f.ui.grids.trade_op[0].control_id, 8192);
    assert_eq!(f.ui.grids.trade_op[14].control_id, 8206);
    assert_eq!(f.ui.grids.auto_trade[0].control_id, 653);
    assert_eq!(f.ui.grids.auto_trade[9].control_id, 662);
    assert_eq!(f.ui.grids.combine_slots[0].control_id, 65861);
    assert_eq!(f.ui.grids.trash_slot.control_id, 67080);
    assert_eq!(f.ui.grids.skill_mortal[0].control_id, 65574);
    assert_eq!(f.ui.grids.skill_sephira[0].control_id, 94208);
    assert_eq!(f.ui.grids.skill_panel_belt.control_id, 65598);

    // 3. When real `FieldScene2.bin` is loaded, verify `find_idx_by_kind` disambiguates `65686` & `65687`.
    if f.ui.hud.bars.loaded_rc_bin {
        let w = &f.ui.hud.bars.widgets;
        let btn_65686 = w.find_idx_by_kind(65_686, RcControlKind::Button);
        let pnl_65686 = w.find_idx_by_kind(65_686, RcControlKind::Panel);
        assert!(btn_65686.is_some() && pnl_65686.is_some() && btn_65686 != pnl_65686);
        let btn_65687 = w.find_idx_by_kind(65_687, RcControlKind::Button);
        let txt_65687 = w.find_idx_by_kind(65_687, RcControlKind::Text);
        assert!(btn_65687.is_some() && txt_65687.is_some() && btn_65687 != txt_65687);
        assert!(
            f.ui.grids.rc_rects.contains_key(&8192),
            "TradeOp grid 8192 must resolve from FieldScene2.bin"
        );
        assert!(
            f.ui.grids.rc_rects.contains_key(&67080),
            "Trash grid 67080 must resolve from FieldScene2.bin"
        );
        assert!(
            f.ui.grids.rc_rects.contains_key(&65574),
            "Skill grid 65574 must resolve from FieldScene2.bin"
        );
    }
}

#[test]
fn slice3_hud_buttons_stats_masteries_pk_cargo_pages_and_input_coin() {
    let mut now_ms = 14_000_u32;
    let mut eng = boot_field_engine(now_ms);
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        f.ui.hud.bars.mob_state.score_bonus = 10;
        f.ui.hud.bars.mob_state.special_bonus = 5;
        // Click `+STR` (65716), `+DEX` (65722), and Mastery 1 (65754) -> 3x 20B 0x0277 MSG_ApplyBonus.
        assert!(f.ui.hud.handle_button_click(65_716, &eng.bootstrap, now_ms));
        assert!(f.ui.hud.handle_button_click(65_722, &eng.bootstrap, now_ms));
        assert!(f.ui.hud.handle_button_click(65_754, &eng.bootstrap, now_ms));
        let pkts = f.ui.take_outbound_packets();
        let bonuses: Vec<(i16, i16)> = pkts
            .iter()
            .filter(|p| p.len() == 20 && pkt_op(p) == MSG_APPLY_BONUS_OPCODE)
            .map(|p| (i16::from_le_bytes([p[12], p[13]]), i16::from_le_bytes([p[14], p[15]])))
            .collect();
        assert_eq!(bonuses, vec![(0, 0), (0, 2), (1, 0)]);

        // Click PK button (65786) -> emits 16B 0x0399 MSG_SetPKMode and flips pk_enabled.
        assert!(f.ui.hud.handle_button_click(65_786, &eng.bootstrap, now_ms));
        assert!(f.ui.hud.pk_enabled);
        let pk_pkts = f.ui.take_outbound_packets();
        assert!(
            pk_pkts
                .iter()
                .any(|p| p.len() == 16 && pkt_op(p) == MSG_SET_PK_MODE_OPCODE)
        );

        // Cargo page buttons (67332..=67334) and chat channel/size/light buttons.
        assert!(f.ui.hud.handle_button_click(67_334, &eng.bootstrap, now_ms));
        assert_eq!(f.ui.hud.panels.cargo_page, 2);
        let prev_bg = f.ui.hud.chat.backdrop_color_argb;
        assert!(f.ui.hud.handle_button_click(65_687, &eng.bootstrap, now_ms));
        assert_ne!(f.ui.hud.chat.backdrop_color_argb, prev_bg);
        assert!(f.ui.hud.handle_button_click(90_131, &eng.bootstrap, now_ms));
        assert!(f.ui.hud.chat.typing_active);
        f.ui.hud.chat.typing_active = false;
        assert!(f.ui.hud.handle_button_click(65_678, &eng.bootstrap, now_ms));
        assert_eq!(f.ui.hud.chat.active_tab, ChatTab::Party);

        // Open Cargo + click Gold button (65563) -> opens InputCoin -> type 500 -> click OK button -> 0x0388 Deposit.
        let _ =
            f.ui.hud
                .panels
                .set_commerce_panel(PNL_CARGO, true, &mut f.ui.hud.outbound_packets);
        assert!(f.ui.hud.handle_button_click(65_563, &eng.bootstrap, now_ms));
        assert!(f.ui.hud.chat.input_coin.visible);
        f.ui.hud.chat.input_coin.edit_cp1252 = b"500".to_vec();
    }
    let vp = eng.viewport_dimensions();
    let (ok_r, _) = input_coin_button_rects(vp);
    let (ox, oy) = center_of(ok_r);
    eng.input.on_cursor_moved(ox, oy);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 16;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    now_ms += 16;
    let out = step_field(&mut eng, now_ms);
    let dep = out
        .iter()
        .find(|p| p.len() == 16 && pkt_op(p) == MSG_DEPOSIT_OPCODE)
        .expect("clicking InputCoin OK must emit 16B 0x0388 MSG_Deposit");
    assert_eq!(i32::from_le_bytes(dep[12..16].try_into().unwrap()), 500);
}

#[test]
fn slice3_skillmaster_msgbox4_skillbelt_select_dot_delete_and_use_item_wire() {
    let mut now_ms = 16_000_u32;
    let mut eng = boot_field_engine(now_ms);
    let _ = step_field(&mut eng, now_ms);

    // Find a real HP potion (EF_VOLATILE == 1) and mount feed (EF_VOLATILE == 15) from ItemList.bin.
    let hp_pot_idx = eng
        .bootstrap
        .items
        .iter()
        .enumerate()
        .find(|(i, e)| {
            *i > 0
                && e.name[0] != 0
                && get_item_ability(
                    &eng.bootstrap.items,
                    &Item {
                        index: *i as i16,
                        ..Item::empty()
                    },
                    EF_VOLATILE,
                ) == 1
        })
        .map_or(400_i16, |(i, _)| i as i16);
    let feed_idx = eng
        .bootstrap
        .items
        .iter()
        .enumerate()
        .find(|(i, e)| {
            *i > 0
                && e.name[0] != 0
                && get_item_ability(
                    &eng.bootstrap.items,
                    &Item {
                        index: *i as i16,
                        ..Item::empty()
                    },
                    EF_VOLATILE,
                ) == 15
        })
        .map_or(2361_i16, |(i, _)| i as i16);

    // 1. SkillMaster 0x017C (shop_type=3): click cell -> MsgBox 4 -> Enter -> 20B 0x0277 (type=2, detail=5072, npc=1103).
    let mut sm_pkt = new_wire_pkt(236, OPCODE_SHOP_LIST, 1103, now_ms);
    sm_pkt[12..16].copy_from_slice(&3_i32.to_le_bytes()); // shop_type = 3 (SkillMaster)
    let sk_it = Item {
        index: 5072,
        ..Item::empty()
    };
    sm_pkt[16..24].copy_from_slice(&sk_it.to_le_bytes());
    eng.inject_server_packet(&sm_pkt, now_ms);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    let sm_rect = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::SkillMaster);
    let (smx, smy) = (
        (sm_rect.x + sm_rect.width / 8.0) as i32,
        (sm_rect.y + sm_rect.height / 16.0) as i32,
    );
    eng.input.on_cursor_moved(smx, smy);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(f.ui.hud.chat.msgbox.visible && f.ui.hud.chat.msgbox.message_code == 4);
        assert_eq!(f.ui.hud.chat.msgbox.arg >> 16, 5072);
        assert_eq!(f.ui.hud.chat.msgbox.arg & 0xFFFF, 1103);
    }
    eng.input.on_key_down(0x0D);
    now_ms += 32;
    let out_learn = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x0D);
    let bonus = out_learn
        .iter()
        .find(|p| p.len() == 20 && pkt_op(p) == MSG_APPLY_BONUS_OPCODE)
        .expect("confirming SkillMaster MsgBox 4 must emit 20B 0x0277 MSG_ApplyBonus");
    assert_eq!(i16::from_le_bytes([bonus[12], bonus[13]]), 2);
    assert_eq!(i16::from_le_bytes([bonus[14], bonus[15]]), 5072);
    assert_eq!(u16::from_le_bytes([bonus[16], bonus[17]]), 1103);

    // 2. SkillBelt click selects slot 1 (no drag), then '.' deletes slot 1 via 0x0378!
    let belt_rect = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::SkillBelt(0));
    let (bx, by) = (
        (belt_rect.x + belt_rect.width * 0.15) as i32,
        (belt_rect.y + belt_rect.height * 0.5) as i32,
    );
    eng.input.on_cursor_moved(bx, by);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(
            f.ui.drag_trade.dragged.is_none(),
            "SkillBelt click must select, not drag"
        );
        assert_eq!(f.ui.hud.bars.select_short_skill, 1);
    }
    eng.input.on_key_down(0xBE); // '.'
    now_ms += 32;
    let out_del_sk = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0xBE);
    assert!(
        out_del_sk.iter().any(|p| pkt_op(p) == 0x0378),
        "'.' must emit 0x0378 MSG_SetShortSkill"
    );
    assert_eq!(eng.scene_bridge.field_scene().unwrap().ui.hud.bars.short_skills[1], -1);

    // 3. MSG_UseItem wire parity: right-click HP potion -> (dest_type=0, dest_pos=0);
    //    press 'V' (FeedMount) -> (dest_type=0, dest_pos=14), decoded by tmsrv-core::MsgUseItemWire!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.panels.toggle_inventory(&mut f.ui.hud.outbound_packets);
        let mh = f.ui.tooltips.help.mix_help();
        let mut pot = Item {
            index: hp_pot_idx,
            ..Item::empty()
        };
        set_item_amount(&mut pot, 5);
        let mut feed = Item {
            index: feed_idx,
            ..Item::empty()
        };
        set_item_amount(&mut feed, 5);
        f.ui.hud.bars.mob_state.mob.carry[0] = pot;
        f.ui.hud.bars.mob_state.mob.carry[1] = feed;
        assert!(
            f.ui.grids
                .place_resolved_item(GridContainerId::CarryPage(0), pot, (0, 0), &eng.bootstrap.items, mh)
        );
        assert!(
            f.ui.grids
                .place_resolved_item(GridContainerId::CarryPage(0), feed, (1, 0), &eng.bootstrap.items, mh)
        );
        f.ui.sync_panels_and_belt(&eng.bootstrap, true);
    }
    now_ms += 300;
    let _ = step_field(&mut eng, now_ms);
    let carry_r = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::CarryPage(0));
    let (cx0, cy0) = (
        (carry_r.x + carry_r.width * 0.10) as i32,
        (carry_r.y + carry_r.height * 0.15) as i32,
    );
    eng.input.on_cursor_moved(cx0, cy0);
    eng.input.on_mouse_button(MouseButtonId::Right, true);
    now_ms += 300;
    let out_pot = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Right, false);
    let pot_pkt = out_pot
        .iter()
        .find(|p| p.len() == 36 && pkt_op(p) == 0x0373)
        .expect("right-clicking HP potion must emit 36B 0x0373 MSG_UseItem");
    let dec_pot = MsgUseItemWire::decode(pot_pkt).expect("tmsrv-core must decode MSG_UseItem");
    assert_eq!(
        (dec_pot.sour_type, dec_pot.sour_pos, dec_pot.dest_type, dec_pot.dest_pos),
        (1, 0, 0, 0)
    );

    eng.input.on_key_down(u32::from(b'V'));
    now_ms += 300;
    let out_feed = step_field(&mut eng, now_ms);
    eng.input.on_key_up(u32::from(b'V'));
    let feed_pkt = out_feed
        .iter()
        .find(|p| p.len() == 36 && pkt_op(p) == 0x0373)
        .expect("'V' feed mount must emit 36B 0x0373 MSG_UseItem");
    let dec_feed = MsgUseItemWire::decode(feed_pkt).expect("tmsrv-core must decode mount feed MSG_UseItem");
    assert_eq!(
        (
            dec_feed.sour_type,
            dec_feed.sour_pos,
            dec_feed.dest_type,
            dec_feed.dest_pos
        ),
        (1, 1, 0, 14)
    );

    // 4. Shop sell WITHOUT Ctrl -> MsgBox 890 -> Enter -> 20B 0x037A decoded by MsgSellWire.
    let mut shop_pkt = new_wire_pkt(236, OPCODE_SHOP_LIST, 1101, now_ms);
    shop_pkt[12..16].copy_from_slice(&1_i32.to_le_bytes());
    eng.inject_server_packet(&shop_pkt, now_ms);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    // Begin drag on Carry slot (0,0), drop on Shop WITHOUT Ctrl!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.ui.drag_trade
                .begin_drag(&f.ui.grids, GridContainerId::CarryPage(0), (0, 0))
        );
    }
    let shop_r = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::Shop);
    let (sx, sy) = center_of(shop_r);
    eng.input.on_cursor_moved(sx, sy);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    assert_eq!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.chat.msgbox.message_code,
        890
    );
    eng.input.on_key_down(0x0D);
    now_ms += 32;
    let out_sell = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x0D);
    let sell_p = out_sell
        .iter()
        .find(|p| p.len() == 20 && pkt_op(p) == MSG_SELL_OPCODE)
        .expect("confirming MsgBox 890 must emit 20B 0x037A MSG_Sell");
    let dec_sell = MsgSellWire::decode(sell_p).expect("tmsrv-core must decode MSG_Sell");
    assert_eq!((dec_sell.target_id, dec_sell.my_type, dec_sell.my_pos), (1101, 1, 0));

    // 5. Trash drop (67080) -> MsgBox 740 -> Enter -> 20B 0x02E4 decoded by MsgDeleteItemWire!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        assert!(
            f.ui.drag_trade
                .begin_drag(&f.ui.grids, GridContainerId::CarryPage(0), (1, 0))
        );
    }
    let trash_r = eng
        .scene_bridge
        .field_scene()
        .unwrap()
        .ui
        .grids
        .container_rect(GridContainerId::Trash);
    let (tx, ty) = center_of(trash_r);
    eng.input.on_cursor_moved(tx, ty);
    eng.input.on_mouse_button(MouseButtonId::Left, true);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_mouse_button(MouseButtonId::Left, false);
    assert_eq!(
        eng.scene_bridge.field_scene().unwrap().ui.hud.chat.msgbox.message_code,
        740
    );
    eng.input.on_key_down(0x0D);
    now_ms += 32;
    let out_del = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x0D);
    let del_p = out_del
        .iter()
        .find(|p| p.len() == 20 && pkt_op(p) == MSG_DELETE_ITEM_OPCODE)
        .expect("confirming MsgBox 740 must emit 20B 0x02E4 MSG_DeleteItem");
    let dec_del = MsgDeleteItemWire::decode(del_p).expect("tmsrv-core must decode MSG_DeleteItem");
    assert_eq!((dec_del.slot, dec_del.item_index), (1, i32::from(feed_idx)));
}

#[test]
fn slice3_field_input_router_hotkeys_and_delayed_relo_king_timers() {
    let mut now_ms = 20_000_u32;
    let mut eng = boot_field_engine(now_ms);
    let _ = step_field(&mut eng, now_ms);

    // 1. Hotkeys from `field_input_router.rs`: G (Inventory), P (Party), H (Help), K (PK), N (Names), F1..F4 (Inv tabs), Numpad 1 (Emote).
    for vk in *b"GPHKN" {
        eng.input.on_key_down(u32::from(vk));
        now_ms += 32;
        let _ = step_field(&mut eng, now_ms);
        eng.input.on_key_up(u32::from(vk));
    }
    {
        let f = eng.scene_bridge.field_scene().unwrap();
        assert!(f.ui.hud.panels.is_visible(PNL_INVEN), "G must toggle Inventory");
        assert!(f.ui.hud.panels.is_visible(PNL_PARTY), "P must toggle Party");
        assert!(f.ui.hud.panels.is_visible(PNL_HELP), "H must toggle Help");
        assert!(f.pk_enabled && f.ui.hud.pk_enabled, "K must toggle PK");
        assert!(!f.ui.hud.name_labels_visible, "N must toggle name labels");
    }

    // With Inventory open, F2 (0x71) switches to Inventory page 1.
    eng.input.on_key_down(0x71);
    now_ms += 32;
    let _ = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x71);
    assert_eq!(eng.scene_bridge.field_scene().unwrap().ui.hud.panels.inv_page, 1);

    // Numpad 1 (0x61) emits 20B 0x036A MSG_Motion decoded by tmsrv-core::MsgMotionWire!
    eng.input.on_key_down(0x61);
    now_ms += 600;
    let out_emote = step_field(&mut eng, now_ms);
    eng.input.on_key_up(0x61);
    let mot = out_emote
        .iter()
        .find(|p| p.len() == 20 && pkt_op(p) == OPCODE_MOTION)
        .expect("Numpad 1 must emit 20B 0x036A MSG_Motion");
    let dec_mot = MsgMotionWire::decode(mot).expect("tmsrv-core must decode MSG_Motion");
    assert_eq!(dec_mot.motion, 21);

    // 2. Delayed 5-second `/relo Ally` and `/king` timers: NO immediate packet, emits 160B 0x0334 after 5s!
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.submit_chat_line(b"/relo Ally", &eng.bootstrap, now_ms);
        assert!(
            f.ui.take_outbound_packets().is_empty(),
            "/relo must wait 5 seconds before sending"
        );
    }
    now_ms += 5_200;
    let out_relo = step_field(&mut eng, now_ms);
    let relo_pkt = out_relo
        .iter()
        .find(|p| p.len() == 160 && pkt_op(p) == MSG_MESSAGE_WHISPER_OPCODE)
        .expect("/relo must emit 160B 0x0334 after 5s");
    assert!(relo_pkt[12..16] == *b"relo");
    assert!(relo_pkt[28..32] == *b"Ally");

    now_ms += 5_000;
    {
        let f = eng.scene_bridge.field_scene_mut().unwrap();
        let _ = f.ui.hud.submit_chat_line(b"/king", &eng.bootstrap, now_ms);
        assert!(
            f.ui.take_outbound_packets().is_empty(),
            "/king must wait 5 seconds before sending"
        );
    }
    now_ms += 5_200;
    let out_king = step_field(&mut eng, now_ms);
    let king_pkt = out_king
        .iter()
        .find(|p| p.len() == 160 && pkt_op(p) == MSG_MESSAGE_WHISPER_OPCODE)
        .expect("/king must emit 160B 0x0334 after 5s");
    assert!(king_pkt[12..16] == *b"king");
}
