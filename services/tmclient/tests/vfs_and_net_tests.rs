//! Integration tests for `AssetVfs`, `ClientBootstrapData`, `NetPump`, `ClientClock`, and `InputBridge`.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tmclient::bootstrap::{
    ClientBootstrapData, SERVER_CELL_BYTES, SERVER_LIST_BYTES, cp1252_to_string, decode_item_list, decode_skill_data,
    decode_strdef,
};
use tmclient::clock_input::{ClientClock, InputBridge, MouseButtonId, VK_CONTROL};
use tmclient::net_pump::{NetPump, parse_serv_status_htm};
use tmclient::vfs::{AssetVfs, normalize_rel_path};
use tmclient_common::app_config::{DEFAULT_CONFIG_WORDS, encode_app_config};
use tmclient_common::basedef_loaders::MESSAGE_TABLE_BYTES;
use tmclient_common::checksum::get_sum;
use tmclient_common::codecs::{ITEMLIST_ENTRY_BYTES, SPELL_ENTRY_BYTES, xor_5a_in_place};
use tmclient_common::tables::SERVER_LIST_CIPHER_KEY;
use tmclient_common::types::{MAX_ITEMLIST, MAX_SPELL_LIST};
use tmclient_net::header::PacketHeader;
use tmclient_net::prng::W2Rng;
use tmclient_net::session::{ClientNetSession, ReadErrorCode};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace repo root")
        .to_path_buf()
}

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(tag: &str) -> Self {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = env::temp_dir().join(format!(
            "tmclient-core-net-15-{tag}-{}-{nanos}-{seq}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp test directory");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn build_encoded_serverlist(status_url: &str, channel1_ip: &str) -> Vec<u8> {
    let mut raw = vec![0_u8; SERVER_LIST_BYTES];
    raw[..status_url.len()].copy_from_slice(status_url.as_bytes());
    raw[SERVER_CELL_BYTES..SERVER_CELL_BYTES + channel1_ip.len()].copy_from_slice(channel1_ip.as_bytes());
    for cell in raw.as_chunks_mut::<SERVER_CELL_BYTES>().0 {
        for (idx, b) in cell.iter_mut().enumerate() {
            *b = b.wrapping_add(SERVER_LIST_CIPHER_KEY[SERVER_CELL_BYTES - 1 - idx]);
        }
    }
    raw
}

fn build_sn_bin(primary: &[u8], recommended: &[u8]) -> Vec<u8> {
    let mut out = vec![0_u8; 11 * 9 + 11 * 4];
    out[..primary.len()].copy_from_slice(primary);
    out[9..9 + primary.len()].copy_from_slice(primary);
    out[18..18 + recommended.len()].copy_from_slice(recommended);
    out[99..103].copy_from_slice(&1_i32.to_le_bytes());
    out[103..107].copy_from_slice(&2_i32.to_le_bytes());
    out
}

#[test]
fn asset_vfs_normalizes_separators_casing_and_overlay_precedence_on_real_data_global() {
    let global_dir = repo_root().join("data/global");
    assert!(global_dir.is_dir(), "expected data/global in workspace");

    let base_tmp = TempDirGuard::new("vfs-base");
    let overlay_tmp = TempDirGuard::new("vfs-overlay");
    fs::create_dir_all(base_tmp.path().join("music")).unwrap();
    fs::create_dir_all(base_tmp.path().join("UI")).unwrap();
    fs::write(base_tmp.path().join("music/KhepraBoss.mp3"), b"BASE_MP3").unwrap();
    fs::write(base_tmp.path().join("UI/SelServerScene2.txt"), b"BASE_SCENE").unwrap();
    fs::write(base_tmp.path().join("ItemIcon01.wyt"), b"BASE_ICON").unwrap();

    fs::create_dir_all(overlay_tmp.path().join("MUSIC")).unwrap();
    fs::write(overlay_tmp.path().join("MUSIC/khepraboss.MP3"), b"OVERLAY_MP3").unwrap();

    let vfs = AssetVfs::from_dirs(base_tmp.path(), Some(overlay_tmp.path())).unwrap();
    assert_eq!(vfs.file_count(), 3);
    assert_eq!(vfs.read("music\\khepraBoss.mp3\0").unwrap(), b"OVERLAY_MP3");
    assert_eq!(vfs.read(".\\ui\\selserverscene2.TXT").unwrap(), b"BASE_SCENE");
    assert_eq!(vfs.read("itemicon01.wyt").unwrap(), b"BASE_ICON");
    assert!(!vfs.exists("..\\Cargo.toml"));
    assert_eq!(normalize_rel_path("..\\secret.bin"), None);

    let global_vfs = AssetVfs::from_dirs(&global_dir, Some(overlay_tmp.path())).unwrap();
    assert!(global_vfs.file_count() > 100);
    assert!(global_vfs.exists("env\\attributemap.dat"));
    assert!(global_vfs.exists("EXTRAITEM.BIN"));
    assert!(global_vfs.exists("lang\\pt\\STRDEF.BIN"));
    assert_eq!(global_vfs.read("music\\khepraBoss.mp3").unwrap(), b"OVERLAY_MP3");
}

#[test]
fn client_bootstrap_loads_real_data_global_with_overlay_and_7662_fallbacks() {
    let empty_tmp = TempDirGuard::new("empty-bootstrap");
    let empty_vfs = AssetVfs::from_dir(empty_tmp.path()).unwrap();
    let fallback = ClientBootstrapData::load(&empty_vfs);
    assert!(!fallback.has_config_bin && !fallback.has_sn_bin && !fallback.has_item_list);
    assert_eq!(fallback.config.res_index, 7);
    assert!(fallback.is_windowed());
    assert_eq!(fallback.items.len(), 6500);
    assert_eq!(fallback.spells.len(), 248);

    // Verify 7662-layout `strdef.bin` (XOR + checksum), `ItemList.bin` (6500x140), and `SkillData.bin` (248x96).
    let mut enc_strdef = vec![0_u8; MESSAGE_TABLE_BYTES];
    enc_strdef[128..134].copy_from_slice(b"Po\xE7\xE3o\0");
    xor_5a_in_place(&mut enc_strdef);
    let csum = get_sum(&enc_strdef);
    enc_strdef.extend_from_slice(&csum.to_le_bytes());
    assert_eq!(decode_strdef(&enc_strdef).unwrap().get_string(1), "Poção");

    let mut raw_items_7662 = vec![0x5A_u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
    raw_items_7662[140..145].copy_from_slice(&[b'S' ^ 0x5A, b'w' ^ 0x5A, b'o' ^ 0x5A, b'r' ^ 0x5A, b'd' ^ 0x5A]);
    let items_7662 = decode_item_list(&raw_items_7662, None, None, None).unwrap();
    assert_eq!(cp1252_to_string(&items_7662[1].name), "Sword");
    let raw_skills_7662 = vec![0x5A_u8; MAX_SPELL_LIST * SPELL_ENTRY_BYTES];
    assert_eq!(decode_skill_data(&raw_skills_7662).unwrap().len(), MAX_SPELL_LIST);

    // Real `data/global` + overlay providing `Config.bin`, `sn.bin`, and `serverlist.bin`.
    let overlay = TempDirGuard::new("global-overlay");
    let mut cfg_words = DEFAULT_CONFIG_WORDS;
    cfg_words[0] = 3; // 1024x768
    cfg_words[2] = 80; // SFX -> -500 cB
    cfg_words[3] = 50; // BGM -> -1500 cB
    cfg_words[8] = 1; // windowed
    fs::write(overlay.path().join("Config.bin"), encode_app_config(7000, &cfg_words)).unwrap();
    fs::write(overlay.path().join("sn.bin"), build_sn_bin(b"Derust", b"Recomend")).unwrap();
    fs::write(
        overlay.path().join("serverlist.bin"),
        build_encoded_serverlist("http://127.0.0.1/serv00.htm", "127.0.0.1"),
    )
    .unwrap();

    let global_dir = repo_root().join("data/global");
    let vfs = AssetVfs::from_dirs(&global_dir, Some(overlay.path())).unwrap();
    let boot = ClientBootstrapData::load(&vfs);

    assert!(boot.has_config_bin && boot.has_sn_bin && boot.has_server_list);
    assert!(boot.has_strdef && boot.has_item_list && boot.has_skill_data && boot.has_mix_list);
    assert_eq!((boot.config.screen_width, boot.config.screen_height), (1024, 768));
    assert!(boot.is_windowed());
    assert_eq!(boot.audio_volumes_centibels(), (-500, -1500));
    assert_eq!(cp1252_to_string(&boot.sn_table.group_names[0]), "Derust");
    assert_eq!(boot.sn_table.server_counts[0..2], [1, 2]);
    assert_eq!(boot.server_list.status_url(0), Some("http://127.0.0.1/serv00.htm"));
    assert_eq!(boot.server_list.channel_ip(0, 1), Some("127.0.0.1"));
    assert!(boot.strdef.non_empty_count() > 500);
    assert!(!boot.items[400].name.starts_with(&[0]));
    assert!(boot.mix_results_raw.iter().any(|&b| b != 0));
}

#[test]
fn net_pump_init_code_and_bidirectional_encrypted_roundtrip_over_loopback_tcp() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind loopback listener");
    let server_addr = listener.local_addr().unwrap();
    let secret_codes: [u8; 16] = [0x11, 0x22, 0x33, 0x44, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];

    let server_handle = thread::spawn(move || {
        let (mut sock, _) = listener.accept().expect("accept client");
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

        let mut srv_rx = ClientNetSession::new_uninitialized_connected();
        srv_rx.recv_queue = secret_codes;
        let mut buf = [0_u8; 512];
        let pkt_from_client = loop {
            let n = sock.read(&mut buf).expect("server read");
            assert!(n > 0, "unexpected client EOF");
            srv_rx.append_recv(&buf[..n]).unwrap();
            if let Some(outcome) = srv_rx.read_message(&[0; 4]).expect("valid INIT_CODE + frame") {
                assert!(srv_rx.is_initialized());
                assert_eq!(outcome.error_code, ReadErrorCode::None);
                break srv_rx.last_message().to_vec();
            }
        };

        let hdr = PacketHeader::decode(&pkt_from_client).unwrap();
        assert_eq!(
            (hdr.msg_type, hdr.id, hdr.tick, hdr.keyword),
            (0x020D, 77, 123_456, 0x11 ^ 0xFF)
        );
        assert_eq!(&pkt_from_client[12..20], b"LOGIN_OK");

        let mut srv_tx = ClientNetSession::new_connected();
        let mut rng = W2Rng::new(42);
        let mut reply = [0_u8; 28];
        PacketHeader {
            size: 28,
            keyword: 0,
            checksum: 0,
            msg_type: 0x010A,
            id: 77,
            tick: 0,
        }
        .encode(&mut reply)
        .unwrap();
        reply[12..28].copy_from_slice(b"CNF_ACCOUNT_7662");
        srv_tx.add_message(&mut reply, None, 200_000, &mut rng).unwrap();
        sock.write_all(srv_tx.pending_send_bytes()).unwrap();
    });

    let mut pump = NetPump::connect(server_addr).expect("NetPump connect");
    pump.set_send_keyword_queue(&secret_codes);

    let mut login_pkt = [0_u8; 20];
    PacketHeader {
        size: 20,
        keyword: 0,
        checksum: 0,
        msg_type: 0x020D,
        id: 77,
        tick: 0,
    }
    .encode(&mut login_pkt)
    .unwrap();
    login_pkt[12..20].copy_from_slice(b"LOGIN_OK");
    assert_eq!(pump.queue_packet(&mut login_pkt, 123_456).unwrap(), 20);

    let deadline = Instant::now() + Duration::from_secs(5);
    let (opcode, client_id, payload) = loop {
        let _ = pump.poll().unwrap();
        if let Some(decoded) = pump.read_next_packet() {
            break decoded;
        }
        assert!(Instant::now() < deadline, "timed out waiting for S->C reply");
        thread::sleep(Duration::from_millis(2));
    };

    assert_eq!((opcode, client_id), (0x010A, 77));
    assert_eq!(&payload[12..28], b"CNF_ACCOUNT_7662");
    assert_eq!(pump.checksum_error_count(), 0);
    server_handle.join().expect("mock server thread panicked");
}

#[test]
fn serv_status_parser_clock_sync_and_input_bridge_behave_deterministically() {
    assert_eq!(parse_serv_status_htm("120\n-1\n0\n605\n"), vec![120, -1, 0, 605]);
    assert!(parse_serv_status_htm("<html>offline</html>").is_empty());

    let t0 = Instant::now();
    let mut clock = ClientClock::with_origin(t0);
    clock.sync_server_time_at(50_000, t0 + Duration::from_millis(1_000));
    assert_eq!(clock.server_offset_ms(), 49_000);
    assert_eq!(clock.now_ms_at(t0 + Duration::from_millis(1_250)), 50_250);

    let mut input = InputBridge::new();
    input.on_cursor_moved(100, 200);
    input.on_cursor_moved(115, 190);
    input.on_mouse_wheel(120);
    input.on_mouse_button(MouseButtonId::Left, true);
    assert!(input.on_key_down(VK_CONTROL));
    assert!(input.on_key_down(0xBB));
    assert!(!input.on_key_down(0xBB));
    assert!(input.push_char('ã'));
    assert!(input.push_char('€'));
    assert!(!input.push_char('\n'));

    let snap = input.take_frame_snapshot();
    assert_eq!(
        (snap.cursor_x, snap.cursor_y, snap.mouse_dx, snap.mouse_dy),
        (115, 190, 15, -10)
    );
    assert_eq!(snap.wheel_delta, 120);
    assert!(snap.left_down && snap.left_just_pressed && !snap.left_just_released);
    assert_eq!(snap.typed_cp1252, vec![0xE3, 0x80]);
    assert_eq!(snap.ctrl_accel_cmds, vec![40047]);
}
