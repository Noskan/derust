//! Deterministic end-to-end 2D `.rc.bin` widget arena & Login -> Select-Server ->
//! Select-Character -> EnterField integration tests (**Wave 16 Part B**).

#![forbid(unsafe_code)]

use std::fs;
use std::path::{Path, PathBuf};

use tmclient::scenes::{select_char::*, select_server::*, *};
use tmclient::widgets::*;
use tmclient_assets::tex_set_atlas::UiTextureAtlas;
use tmclient_common::app_config::{MAX_ACTIVE_GROUPS, parse_sn_bin};
use tmclient_common::checksum::get_sum;
use tmclient_net::header::PacketHeader;

const FALLBACK_ATLAS_TXT: &str = "\
[BtnCommon]\nSetIndex: 37\nItemCount: 5\n\
1,0,0,72,24,0,0\n1,0,24,72,24,0,0\n1,0,48,72,24,0,0\n1,0,72,72,24,0,0\n1,0,96,72,24,0,0\n\
[KingdomFlag]\nSetIndex: 65\nItemCount: 1\n2,0,0,40,64,0,0\n\
[CastleCrown]\nSetIndex: 151\nItemCount: 1\n3,16,16,16,16,0,0\n\
[SelServerBg]\nSetIndex: 467\nItemCount: 1\n4,0,0,296,260,0,0\n\
[LoginBoxBg]\nSetIndex: 499\nItemCount: 1\n5,0,0,256,172,0,0\n";

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace repo root")
        .to_path_buf()
}

fn load_atlas_and_strdef() -> (UiTextureAtlas, StrDefTable) {
    let root = repo_root();
    let strdef_bytes = fs::read(root.join("data/global/Lang/PT/strdef.bin")).expect("read real Lang/PT/strdef.bin");
    let strdef = StrDefTable::from_strdef_bytes(&strdef_bytes).expect("decode real strdef.bin");
    let candidates = [
        root.join("data/global/UI/UITextureSetList.txt"),
        root.join("build/derust-cliente/Derust/UI/UITextureSetList.txt"),
    ];
    let txt = candidates
        .iter()
        .find_map(|p| fs::read_to_string(p).ok())
        .unwrap_or_else(|| FALLBACK_ATLAS_TXT.to_owned());
    (UiTextureAtlas::parse_text(&txt), strdef)
}

fn center_of(arena: &WidgetArena, id: i32) -> (f32, f32) {
    let r = arena.screen_rect_by_id(id).expect("control rect");
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn click_srv(scene: &mut SelectServerScene, id: i32, ms: u32, strdef: &StrDefTable) {
    let (x, y) = center_of(&scene.widgets, id);
    scene.on_mouse_click(x, y, ms, strdef);
}

fn click_chr(scene: &mut SelectCharScene, id: i32, ms: u32, strdef: &StrDefTable) {
    let (x, y) = center_of(&scene.widgets, id);
    scene.on_mouse_click(x, y, ms, strdef);
}

fn pkt_op(pkt: &[u8]) -> u16 {
    PacketHeader::decode(pkt).expect("valid header").msg_type
}

fn pkt_i32(pkt: &[u8], off: usize) -> i32 {
    i32::from_le_bytes(pkt[off..off + 4].try_into().expect("i32 slice"))
}

fn has_label(draws: &[UiDrawPrimitive], expected: &[u8]) -> bool {
    draws
        .iter()
        .any(|d| matches!(d, UiDrawPrimitive::TextLabel { text_cp1252, .. } if text_cp1252 == expected))
}

fn write_selchar_slot(sel: &mut [u8], slot: usize, name: &[u8], [lvl, face, helm, cape]: [i16; 4], coin: i32) {
    assert!(sel.len() >= SELCHAR_WIRE_BYTES);
    sel[16 + slot * 16..16 + (slot + 1) * 16].copy_from_slice(&copy_cstr_fixed::<16>(name));
    sel[80 + slot * 48..82 + slot * 48].copy_from_slice(&lvl.to_le_bytes());
    let eq = 272 + slot * 16 * 8;
    sel[eq..eq + 2].copy_from_slice(&face.to_le_bytes());
    sel[eq + 8..eq + 10].copy_from_slice(&helm.to_le_bytes());
    sel[eq + 15 * 8..eq + 15 * 8 + 2].copy_from_slice(&cape.to_le_bytes());
    sel[792 + slot * 4..796 + slot * 4].copy_from_slice(&coin.to_le_bytes());
}

#[test]
fn end_to_end_login_select_server_keypad_create_and_enter_field_flow() {
    let (atlas, strdef) = load_atlas_and_strdef();
    assert_eq!(strdef.get_bytes(3), b"ID muito curto.");
    assert_eq!(strdef.get_bytes(124), b"Huntress");

    // Verify 256,004-byte XOR+checksum UI/strdef.bin format & corrupt checksum rejection.
    let mut xor_strdef = vec![0x5A_u8; 256_000];
    for (dst, &b) in xor_strdef[3 * 128..].iter_mut().zip(b"ShortID\0") {
        *dst = b ^ 0x5A;
    }
    let csum = get_sum(&xor_strdef);
    xor_strdef.extend_from_slice(&csum.to_le_bytes());
    assert_eq!(
        StrDefTable::from_strdef_bytes(&xor_strdef).unwrap().get_bytes(3),
        b"ShortID"
    );
    xor_strdef[256_000] ^= 0xFF;
    assert!(StrDefTable::from_strdef_bytes(&xor_strdef).is_none());

    // 1. Build SelectServerScene via binary .rc.bin roundtrip + sn.bin + serv00.htm.
    let srv_rc = encode_rc_bin_records(&default_select_server_rc_records());
    let srv_arena = WidgetArena::from_rc_bin(&srv_rc, None).expect("parse server .rc.bin");
    let mut sn_raw = [0_u8; 322];
    sn_raw[0] = 3;
    sn_raw[32..37].copy_from_slice(b"DERST");
    let mut has_ip = [[false; 10]; MAX_ACTIVE_GROUPS];
    has_ip[0][..3].fill(true);

    let mut srv = SelectServerScene::new(srv_arena, parse_sn_bin(&sn_raw), has_ip, 8);
    srv.apply_serv_htm(0, b"180 650 -1 -1 -1 -1 -1 -1 -1 -1 1 8\n", 1);
    assert_eq!(srv.active_channels.len(), 3);
    let ch1 = &srv.active_channels[1];
    assert!(ch1.label[..ch1.label_len].windows(4).any(|w| w == b"FULL"));
    assert_eq!(ch1.color_argb, 0xFFFF_4444);

    // Emit server-select draw primitives and verify castle crown SpriteQuad (set 151) is emitted.
    let mut draws = Vec::new();
    srv.emit_draw_primitives(&atlas, &mut draws);
    let crown_tex = atlas.get_set(CROWN_BADGE_TEX_SET as usize).expect("crown set")[0].texture_index;
    assert!(
        draws
            .iter()
            .any(|d| matches!(d, UiDrawPrimitive::SpriteQuad { texture_index, .. } if *texture_index == crown_tex))
    );

    // Clicking FULL channel (row 1) + OK must reject; clicking online channel 1 (row 0) + OK opens Login panel.
    let ch_rect = srv.widgets.screen_rect_by_id(LIST_SERVER_CHANNELS).unwrap();
    srv.on_mouse_click(ch_rect.x + 20.0, ch_rect.y + 24.0, 500, &strdef);
    click_srv(&mut srv, BTN_SERVER_SEL_OK, 600, &strdef);
    assert!(srv.widgets.get(PANEL_SERVER_SELECT).unwrap().visible);
    assert!(!srv.widgets.get(PANEL_LOGIN_BOX).unwrap().visible);

    srv.on_mouse_click(ch_rect.x + 20.0, ch_rect.y + 6.0, 700, &strdef);
    click_srv(&mut srv, BTN_SERVER_SEL_OK, 800, &strdef);
    assert_eq!(srv.confirmed_channel_1based, Some(1));
    assert!(srv.widgets.get(PANEL_LOGIN_BOX).unwrap().visible);
    assert_eq!(srv.widgets.focused_id(), Some(EDIT_LOGIN_ID));

    // Type ID with Backspace, press Tab to focus Password, type 6-char password, verify Tab wrap.
    for &b in b"noskanX\x08" {
        srv.on_char_cp1252(b, 900, &strdef);
    }
    srv.on_char_cp1252(b'\t', 910, &strdef);
    assert_eq!(srv.widgets.focused_id(), Some(EDIT_LOGIN_PW));
    for &b in b"secret" {
        srv.on_char_cp1252(b, 920, &strdef);
    }
    srv.on_char_cp1252(b'\t', 930, &strdef);
    assert_eq!(srv.widgets.focused_id(), Some(EDIT_LOGIN_ID));
    srv.on_char_cp1252(b'\t', 940, &strdef);
    assert_eq!(srv.widgets.focused_id(), Some(EDIT_LOGIN_PW));

    // Verify password renders strictly as "******" and never leaks raw password bytes.
    draws.clear();
    srv.emit_draw_primitives(&atlas, &mut draws);
    assert!(has_label(&draws, b"noskan"));
    assert!(has_label(&draws, b"******"));
    assert!(!has_label(&draws, b"secret"));

    // Click Login OK (plus duplicate click inside cooldown) -> inspect single 120-byte MSG_AccountLogin.
    click_srv(&mut srv, BTN_LOGIN_OK, 2_000, &strdef);
    click_srv(&mut srv, BTN_LOGIN_OK, 2_400, &strdef);
    let pkts = srv.take_outbound_packets();
    assert_eq!(pkts.len(), 1);
    assert_eq!(pkts[0].len(), MSG_ACCOUNT_LOGIN_WIRE_BYTES);
    assert_eq!(pkt_op(&pkts[0]), MSG_ACCOUNT_LOGIN_OPCODE);
    assert_eq!(trim_nul_bytes(&pkts[0][12..28]), b"secret");
    assert_eq!(trim_nul_bytes(&pkts[0][28..44]), b"noskan");
    assert_eq!(pkt_i32(&pkts[0], 96), DEFAULT_CLIENT_VERSION);
    assert_eq!(pkt_i32(&pkts[0], 100), 1);

    // 2. Feed synthetic MSG_CNFAccountLogin -> transition to SelectCharScene.
    let mut cnf_login = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 1, 2_500);
    cnf_login[12..28].copy_from_slice(&copy_cstr_fixed::<16>(b"SEC_KEY_7662_OK"));
    cnf_login[1900..1916].copy_from_slice(&copy_cstr_fixed::<16>(b"noskan"));
    assert_eq!(srv.on_packet(&cnf_login, &strdef), ScenePhase::SelectChar);
    let handoff = srv.take_login_handoff().expect("account login payload");

    let chr_rc = encode_rc_bin_records(&default_select_char_rc_records());
    let mut chr = SelectCharScene::new(WidgetArena::from_rc_bin(&chr_rc, None).unwrap(), handoff);
    assert!(!chr.is_unlocked());

    // Enter 4-digit numeric token via virtual keypad clicks -> MSG_NumericToken -> server ack.
    let pin: Vec<u8> = (0..4).map(|i| b'0' + (chr.keypad.keybuf[i] % 10)).collect();
    for off in 0..4_i32 {
        click_chr(
            &mut chr,
            BTN_KEYPAD_DIGIT_BASE + off,
            2_600 + (off as u32) * 10,
            &strdef,
        );
    }
    click_chr(&mut chr, BTN_KEYPAD_CONFIRM, 2_700, &strdef);
    let kp_pkts = chr.take_outbound_packets();
    assert_eq!(kp_pkts.len(), 1);
    assert_eq!(pkt_op(&kp_pkts[0]), MSG_NUMERIC_TOKEN_OPCODE);
    assert_eq!(trim_nul_bytes(&kp_pkts[0][12..28]), pin.as_slice());
    assert_eq!(pkt_i32(&kp_pkts[0], 28), 0);

    let token_ack = new_wire_pkt(32, MSG_NUMERIC_TOKEN_OPCODE, 1, 2_750);
    assert_eq!(chr.on_packet(&token_ack, &strdef), ScenePhase::SelectChar);
    assert!(chr.is_unlocked() && !chr.widgets.get(PANEL_NUMERIC_KEYPAD).unwrap().visible);

    // Open Create Character modal, choose Huntress (class 3), type "Tester", confirm -> MSG_CreateCharacter.
    click_chr(&mut chr, BTN_OPEN_CREATE, 2_800, &strdef);
    assert_eq!(chr.widgets.focused_id(), Some(EDIT_CREATE_NAME));
    click_chr(&mut chr, BTN_CREATE_CLASS_BASE + 3, 2_820, &strdef);
    for &b in b"Tester" {
        chr.on_char_cp1252(b, 2_850, &strdef);
    }
    click_chr(&mut chr, BTN_CONFIRM_CREATE, 2_900, &strdef);
    let cr_pkts = chr.take_outbound_packets();
    assert_eq!(cr_pkts.len(), 1);
    assert_eq!(
        (pkt_op(&cr_pkts[0]), pkt_i32(&cr_pkts[0], 12), pkt_i32(&cr_pkts[0], 32)),
        (MSG_CREATE_CHARACTER_OPCODE, 0, 3)
    );
    assert_eq!(trim_nul_bytes(&cr_pkts[0][16..32]), b"Tester");

    // Feed MSG_CNFNewCharacter with slot 0 ("Tester", Huntress) & slot 1 ("TempDel"), then delete slot 1.
    let mut cnf_new = new_wire_pkt(CNF_SELCHAR_UPDATE_WIRE_BYTES, MSG_CNF_NEW_CHARACTER_OPCODE, 1, 3_000);
    write_selchar_slot(&mut cnf_new[16..856], 0, b"Tester", [99, 31, 110, 543], 250_000);
    write_selchar_slot(&mut cnf_new[16..856], 1, b"TempDel", [4, 1, 0, 0], 100);
    assert_eq!(chr.on_packet(&cnf_new, &strdef), ScenePhase::SelectChar);

    click_chr(&mut chr, BTN_CHAR_SLOT_BASE + 1, 3_100, &strdef);
    click_chr(&mut chr, BTN_OPEN_DELETE, 3_120, &strdef);
    for &b in b"secret" {
        chr.on_char_cp1252(b, 3_140, &strdef);
    }
    click_chr(&mut chr, BTN_CONFIRM_DELETE, 3_160, &strdef);
    let del_pkts = chr.take_outbound_packets();
    assert_eq!(
        (pkt_op(&del_pkts[0]), pkt_i32(&del_pkts[0], 12)),
        (MSG_DELETE_CHARACTER_OPCODE, 1)
    );
    assert_eq!(trim_nul_bytes(&del_pkts[0][16..32]), b"TempDel");
    assert_eq!(trim_nul_bytes(&del_pkts[0][32..48]), b"secret");

    let mut cnf_del = new_wire_pkt(CNF_SELCHAR_UPDATE_WIRE_BYTES, MSG_CNF_DELETE_CHARACTER_OPCODE, 1, 3_200);
    write_selchar_slot(&mut cnf_del[16..856], 0, b"Tester", [99, 31, 110, 543], 250_000);
    assert_eq!(chr.on_packet(&cnf_del, &strdef), ScenePhase::SelectChar);
    assert!(!chr.account.slots[1].occupied);

    // Select slot 0 ("Tester", Huntress), verify preview panel, click Enter World -> MSG_CharacterLogin -> EnterField.
    click_chr(&mut chr, BTN_CHAR_SLOT_BASE, 3_300, &strdef);
    assert!(chr.widgets.get(PANEL_CHAR_INFO).unwrap().visible && chr.widgets.get(PANEL_KINGDOM_FLAG).unwrap().visible);
    assert_eq!(chr.widgets.text_bytes(TEXT_CHAR_NAME), Some(b"Tester".as_slice()));
    assert_eq!(chr.widgets.text_bytes(TEXT_CHAR_CLASS), Some(b"Huntress".as_slice()));
    assert_eq!(chr.widgets.text_bytes(TEXT_CHAR_LEVEL), Some(b"100".as_slice()));
    assert_eq!(chr.widgets.text_bytes(TEXT_CHAR_COIN), Some(b"250,000".as_slice()));

    click_chr(&mut chr, BTN_ENTER_WORLD, 6_000, &strdef);
    let ep = &chr.take_outbound_packets()[0];
    assert_eq!(
        (pkt_op(ep), pkt_i32(ep, 12), trim_nul_bytes(&ep[20..36])),
        (MSG_CHARACTER_LOGIN_OPCODE, 0, b"SEC_KEY_7662_OK".as_slice())
    );

    let mut cnf_char = new_wire_pkt(
        CNF_CHARACTER_LOGIN_WIRE_BYTES,
        MSG_CNF_CHARACTER_LOGIN_OPCODE,
        42,
        6_100,
    );
    cnf_char[12..14].copy_from_slice(&2112_i16.to_le_bytes());
    cnf_char[14..16].copy_from_slice(&2048_i16.to_le_bytes());
    cnf_char[16..32].copy_from_slice(&copy_cstr_fixed::<16>(b"Tester"));
    (cnf_char[36], cnf_char[16 + 796]) = (3, 2);
    cnf_char[1042..1044].copy_from_slice(&42_u16.to_le_bytes());
    let ScenePhase::EnterField(ef) = chr.on_packet(&cnf_char, &strdef) else {
        panic!("expected EnterField")
    };
    assert_eq!(
        (ef.client_id, ef.world_x, ef.world_y, ef.mob.class, ef.short_skill[0]),
        (42, 2112, 2048, 3, 74)
    );
    assert_eq!(trim_nul_bytes(&ef.mob_name), b"Tester");
}

#[test]
fn widget_arena_controls_z_order_and_real_rc_bin_assets() {
    let (atlas, _) = load_atlas_and_strdef();
    let mut pb = make_rc_record([10, 300, 100, -1], [10, 60, 80, 10]);
    (pb.param_b, pb.param_c, pb.param_d) = (0xFF00_FF00_u32 as i32, 25, 100);
    let mut grid = make_rc_record([16, 400, 100, -2], [10, 80, 60, 40]);
    (grid.param_b, grid.param_c) = (2, 3);
    let recs = vec![
        make_rc_record([1, 100, 0, -467], [50, 40, 200, 180]),
        make_rc_record([2, 200, 100, 37], [10, 10, 72, 24]),
        make_rc_record([3, 250, 100, 37], [100, 10, 20, 20]),
        pb,
        grid,
        make_rc_record([15, 500, 100, 7], [120, 80, 40, 60]),
    ];
    let mut arena = WidgetArena::from_rc_bin(&encode_rc_bin_records(&recs), None).expect("roundtrip");
    assert_eq!(
        arena.screen_rect_by_id(200),
        Some(ScreenRect::new(60.0, 50.0, 72.0, 24.0))
    );

    let btn_state = |a: &WidgetArena| match a.get(200).unwrap().payload {
        ControlPayload::Button { state, .. } => state,
        _ => panic!("expected button"),
    };
    arena.on_mouse_move(70.0, 60.0);
    assert_eq!(btn_state(&arena), ButtonState::Hover);
    assert_eq!(arena.on_mouse_down(70.0, 60.0), None);
    assert_eq!(btn_state(&arena), ButtonState::Pressed);
    assert_eq!(arena.on_mouse_up(70.0, 60.0), Some(WidgetEvent::ButtonClicked(200)));
    assert_eq!(
        arena.on_mouse_down(155.0, 55.0),
        Some(WidgetEvent::CheckBoxToggled { id: 250, checked: true })
    );
    let g_ev = WidgetEvent::GridCellClicked {
        id: 400,
        row: 1,
        col: 1,
    };
    assert_eq!(arena.on_mouse_down(85.0, 145.0), Some(g_ev));

    let mut out = Vec::new();
    arena.emit_draw_primitives(&atlas, &mut out);
    assert!(
        out.iter()
            .any(|p| matches!(p, UiDrawPrimitive::ProgressBar { ratio, .. } if (*ratio - 0.25).abs() < 1e-5))
    );
    assert!(
        out.iter()
            .any(|p| matches!(p, UiDrawPrimitive::Preview3D { obj_index: 7, .. }))
    );

    let ui_dir = repo_root().join("build/derust-cliente/Derust/UI");
    for name in ["SelServerScene2.bin", "SelCharScene2.bin"] {
        if let Ok(bytes) = fs::read(ui_dir.join(name)) {
            let real_arena = WidgetArena::from_rc_bin(&bytes, None).expect("parse real scene .rc.bin");
            assert!(!real_arena.is_empty());
            out.clear();
            real_arena.emit_draw_primitives(&atlas, &mut out);
            assert!(!out.is_empty());
        }
    }
}
