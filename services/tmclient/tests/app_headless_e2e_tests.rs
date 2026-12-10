//! End-to-end headless integration test for the unified `services/tmclient` engine
//! over real `data/global` + overlay + loopback `127.0.0.1:0` mock `TMSrv`.

#![forbid(unsafe_code)]

use std::{env, fs, io::*, net::TcpListener, path::*, sync::atomic::*, thread, time::*};
use tmclient::{ActiveSceneState, ClientLaunchOptions, TmClientEngine, bootstrap::*, clock_input::*, gpu::*};
use tmclient::{scenes::select_char::*, scenes::select_server::*, scenes::*, widgets::*};
use tmclient_assets::{tex_list_soa::TEXTURE_LIST_RECORD_SIZE, tex_policy::TextureCategory};
use tmclient_common::{app_config::*, tables::SERVER_LIST_CIPHER_KEY};
use tmclient_net::{header::PacketHeader, prng::W2Rng, session::*};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!("tmclient-e2e-{tag}-{}-{ns}-{id}", std::process::id()));
        fs::create_dir_all(&dir).expect("create temp overlay");
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn build_serverlist_bin(url: &str, ip: &str) -> Vec<u8> {
    let mut raw = vec![0_u8; SERVER_LIST_BYTES];
    raw[..url.len()].copy_from_slice(url.as_bytes());
    raw[SERVER_CELL_BYTES..SERVER_CELL_BYTES + ip.len()].copy_from_slice(ip.as_bytes());
    raw[SERVER_CELL_BYTES * 2..SERVER_CELL_BYTES * 2 + ip.len()].copy_from_slice(ip.as_bytes());
    for cell in raw.as_chunks_mut::<SERVER_CELL_BYTES>().0 {
        for (idx, b) in cell.iter_mut().enumerate() {
            *b = b.wrapping_add(SERVER_LIST_CIPHER_KEY[SERVER_CELL_BYTES - 1 - idx]);
        }
    }
    raw
}

fn populate_overlay(overlay: &Path) {
    for sub in ["music", "sound", "UI"] {
        fs::create_dir_all(overlay.join(sub)).unwrap();
    }
    let mut cfg = DEFAULT_CONFIG_WORDS;
    (cfg[0], cfg[2], cfg[3], cfg[8]) = (3, 80, 60, 1);
    fs::write(overlay.join("Config.bin"), encode_app_config(7000, &cfg)).unwrap();

    let mut sn = vec![0_u8; 143];
    sn[..6].copy_from_slice(b"Derust");
    sn[9..15].copy_from_slice(b"Derust");
    sn[99..103].copy_from_slice(&1_i32.to_le_bytes());
    fs::write(overlay.join("sn.bin"), sn).unwrap();
    let srv_bin = build_serverlist_bin("http://127.0.0.1/serv00.htm", "127.0.0.1");
    fs::write(overlay.join("serverlist.bin"), srv_bin).unwrap();
    fs::write(overlay.join("serv00.htm"), b"140 650 -1 -1 -1 -1 -1 -1 -1 -1 1 8\n").unwrap();
    fs::write(overlay.join("Music.txt"), "Thema            music\\\\login.mp3\r\n").unwrap();
    fs::write(overlay.join("music/login.mp3"), b"ID3\x03\x00Derust-Login-BGM-Track0").unwrap();
    fs::write(overlay.join("UI/UIString.txt"), b"1\tConectar\r\n2\tOp\xE7\xE3o\r\n").unwrap();
    let sfx_txt = "1 sound\\amb.wav 1\n53 sound\\click.wav 4\n";
    fs::write(overlay.join("sound/soundlist.txt"), sfx_txt).unwrap();

    let mut wav = b"RIFF\x64\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x01\x00\x44\xAC\x00\x00\x88\x58\x01\x00\x02\x00\x10\x00data\x40\x00\x00\x00".to_vec();
    for idx in 0..32_i16 {
        wav.extend_from_slice(&(if idx % 2 == 0 { 18_000_i16 } else { -18_000_i16 }).to_le_bytes());
    }
    fs::write(overlay.join("sound/Click.wav"), wav).unwrap();

    let mut ui_list = vec![0_u8; TEXTURE_LIST_RECORD_SIZE * 2];
    ui_list[TEXTURE_LIST_RECORD_SIZE..TEXTURE_LIST_RECORD_SIZE + 17].copy_from_slice(b"UI\\btn_common.wyt");
    ui_list[TEXTURE_LIST_RECORD_SIZE + 510] = b'A';
    fs::write(overlay.join("UI/UITextureListN.bin"), ui_list).unwrap();
    let mut wyt = b"WT10".to_vec();
    let mut hdr = [0_u8; 18];
    (hdr[2], hdr[12], hdr[14], hdr[16], hdr[17]) = (2, 4, 4, 32, 0x28);
    wyt.extend_from_slice(&hdr);
    wyt.extend(core::iter::repeat_n([0x40_u8, 0x80, 0xC0, 0xFF], 16).flatten());
    fs::write(overlay.join("UI/btn_common.wyt"), wyt).unwrap();
}

fn read_client_pkt(sock: &mut impl Read, rx: &mut ClientNetSession) -> (PacketHeader, Vec<u8>) {
    let mut scratch = [0_u8; 512];
    loop {
        if let Some(out) = rx.read_message(&[0; 4]).expect("valid WYD frame") {
            assert_eq!(out.error_code, ReadErrorCode::None);
            let raw = rx.last_message().to_vec();
            return (PacketHeader::decode(&raw).unwrap(), raw);
        }
        let n = sock.read(&mut scratch).expect("mock TMSrv socket read");
        assert!(n > 0, "unexpected client EOF");
        rx.append_recv(&scratch[..n]).unwrap();
    }
}

fn send_server_pkt(sock: &mut impl Write, tx: &mut ClientNetSession, rng: &mut W2Rng, mut pkt: Vec<u8>, tick: u32) {
    tx.refresh_send_buffer();
    tx.add_message(&mut pkt, None, tick, rng).unwrap();
    sock.write_all(tx.pending_send_bytes()).unwrap();
    tx.advance_sent(tx.pending_send_bytes().len());
}

fn click_at(engine: &mut TmClientEngine, (x, y): (f32, f32), now_ms: &mut u32) {
    engine.input.on_cursor_moved(x as i32, y as i32);
    for down in [true, false] {
        engine.input.on_mouse_button(MouseButtonId::Left, down);
        *now_ms += 16;
        let _ = engine.step_tick(Some(*now_ms)).unwrap();
    }
}

fn poll_until(eng: &mut TmClientEngine, now_ms: &mut u32, deadline: Instant, pred: impl Fn(&TmClientEngine) -> bool) {
    while !pred(eng) {
        assert!(Instant::now() < deadline, "timed out waiting for server reply");
        thread::sleep(Duration::from_millis(2));
        *now_ms += 16;
        let _ = eng.step_tick(Some(*now_ms)).unwrap();
    }
}

fn center_of(arena: &WidgetArena, id: i32) -> (f32, f32) {
    let r = arena.screen_rect_by_id(id).expect("widget rect");
    (r.x + r.width * 0.5, r.y + r.height * 0.5)
}

fn has_text(prims: &[UiDrawPrimitive], needle: &[u8]) -> bool {
    prims
        .iter()
        .any(|p| matches!(p, UiDrawPrimitive::TextLabel { text_cp1252, .. } if text_cp1252 == needle))
}

#[test]
fn unified_headless_engine_e2e_login_keypad_char_select_enter_field_and_2d_batcher() {
    let global_dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("data/global");
    assert!(global_dir.is_dir(), "expected real data/global directory");
    let overlay = TempDirGuard::new("overlay");
    populate_overlay(&overlay.0);

    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback mock TMSrv");
    let (srv_addr, secret_codes) = (listener.local_addr().unwrap(), *b"DERUST_KEY_7662!");

    let (done_tx, done_rx) = std::sync::mpsc::channel::<()>();
    let mock_tmsrv = thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept client");
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut rx = ClientNetSession::new_uninitialized_connected();
        let (mut tx, mut rng) = (ClientNetSession::new_connected(), W2Rng::new(7662));

        let (hdr_login, login_pkt) = read_client_pkt(&mut sock, &mut rx);
        assert!(rx.is_initialized());
        assert_eq!((hdr_login.msg_type, login_pkt.len()), (MSG_ACCOUNT_LOGIN_OPCODE, 120));
        assert_eq!(trim_nul_bytes(&login_pkt[12..28]), b"secret");
        assert_eq!(trim_nul_bytes(&login_pkt[28..44]), b"noskan");
        (rx.recv_queue, rx.recv_count) = (secret_codes, 0);

        let mut cnf_acc = new_wire_pkt(CNF_ACCOUNT_LOGIN_WIRE_BYTES, MSG_CNF_ACCOUNT_LOGIN_OPCODE, 1, 77_000);
        cnf_acc[12..28].copy_from_slice(&secret_codes);
        let sel = &mut cnf_acc[32..32 + SELCHAR_WIRE_BYTES];
        sel[16..32].copy_from_slice(&copy_cstr_fixed::<16>(b"Aragorn"));
        sel[80..82].copy_from_slice(&199_i16.to_le_bytes());
        sel[272..274].copy_from_slice(&31_i16.to_le_bytes());
        sel[280..282].copy_from_slice(&110_i16.to_le_bytes());
        sel[272 + 15 * 8..272 + 15 * 8 + 2].copy_from_slice(&543_i16.to_le_bytes());
        sel[792..796].copy_from_slice(&1_250_000_i32.to_le_bytes());
        cnf_acc[1896..1900].copy_from_slice(&50_000_i32.to_le_bytes());
        cnf_acc[1900..1916].copy_from_slice(&copy_cstr_fixed::<16>(b"noskan"));
        send_server_pkt(&mut sock, &mut tx, &mut rng, cnf_acc, 77_000);

        let (hdr_tok, tok_pkt) = read_client_pkt(&mut sock, &mut rx);
        let exp_tok = (MSG_NUMERIC_TOKEN_OPCODE, secret_codes[0] ^ 0xFF, 32);
        assert_eq!((hdr_tok.msg_type, hdr_tok.keyword, tok_pkt.len()), exp_tok);
        assert_eq!(trim_nul_bytes(&tok_pkt[12..28]).len(), 4);
        let tok_ack = new_wire_pkt(32, MSG_NUMERIC_TOKEN_OPCODE, 1, 77_100);
        send_server_pkt(&mut sock, &mut tx, &mut rng, tok_ack, 77_100);

        let (hdr_chr, chr_pkt) = read_client_pkt(&mut sock, &mut rx);
        let exp_chr = (MSG_CHARACTER_LOGIN_OPCODE, secret_codes[1] ^ 0xFF, 36);
        assert_eq!((hdr_chr.msg_type, hdr_chr.keyword, chr_pkt.len()), exp_chr);
        assert_eq!(&chr_pkt[20..36], &secret_codes);

        let c_sz = CNF_CHARACTER_LOGIN_WIRE_BYTES;
        let mut cnf_chr = new_wire_pkt(c_sz, MSG_CNF_CHARACTER_LOGIN_OPCODE, 101, 77_200);
        cnf_chr[12..14].copy_from_slice(&2112_i16.to_le_bytes());
        cnf_chr[14..16].copy_from_slice(&2100_i16.to_le_bytes());
        cnf_chr[16..32].copy_from_slice(&copy_cstr_fixed::<16>(b"Aragorn"));
        (cnf_chr[36], cnf_chr[16 + 796]) = (3, 2);
        cnf_chr[1042..1044].copy_from_slice(&101_u16.to_le_bytes());
        send_server_pkt(&mut sock, &mut tx, &mut rng, cnf_chr, 77_200);
        let _ = done_rx.recv_timeout(Duration::from_secs(5));
    });

    let opts = ClientLaunchOptions {
        base_dir: global_dir,
        overlay_dir: Some(overlay.0.clone()),
        headless: true,
        headless_ticks: 1,
        connect_addr: Some(srv_addr.to_string()),
    };
    let mut engine = TmClientEngine::boot(&opts).expect("boot unified TmClientEngine");
    let b = &engine.bootstrap;
    assert!(
        b.has_item_list && b.has_skill_data && b.has_mix_list && b.has_strdef && b.has_config_bin && b.has_server_list
    );
    assert!(engine.audio.bgm().is_playing() && engine.audio.bgm().current_track() == Some(0));
    let mp3 = b"ID3\x03\x00Derust-Login-BGM-Track0".as_slice();
    assert_eq!(engine.audio.bgm().current_mp3_payload(), Some(mp3));

    let mut now_ms = 1_000_u32;
    assert!(engine.step_tick(Some(now_ms)).unwrap() > 0);
    let ui_h = TextureHandle::from_category(TextureCategory::Ui, 1);
    assert_eq!(engine.tex_cache.dimensions(ui_h), Some((4, 4)));
    let (verts0, cmds0) = engine.batcher.finalize_batches();
    assert!(!cmds0.is_empty());
    for mode in [MODE_SOLID, MODE_SINGLE_TEX, MODE_FONT_R8] {
        assert!(verts0.iter().any(|v| v.mode == mode));
    }

    let (ch_pos, ok_pos, login_ok_pos) = match engine.scene_bridge.active_state() {
        ActiveSceneState::SelectServer(srv) => {
            let r = srv.widgets.screen_rect_by_id(LIST_SERVER_CHANNELS).unwrap();
            (
                (r.x + 20.0, r.y + 6.0),
                center_of(&srv.widgets, BTN_SERVER_SEL_OK),
                center_of(&srv.widgets, BTN_LOGIN_OK),
            )
        }
        _ => panic!("expected SelectServerScene"),
    };
    click_at(&mut engine, ch_pos, &mut now_ms);
    click_at(&mut engine, ok_pos, &mut now_ms);
    assert!(engine.last_audio_samples().iter().any(|&s| s.abs() > 1e-4));
    if let ActiveSceneState::SelectServer(srv) = engine.scene_bridge.active_state() {
        assert!(srv.widgets.get(PANEL_LOGIN_BOX).unwrap().visible);
    }

    "noskan".chars().for_each(|c| assert!(engine.input.push_char(c)));
    now_ms += 16;
    let _ = engine.step_tick(Some(now_ms)).unwrap();
    assert!(engine.input.on_key_down(0x09) && engine.input.on_key_up(0x09));
    now_ms += 16;
    let _ = engine.step_tick(Some(now_ms)).unwrap();
    "secret".chars().for_each(|c| assert!(engine.input.push_char(c)));
    now_ms += 16;
    let _ = engine.step_tick(Some(now_ms)).unwrap();
    assert!(has_text(engine.scene_bridge.last_primitives(), b"noskan"));
    assert!(has_text(engine.scene_bridge.last_primitives(), b"******"));
    assert!(!has_text(engine.scene_bridge.last_primitives(), b"secret"));

    now_ms = 2_500;
    click_at(&mut engine, login_ok_pos, &mut now_ms);

    let deadline = Instant::now() + Duration::from_secs(5);
    poll_until(&mut engine, &mut now_ms, deadline, |e| {
        e.scene_bridge.phase() == ScenePhase::SelectChar
    });

    let (digits, confirm_pos, slot0_pos, enter_pos) = match engine.scene_bridge.active_state() {
        ActiveSceneState::SelectChar(chr) => (
            (0..4_i32)
                .map(|i| center_of(&chr.widgets, BTN_KEYPAD_DIGIT_BASE + i))
                .collect::<Vec<_>>(),
            center_of(&chr.widgets, BTN_KEYPAD_CONFIRM),
            center_of(&chr.widgets, BTN_CHAR_SLOT_BASE),
            center_of(&chr.widgets, BTN_ENTER_WORLD),
        ),
        _ => panic!("expected SelectCharScene"),
    };
    for pos in digits {
        click_at(&mut engine, pos, &mut now_ms);
    }
    click_at(&mut engine, confirm_pos, &mut now_ms);
    poll_until(
        &mut engine,
        &mut now_ms,
        deadline,
        |e| matches!(e.scene_bridge.active_state(), ActiveSceneState::SelectChar(c) if c.is_unlocked()),
    );

    click_at(&mut engine, slot0_pos, &mut now_ms);
    assert!(has_text(engine.scene_bridge.last_primitives(), b"Aragorn"));
    assert!(!engine.batcher.finalize_batches().0.is_empty());

    now_ms = 8_000;
    click_at(&mut engine, enter_pos, &mut now_ms);
    poll_until(&mut engine, &mut now_ms, deadline, |e| {
        matches!(e.scene_bridge.phase(), ScenePhase::EnterField(_))
    });
    let ScenePhase::EnterField(ef) = engine.scene_bridge.phase() else {
        unreachable!()
    };

    assert_eq!(
        (ef.client_id, ef.world_x, ef.world_y, ef.mob.class, ef.short_skill[0]),
        (101, 2112, 2100, 3, 74)
    );
    assert_eq!((trim_nul_bytes(&ef.mob_name), ef.cargo_coin), (&b"Aragorn"[..], 50_000));
    let _ = done_tx.send(());
    mock_tmsrv.join().expect("mock TMSrv thread cleanly finished");
}

#[test]
fn real_derust_production_folder_loads_ui_strings_sfx_and_centered_panels_when_present() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let derust = root.join("build/derust-cliente/Derust");
    if !derust.is_dir() {
        return;
    }
    let opts = ClientLaunchOptions {
        base_dir: derust,
        headless: true,
        headless_ticks: 5,
        ..Default::default()
    };
    let mut eng = TmClientEngine::boot(&opts).unwrap();
    let rep = eng.run_headless_ticks(5).unwrap();
    assert!(rep.indexed_files >= 10_000 && rep.bgm_playing && rep.last_draw_primitives >= 10);
    assert!(eng.audio.sfx().slot_clip(53).is_some() && eng.audio.sfx().slot_clip(1).is_some());
    let prims = eng.scene_bridge.last_primitives();
    assert!(has_text(prims, b"Conectar") && has_text(prims, b"Fechar"));
    if let ActiveSceneState::SelectServer(srv) = eng.scene_bridge.active_state() {
        assert!(srv.widgets.get(PANEL_SERVER_SELECT).unwrap().local_rect.x > 200.0);
        assert_eq!(srv.widgets.get(PANEL_LOGIN_BOX).unwrap().color_argb >> 24, 0xFF);
        let (bx, by) = center_of(&srv.widgets, BTN_SERVER_SEL_OK);
        let hit_id = srv.widgets.hit_test(bx, by).map(|i| srv.widgets.nodes[i].id);
        assert_eq!(hit_id, Some(BTN_SERVER_SEL_OK));
    }
}
