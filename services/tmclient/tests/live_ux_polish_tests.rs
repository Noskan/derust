//! Real `Derust/UI/*.bin` interactive UX polish & optional live `DBSrv`+`TMSrv` (`127.0.0.1:8281`)
//! end-to-end verification (`DERUST_LIVE_PLAYTEST=1`).

#![forbid(unsafe_code)]

use std::{env, net::TcpListener, path::Path, thread, time::*};
use tmclient::{
    ActiveSceneState, ClientLaunchOptions, TmClientEngine,
    clock_input::MouseButtonId,
    hud::VK_F5,
    scenes::{select_char::*, select_server::*, *},
    widgets::*,
};
use tmclient_net::{header::PacketHeader, prng::W2Rng, session::*};

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("repo root")
}

fn center_of(arena: &WidgetArena, id: i32) -> (f32, f32) {
    let r = arena.screen_rect_by_id(id).expect("widget rect");
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn click_xy(eng: &mut TmClientEngine, (x, y): (f32, f32), now_ms: Option<&mut u32>) {
    eng.input.on_cursor_moved(x as i32, y as i32);
    match now_ms {
        Some(ms) => {
            for down in [true, false] {
                eng.input.on_mouse_button(MouseButtonId::Left, down);
                *ms += 16;
                let _ = eng.step_tick(Some(*ms)).unwrap();
            }
        }
        None => {
            for down in [true, false] {
                eng.input.on_mouse_button(MouseButtonId::Left, down);
                thread::sleep(Duration::from_millis(8));
                let _ = eng.step_tick(None).unwrap();
            }
        }
    }
}

fn tap_vk(eng: &mut TmClientEngine, vk: u32) {
    let _ = eng.input.on_key_down(vk);
    let _ = eng.input.on_key_up(vk);
}

#[test]
fn real_derust_ui_bins_preselect_reconnect_create_3d_classes_and_sync_0x0114_clock() {
    let derust = repo_root().join("build/derust-cliente/Derust");
    if !derust.is_dir() {
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let srv_addr = listener.local_addr().unwrap();
    let secret = *b"LIVE_UX_KEY_7662";

    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let mock_srv = thread::spawn(move || {
        // First connection simulates an idle/wrong-password EOF close so client must auto-reconnect!
        let (sock1, _) = listener.accept().unwrap();
        drop(sock1);

        let (mut sock, _) = listener.accept().unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut rx = ClientNetSession::new_uninitialized_connected();
        let (mut tx, mut rng) = (ClientNetSession::new_connected(), W2Rng::new(7662));
        let mut buf = [0_u8; 512];
        let login = loop {
            if let Some(out) = rx.read_message(&[0; 4]).unwrap() {
                assert_eq!(out.error_code, ReadErrorCode::None);
                break rx.last_message().to_vec();
            }
            let n = std::io::Read::read(&mut sock, &mut buf).unwrap();
            rx.append_recv(&buf[..n]).unwrap();
        };
        assert_eq!(PacketHeader::decode(&login).unwrap().msg_type, MSG_ACCOUNT_LOGIN_OPCODE);
        assert_eq!(i32::from_le_bytes(login[96..100].try_into().unwrap()), 1758);
        (rx.recv_queue, rx.recv_count) = (secret, 0);

        let mut cnf_acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 1, 50_000);
        cnf_acc[12..28].copy_from_slice(&secret);
        cnf_acc[32 + 16..32 + 32].copy_from_slice(&copy_cstr_fixed::<16>(b"Tester"));
        cnf_acc[32 + 80..32 + 82].copy_from_slice(&1010_i16.to_le_bytes());
        cnf_acc[32 + 272..32 + 274].copy_from_slice(&36_i16.to_le_bytes());
        cnf_acc[1900..1916].copy_from_slice(&copy_cstr_fixed::<16>(b"TESTE"));
        tx.add_message(&mut cnf_acc, None, 50_000, &mut rng).unwrap();
        std::io::Write::write_all(&mut sock, tx.pending_send_bytes()).unwrap();
        tx.advance_sent(tx.pending_send_bytes().len());

        let tok = loop {
            if let Some(out) = rx.read_message(&[0; 4]).unwrap() {
                assert_eq!(out.error_code, ReadErrorCode::None);
                break rx.last_message().to_vec();
            }
            let n = std::io::Read::read(&mut sock, &mut buf).unwrap();
            rx.append_recv(&buf[..n]).unwrap();
        };
        assert_eq!(trim_nul_bytes(&tok[12..28]), b"1234");
        let mut ack = new_wire_pkt(32, MSG_NUMERIC_TOKEN_OPCODE, 1, 50_100);
        tx.add_message(&mut ack, None, 50_100, &mut rng).unwrap();
        std::io::Write::write_all(&mut sock, tx.pending_send_bytes()).unwrap();
        tx.advance_sent(tx.pending_send_bytes().len());

        let _chr_login = loop {
            if rx.read_message(&[0; 4]).unwrap().is_some() {
                break rx.last_message().to_vec();
            }
            let n = std::io::Read::read(&mut sock, &mut buf).unwrap();
            rx.append_recv(&buf[..n]).unwrap();
        };
        let mut cnf_chr = new_wire_pkt(
            CNF_CHARACTER_LOGIN_WIRE_BYTES,
            MSG_CNF_CHARACTER_LOGIN_OPCODE,
            7,
            900_000,
        );
        cnf_chr[12..14].copy_from_slice(&2100_i16.to_le_bytes());
        cnf_chr[14..16].copy_from_slice(&2100_i16.to_le_bytes());
        cnf_chr[16..32].copy_from_slice(&copy_cstr_fixed::<16>(b"Tester"));
        cnf_chr[36] = 3;
        cnf_chr[1042..1044].copy_from_slice(&7_u16.to_le_bytes());
        tx.add_message(&mut cnf_chr, None, 900_000, &mut rng).unwrap();
        std::io::Write::write_all(&mut sock, tx.pending_send_bytes()).unwrap();
        tx.advance_sent(tx.pending_send_bytes().len());
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
    });

    let opts = ClientLaunchOptions {
        base_dir: derust,
        headless: true,
        headless_ticks: 1,
        connect_addr: Some(srv_addr.to_string()),
        ..Default::default()
    };
    let mut eng = TmClientEngine::boot(&opts).unwrap();
    let mut now = 1_000_u32;
    let _ = eng.step_tick(Some(now)).unwrap();

    // 1. Pre-selected group + channel allow immediate OK click without manually clicking LIST_SERVER_CHANNELS!
    let ok_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectServer(s) => {
            assert!(!s.active_channels.is_empty() && s.active_channels[0].connected);
            center_of(&s.widgets, BTN_SERVER_SEL_OK)
        }
        _ => panic!("expected SelectServer"),
    };
    click_xy(&mut eng, ok_btn, Some(&mut now));
    "TESTE".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);
    now += 16;
    let _ = eng.step_tick(Some(now)).unwrap();
    "1234".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);

    let deadline = Instant::now() + Duration::from_secs(5);
    while eng.scene_bridge.phase() != ScenePhase::SelectChar {
        assert!(Instant::now() < deadline, "timed out waiting for auto-reconnect login");
        thread::sleep(Duration::from_millis(2));
        now += 16;
        let _ = eng.step_tick(Some(now)).unwrap();
    }

    // 2. Real SelCharScene2.bin hides 1568/66128, centers keypad, accepts keyboard PIN "1234\r", and enters Create 3D class mode!
    if let ActiveSceneState::SelectChar(c) = eng.scene_bridge.active_state() {
        assert!(!c.widgets.get(1568).unwrap().visible && !c.widgets.get(66_128).unwrap().visible);
        assert!(c.widgets.screen_rect_by_id(PANEL_CHAR_INFO).unwrap().y < 100.0);
    }
    "1234".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);
    while !matches!(eng.scene_bridge.active_state(), ActiveSceneState::SelectChar(c) if c.is_unlocked()) {
        assert!(Instant::now() < deadline, "timed out waiting for PIN unlock");
        thread::sleep(Duration::from_millis(2));
        now += 16;
        let _ = eng.step_tick(Some(now)).unwrap();
    }

    let create_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(c) => {
            assert_eq!(c.selected_slot, Some(0));
            center_of(&c.widgets, BTN_OPEN_CREATE)
        }
        _ => unreachable!(),
    };
    click_xy(&mut eng, create_btn, Some(&mut now));
    let bm_vp = eng.scene_bridge.char_previews_3d()[2].viewport;
    click_xy(&mut eng, (bm_vp.x + 20.0, bm_vp.y + 40.0), Some(&mut now));
    let cancel_create = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(c) => {
            assert!(c.in_create_mode && c.creation_class == Some(2));
            assert!(c.widgets.get(PANEL_CREATE_CHAR).unwrap().visible);
            center_of(&c.widgets, 1552)
        }
        _ => unreachable!(),
    };
    click_xy(&mut eng, cancel_create, Some(&mut now));

    let slot0_vp = eng.scene_bridge.char_previews_3d()[0].viewport;
    click_xy(&mut eng, (slot0_vp.x + 20.0, slot0_vp.y + 40.0), Some(&mut now));
    let enter_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(c) => center_of(&c.widgets, BTN_ENTER_WORLD),
        _ => unreachable!(),
    };
    now += 4_000;
    click_xy(&mut eng, enter_btn, Some(&mut now));
    while !matches!(eng.scene_bridge.phase(), ScenePhase::EnterField(_)) {
        assert!(Instant::now() < deadline, "timed out waiting for 0x0114");
        thread::sleep(Duration::from_millis(2));
        now += 16;
        let _ = eng.step_tick(Some(now)).unwrap();
    }
    assert!(
        eng.clock.now_ms() >= 900_000,
        "0x0114 must sync ClientClock to server tick"
    );
    let _ = done_tx.send(());
    mock_srv.join().unwrap();
}

#[test]
fn live_local_tmsrv_playtest_e2e_when_enabled() {
    if env::var("DERUST_LIVE_PLAYTEST").as_deref() != Ok("1") {
        return;
    }
    let root = repo_root();
    let opts = ClientLaunchOptions {
        base_dir: root.join("build/derust-cliente/Derust"),
        overlay_dir: Some(root.join("build/local-test/client-overlay")),
        headless: true,
        headless_ticks: 1,
        connect_addr: None,
    };
    let mut eng = TmClientEngine::boot(&opts).expect("boot with Derust + local-test overlay");
    let _ = eng.step_tick(None).unwrap();

    let ok_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectServer(s) => center_of(&s.widgets, BTN_SERVER_SEL_OK),
        _ => panic!("expected SelectServer"),
    };
    click_xy(&mut eng, ok_btn, None);
    "TESTE".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);
    let _ = eng.step_tick(None).unwrap();
    "1234".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);

    let deadline = Instant::now() + Duration::from_secs(5);
    while eng.scene_bridge.phase() != ScenePhase::SelectChar {
        assert!(Instant::now() < deadline, "live TMSrv account login timeout");
        thread::sleep(Duration::from_millis(10));
        let _ = eng.step_tick(None).unwrap();
    }
    "1234".chars().for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);
    while !matches!(eng.scene_bridge.active_state(), ActiveSceneState::SelectChar(c) if c.is_unlocked()) {
        assert!(Instant::now() < deadline, "live TMSrv numeric PIN timeout");
        thread::sleep(Duration::from_millis(10));
        let _ = eng.step_tick(None).unwrap();
    }
    let enter_btn = match eng.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(c) => {
            assert_eq!(c.selected_slot, Some(0));
            center_of(&c.widgets, BTN_ENTER_WORLD)
        }
        _ => unreachable!(),
    };
    click_xy(&mut eng, enter_btn, None);
    while !matches!(eng.scene_bridge.phase(), ScenePhase::EnterField(_)) {
        assert!(Instant::now() < deadline, "live TMSrv EnterField timeout");
        thread::sleep(Duration::from_millis(10));
        let _ = eng.step_tick(None).unwrap();
    }

    // Exercise live FieldScene3D hotkeys & actions: I, C, S, V, R, F1, [F5] QoL Hub, Enter chat, ground click!
    for vk in [
        b'I' as u32,
        b'C' as u32,
        b'S' as u32,
        b'V' as u32,
        b'R' as u32,
        0x70,
        u32::from(VK_F5),
    ] {
        tap_vk(&mut eng, vk);
        thread::sleep(Duration::from_millis(16));
        let _ = eng.step_tick(None).unwrap();
    }
    assert!(eng.scene_bridge.field_scene().unwrap().ui.qol.is_visible());
    tap_vk(&mut eng, u32::from(VK_F5));
    let _ = eng.step_tick(None).unwrap();
    tap_vk(&mut eng, 0x0D);
    let _ = eng.step_tick(None).unwrap();
    "Playtest DeRust Rust Nativo OK"
        .chars()
        .for_each(|c| _ = eng.input.push_char(c));
    tap_vk(&mut eng, 0x0D);
    for _ in 0..8 {
        thread::sleep(Duration::from_millis(16));
        let _ = eng.step_tick(None).unwrap();
    }
    let pump = eng.net_pump.as_ref().expect("live TCP connected");
    assert!(!pump.is_peer_closed() && pump.checksum_error_count() == 0);
}
