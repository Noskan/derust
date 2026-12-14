//! Full loopback TCP E2E gameplay suite mirroring `tools/login_client/LoginClient.cpp` + `control.fifo` + Prometheus.

use std::collections::VecDeque;
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dbsrv::runtime::config::{load_base_mobs, read_config};
use dbsrv::state::DbServerState;
use dbsrv::state::world_handlers::{dispatch_tmsrv_packet, on_tmsrv_accepted};
use dbsrv::storage::{MemoryStore, StorageBackend};
use dbsrv::wire::account_packets::MsgSaveMob;
use dbsrv::wire::opcodes as db_ops;
use dbsrv::wire::{MsgHeader, encode_signal, read_cstr, write_cstr};
use dbsrv_core::protocol::INITCODE;
use dbsrv_core::protocol::account_codec::{decode_item, encode_item};
use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::framer::PacketFramer;
use dbsrv_core::protocol::mob_codec::decode_mob;
use dbsrv_core::protocol::{MAX_SERVER, MOB_SIZE};
use tmsrv::runtime::config::DaemonConfig;
use tmsrv::runtime::server::{DaemonOptions, run_daemon_with_options};
use tmsrv_core::packets::client_packets::{
    MSG_ACCOUNT_LOGIN_SIZE, MSG_ACCOUNT_SECURE_SIZE, MSG_CHARACTER_LOGIN_SIZE, MSG_CREATE_CHARACTER_SIZE,
    MSG_DELETE_CHARACTER_SIZE, MSG_STANDARD_SIZE,
};
use tmsrv_core::packets::item_shop_wire::{MSG_DROP_ITEM_SIZE, MSG_GET_ITEM_SIZE};
use tmsrv_core::packets::item_wire::{MSG_DROP_ITEM_OPCODE, MSG_GET_ITEM_OPCODE};
use tmsrv_core::packets::social_wire::{MSG_MESSAGE_CHAT_OPCODE, MSG_MESSAGE_CHAT_SIZE};
use tmsrv_core::packets::trade_wire::{
    MSG_TRADE_OPCODE, MSG_TRADE_SIZE, MSG_TRADING_ITEM_OPCODE, MSG_TRADING_ITEM_SIZE,
};
use tmsrv_core::packets::use_item_wire::{MSG_USE_ITEM_OPCODE, MSG_USE_ITEM_SIZE};
use tmsrv_core::packets::whisper_wire::{MSG_MESSAGE_WHISPER_OPCODE, MSG_MESSAGE_WHISPER_SIZE};
use tmsrv_core::packets::{DamageEntry, MsgAction, MsgAttack, write_header};
use tmsrv_core::tables::client_message_tables::{
    APP_VERSION, MSG_ACCOUNT_LOGIN_OPCODE, MSG_ACCOUNT_SECURE_CLIENT_OPCODE, MSG_CHARACTER_LOGIN_OPCODE,
    MSG_CHARACTER_LOGOUT_OPCODE, MSG_CREATE_CHARACTER_OPCODE, MSG_DELETE_CHARACTER_OPCODE,
};
use tmsrv_core::tables::db_message_tables::{
    MSG_CNF_ACCOUNT_LOGIN_OPCODE, MSG_CNF_CHARACTER_LOGIN_OPCODE, MSG_CNF_CHARACTER_LOGOUT_OPCODE,
    MSG_CNF_DELETE_CHARACTER_OPCODE, MSG_CNF_NEW_CHARACTER_OPCODE,
};
use tmsrv_core::tables::spawn_tables::ITEM_PLACE_CARRY;
use tmsrv_core::tables::{
    MSG_ACTION_OPCODE, MSG_ATTACK_ONE_OPCODE, MSG_CNF_MOB_KILL_OPCODE, MSG_CREATE_MOB_OPCODE, MSG_MESSAGE_PANEL_OPCODE,
};

fn put_u16(b: &mut [u8], off: usize, v: u16) {
    b[off..off + 2].copy_from_slice(&v.to_le_bytes());
}

fn put_i32(b: &mut [u8], off: usize, v: i32) {
    b[off..off + 4].copy_from_slice(&v.to_le_bytes());
}
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

fn repo_game_tree() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/linux/game-tree")
}

fn copy_dir_recursive(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("mkdir");
    for entry in fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("entry");
        let target = dst.join(entry.file_name());
        if entry.file_type().expect("type").is_dir() {
            copy_dir_recursive(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("copy");
        }
    }
}

fn setup_e2e_tree(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("tmsrv_e2e_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    copy_dir_recursive(&repo_game_tree(), &root);
    fs::write(root.join("Common/serverlist.txt"), "0 0 127.0.0.1\n0 1 127.0.0.1\n").unwrap();
    fs::write(root.join("TMSRV/Run/localip.txt"), "127.0.0.1\n").unwrap();
    let cfg_path = root.join("TMSRV/Run/gameconfig.txt");
    let cfg_txt = fs::read_to_string(&cfg_path).unwrap();
    let updated = cfg_txt
        .replace("DropItem\t0", "DropItem\t1")
        .replace("DropItem 0", "DropItem 1");
    fs::write(cfg_path, updated).unwrap();
    root
}

type HandoffLog = Arc<Mutex<Vec<(String, i32)>>>;

async fn start_loopback_dbsrv(db_run: &Path) -> (u16, oneshot::Sender<()>) {
    start_loopback_dbsrv_with_observer(db_run, None).await
}

async fn start_loopback_dbsrv_with_observer(
    db_run: &Path,
    handoff_log: Option<HandoffLog>,
) -> (u16, oneshot::Sender<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let base_mobs = load_base_mobs(db_run).expect("BaseMob");
    let config = read_config(db_run).expect("DBSrv Config.txt");
    let (stop_tx, mut stop_rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        let mut state = DbServerState::new(0, [127, 0, 0, 1]);
        state.base_mobs = base_mobs;
        state.config = config;
        state.server_list = vec![std::array::from_fn(|i| {
            if i <= 1 { "127.0.0.1".to_string() } else { String::new() }
        })];

        let mut mem = MemoryStore::default();
        mem.create_account("ALICE1", "pass123", None);
        mem.create_account("BOB002", "pass123", None);
        let mut store = StorageBackend::Memory(mem);

        let accepted = tokio::select! {
            res = listener.accept() => res,
            _ = &mut stop_rx => return,
        };
        let Ok((stream, _)) = accepted else {
            return;
        };
        let _ = stream.set_nodelay(true);
        let (mut rd, mut wr) = stream.into_split();
        let mut rx_framer = PacketFramer::new();
        let mut tx_framer = PacketFramer::new();
        tx_framer.set_max_send_buffer(4 * 1024 * 1024);
        on_tmsrv_accepted(&mut state, 0);
        let mut seq = 0u8;
        let mut buf = [0u8; 8192];

        loop {
            while let Some(pkt) = state.outbox.pop_front() {
                if pkt.conn < MAX_SERVER {
                    seq = seq.wrapping_add(1);
                    let mut p = pkt.payload;
                    let _ = tx_framer.queue_message(&mut p, seq, 0);
                    while !tx_framer.pending_send().is_empty() {
                        let c = tx_framer.pending_send().to_vec();
                        if wr.write_all(&c).await.is_err() {
                            return;
                        }
                        tx_framer.consume_send(c.len());
                    }
                }
            }
            tokio::select! {
                _ = &mut stop_rx => break,
                res = rd.read(&mut buf) => {
                    let Ok(n) = res else { break };
                    if n == 0 || rx_framer.push_recv_bytes(&buf[..n]).is_err() {
                        break;
                    }
                    while let Ok(Some((_, raw))) = rx_framer.pop_message() {
                        let msg = raw.to_vec();
                        if let Some(obs) = &handoff_log
                            && let Ok(hdr) = MsgHeader::decode(&msg)
                            && (hdr.kind == db_ops::DB_SAVE_MOB || hdr.kind == db_ops::DB_SAVING_QUIT)
                            && let Ok(sm) = MsgSaveMob::decode(&msg)
                        {
                            let acc = read_cstr(&sm.account_name).to_owned();
                            obs.lock().unwrap().push((acc, sm.handoff_count));
                        }
                        if let Ok(hdr) = MsgHeader::decode(&msg)
                            && hdr.kind == db_ops::DB_ACCOUNT_LOGIN
                            && msg.len() >= 44
                            && read_cstr(&msg[28..44]).eq_ignore_ascii_case("BANNED1")
                        {
                            let sig = encode_signal(db_ops::DB_ACCOUNT_LOGIN_FAIL_BLOCK, hdr.id, &[0]);
                            state.outbox.push_back(dbsrv::state::OutPacket { conn: 0, payload: sig });
                            continue;
                        }
                        dispatch_tmsrv_packet(&mut state, &mut store, 0, &msg).await;
                    }
                }
            }
        }
    });

    (port, stop_tx)
}

struct TestClient {
    rd: OwnedReadHalf,
    wr: OwnedWriteHalf,
    rx_framer: PacketFramer,
    tx_framer: PacketFramer,
    seq: u8,
    queued: VecDeque<Vec<u8>>,
    pub client_id: u16,
    pub tick: u32,
    tick_anchor: tokio::time::Instant,
    base_tick: u32,
}

impl TestClient {
    async fn connect(port: u16) -> Self {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let _ = stream.set_nodelay(true);
        let (rd, mut wr) = stream.into_split();
        wr.write_all(&INITCODE.to_le_bytes()).await.unwrap();
        let mut rx_framer = PacketFramer::new();
        rx_framer.mark_initialized();
        let tx_framer = PacketFramer::new();
        Self {
            rd,
            wr,
            rx_framer,
            tx_framer,
            seq: 0,
            queued: VecDeque::new(),
            client_id: 0,
            tick: 100_500,
            tick_anchor: tokio::time::Instant::now(),
            base_tick: 100_500,
        }
    }

    fn sync_server_tick(&mut self, srv_tick: u32) {
        self.base_tick = srv_tick;
        self.tick_anchor = tokio::time::Instant::now();
        self.tick = srv_tick;
    }

    async fn send(&mut self, plain: &[u8]) {
        let mut buf = plain.to_vec();
        self.seq = self.seq.wrapping_add(1);
        let elapsed = u32::try_from(self.tick_anchor.elapsed().as_millis()).unwrap_or(0);
        self.tick = self.base_tick.wrapping_add(elapsed);
        self.tx_framer.queue_message(&mut buf, self.seq, self.tick).unwrap();
        while !self.tx_framer.pending_send().is_empty() {
            let chunk = self.tx_framer.pending_send().to_vec();
            self.wr.write_all(&chunk).await.unwrap();
            self.tx_framer.consume_send(chunk.len());
        }
        self.wr.flush().await.unwrap();
    }

    async fn next_packet(&mut self, timeout_ms: u64) -> Option<Vec<u8>> {
        if let Some(p) = self.queued.pop_front() {
            return Some(p);
        }
        let mut buf = [0u8; 8192];
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
        loop {
            match tokio::time::timeout_at(deadline, self.rd.read(&mut buf)).await {
                Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return None,
                Ok(Ok(n)) => {
                    if self.rx_framer.push_recv_bytes(&buf[..n]).is_err() {
                        return None;
                    }
                    while let Ok(Some((_, msg))) = self.rx_framer.pop_message() {
                        self.queued.push_back(msg.to_vec());
                    }
                    if let Some(p) = self.queued.pop_front() {
                        return Some(p);
                    }
                }
            }
        }
    }

    async fn wait_matching<F>(&mut self, opcode: i16, timeout_ms: u64, pred: F) -> Option<Vec<u8>>
    where
        F: Fn(&[u8]) -> bool,
    {
        let deadline = tokio::time::Instant::now() + Duration::from_millis(timeout_ms);
        let mut skipped = Vec::new();
        while let Some(rem) = deadline.checked_duration_since(tokio::time::Instant::now()) {
            let Some(pkt) = self.next_packet(rem.as_millis() as u64).await else {
                break;
            };
            if pkt.len() >= 12 && i16::from_le_bytes([pkt[4], pkt[5]]) == opcode && pred(&pkt) {
                for s in skipped.into_iter().rev() {
                    self.queued.push_front(s);
                }
                return Some(pkt);
            }
            skipped.push(pkt);
        }
        for s in skipped.into_iter().rev() {
            self.queued.push_front(s);
        }
        None
    }

    async fn wait_opcode(&mut self, opcode: i16, timeout_ms: u64) -> Option<Vec<u8>> {
        self.wait_matching(opcode, timeout_ms, |_| true).await
    }

    fn take_matching_buffered<F>(&mut self, opcode: i16, pred: F) -> Vec<Vec<u8>>
    where
        F: Fn(&[u8]) -> bool,
    {
        let mut kept = VecDeque::new();
        let mut matched = Vec::new();
        while let Some(pkt) = self.queued.pop_front() {
            if pkt.len() >= 12 && i16::from_le_bytes([pkt[4], pkt[5]]) == opcode && pred(&pkt) {
                matched.push(pkt);
            } else {
                kept.push_back(pkt);
            }
        }
        self.queued = kept;
        matched
    }
}

fn pkt_account_login(acc: &str, pass: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_ACCOUNT_LOGIN_SIZE];
    write_header(
        &mut b,
        MSG_ACCOUNT_LOGIN_SIZE as u16,
        MSG_ACCOUNT_LOGIN_OPCODE,
        0,
        100_000,
    );
    let pb = write_cstr::<12>(pass.as_bytes());
    b[12..24].copy_from_slice(&pb);
    let ab = write_cstr::<16>(acc.as_bytes());
    b[28..44].copy_from_slice(&ab);
    put_i32(&mut b, 96, APP_VERSION);
    b
}

fn pkt_numeric(id: u16, code: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_ACCOUNT_SECURE_SIZE];
    write_header(
        &mut b,
        MSG_ACCOUNT_SECURE_SIZE as u16,
        MSG_ACCOUNT_SECURE_CLIENT_OPCODE,
        id as i16,
        100_050,
    );
    let cb = write_cstr::<8>(code.as_bytes());
    b[12..20].copy_from_slice(&cb);
    b
}

fn pkt_create_char(id: u16, slot: i32, name: &str, cls: i32) -> Vec<u8> {
    let mut b = vec![0u8; MSG_CREATE_CHARACTER_SIZE];
    write_header(
        &mut b,
        MSG_CREATE_CHARACTER_SIZE as u16,
        MSG_CREATE_CHARACTER_OPCODE,
        id as i16,
        100_100,
    );
    put_i32(&mut b, 12, slot);
    let nb = write_cstr::<16>(name.as_bytes());
    b[16..32].copy_from_slice(&nb);
    put_i32(&mut b, 32, cls);
    b
}

fn pkt_delete_char(id: u16, slot: i32, name: &str, pass: &str) -> Vec<u8> {
    let mut b = vec![0u8; MSG_DELETE_CHARACTER_SIZE];
    write_header(
        &mut b,
        MSG_DELETE_CHARACTER_SIZE as u16,
        MSG_DELETE_CHARACTER_OPCODE,
        id as i16,
        100_150,
    );
    put_i32(&mut b, 12, slot);
    b[16..32].copy_from_slice(&write_cstr::<16>(name.as_bytes()));
    b[32..48].copy_from_slice(&write_cstr::<16>(pass.as_bytes()));
    b
}

fn pkt_char_login(id: u16, slot: i32) -> Vec<u8> {
    let mut b = vec![0u8; MSG_CHARACTER_LOGIN_SIZE];
    write_header(
        &mut b,
        MSG_CHARACTER_LOGIN_SIZE as u16,
        MSG_CHARACTER_LOGIN_OPCODE,
        id as i16,
        100_200,
    );
    put_i32(&mut b, 12, slot);
    b
}

fn pkt_whisper(id: u16, cmd: &str, text: &str, tick: u32) -> Vec<u8> {
    let mut b = vec![0u8; MSG_MESSAGE_WHISPER_SIZE];
    write_header(
        &mut b,
        MSG_MESSAGE_WHISPER_SIZE as u16,
        MSG_MESSAGE_WHISPER_OPCODE,
        id as i16,
        tick,
    );
    b[12..28].copy_from_slice(&write_cstr::<16>(cmd.as_bytes()));
    let tb = write_cstr::<96>(text.as_bytes());
    b[28..124].copy_from_slice(&tb);
    b
}

async fn login_and_enter(
    cli: &mut TestClient,
    acc: &str,
    char_name: &str,
    cls: i32,
    delete_test: bool,
) -> (i16, i16, Mob) {
    cli.send(&pkt_account_login(acc, "pass123")).await;
    let cnf = cli
        .wait_opcode(MSG_CNF_ACCOUNT_LOGIN_OPCODE, 4000)
        .await
        .expect("0x10A");
    assert_eq!(cnf.len(), 1928);

    cli.send(&pkt_numeric(0, "123456")).await;
    cli.wait_opcode(MSG_ACCOUNT_SECURE_CLIENT_OPCODE, 3000)
        .await
        .expect("0xFDE echo");

    cli.send(&pkt_create_char(0, 0, char_name, cls)).await;
    cli.wait_opcode(MSG_CNF_NEW_CHARACTER_OPCODE, 3000)
        .await
        .expect("0x110");

    if delete_test {
        let tmp = format!("{char_name}Del");
        cli.send(&pkt_create_char(0, 1, &tmp, cls)).await;
        cli.wait_opcode(MSG_CNF_NEW_CHARACTER_OPCODE, 3000)
            .await
            .expect("0x110 slot 1");
        cli.send(&pkt_delete_char(0, 1, &tmp, "pass123")).await;
        cli.wait_opcode(MSG_CNF_DELETE_CHARACTER_OPCODE, 3000)
            .await
            .expect("0x112");
    }

    cli.send(&pkt_char_login(0, 0)).await;
    let cnf_char = cli
        .wait_opcode(MSG_CNF_CHARACTER_LOGIN_OPCODE, 4000)
        .await
        .expect("0x114");
    assert_eq!(cnf_char.len(), 1712);
    let srv_tick = u32::from_le_bytes(cnf_char[8..12].try_into().unwrap());
    assert!(
        srv_tick >= 100_000,
        "0x114 Header.Tick must carry live server tick: {srv_tick}"
    );
    cli.sync_server_tick(srv_tick);
    let px = i16::from_le_bytes([cnf_char[12], cnf_char[13]]);
    let py = i16::from_le_bytes([cnf_char[14], cnf_char[15]]);
    let mob = decode_mob(&cnf_char[16..16 + MOB_SIZE]);
    cli.client_id = u16::from_le_bytes([cnf_char[1042], cnf_char[1043]]);
    assert!(cli.client_id > 0);
    (px, py, mob)
}

#[tokio::test]
async fn e2e_loginclient_flow_banned_control_and_metrics() {
    let root = setup_e2e_tree("full");
    let db_run = root.join("DBSRV/Run");
    let tm_run = root.join("TMSRV/Run");
    let metrics_dir = root.join("metrics");

    let (db_port, db_stop) = start_loopback_dbsrv(&db_run).await;
    let (ready_tx, ready_rx) = oneshot::channel();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let cfg = DaemonConfig {
        run_dir: tm_run.clone(),
        metrics_dir: Some(metrics_dir.clone()),
        proxy_protocol: false,
    };
    let opts = DaemonOptions {
        bind_ip: Some(Ipv4Addr::LOCALHOST),
        game_port: Some(0),
        db_override: Some(("127.0.0.1".to_owned(), db_port)),
        ready_tx: Some(ready_tx),
        shutdown_rx: Some(shutdown_rx),
    };
    let daemon_task = tokio::spawn(run_daemon_with_options(cfg, opts));
    let tm_port = tokio::time::timeout(Duration::from_secs(10), ready_rx)
        .await
        .expect("tmsrv ready timeout")
        .expect("tmsrv booted");

    // 1..5: Login + Numeric + Char Create/Delete + Enter World for A and B
    let mut ca = TestClient::connect(tm_port).await;
    let (mut ax, mut ay, mut mob_a) = login_and_enter(&mut ca, "ALICE1", "AliceA", 0, true).await;
    let mut cb = TestClient::connect(tm_port).await;
    let (bx, by, mob_b) = login_and_enter(&mut cb, "BOB002", "BobB", 1, false).await;

    // 6. Mutual 0x364 CreateMob spawn visibility
    let bid = cb.client_id;
    let aid = ca.client_id;
    let seen_b = ca
        .wait_matching(MSG_CREATE_MOB_OPCODE, 3000, |p| {
            u16::from_le_bytes([p[16], p[17]]) == bid
        })
        .await
        .expect("A must see B spawn 0x364");
    assert_eq!(seen_b.len(), 232);
    let seen_a = cb
        .wait_matching(MSG_CREATE_MOB_OPCODE, 3000, |p| {
            u16::from_le_bytes([p[16], p[17]]) == aid
        })
        .await
        .expect("B must see A spawn 0x364");
    assert_eq!(seen_a.len(), 232);

    // 7. Chat 0x333 from A reaches B
    let mut chat = vec![0u8; MSG_MESSAGE_CHAT_SIZE];
    write_header(
        &mut chat,
        MSG_MESSAGE_CHAT_SIZE as u16,
        MSG_MESSAGE_CHAT_OPCODE,
        aid as i16,
        ca.tick,
    );
    chat[12..108].copy_from_slice(&write_cstr::<96>(b"ola wyd rust"));
    ca.send(&chat).await;
    let got_chat = cb
        .wait_matching(MSG_MESSAGE_CHAT_OPCODE, 2000, |p| p[6..8] == aid.to_le_bytes())
        .await
        .expect("0x333 on B");
    assert!(read_cstr(&got_chat[12..108]).contains("ola wyd rust"));

    // 8. Walk into B's cell redirects, walk to free cell succeeds
    let act_blocked = MsgAction {
        id: aid as i16,
        client_tick: ca.tick + 1100,
        pos_x: ax,
        pos_y: ay,
        effect: 0,
        speed: i32::from(mob_a.current_score.attack_run & 0x0F),
        route: [0; 24],
        target_x: bx,
        target_y: by,
    };
    tokio::time::sleep(Duration::from_millis(950)).await;
    ca.send(&act_blocked.encode(MSG_ACTION_OPCODE)).await;
    let redir = ca
        .wait_matching(MSG_ACTION_OPCODE, 2500, |p| p[6..8] == aid.to_le_bytes())
        .await
        .expect("0x36C redirect");
    let rx = i16::from_le_bytes([redir[48], redir[49]]);
    let ry = i16::from_le_bytes([redir[50], redir[51]]);
    assert_ne!((rx, ry), (bx, by));
    ax = rx;
    ay = ry;

    // 9. Drop potion Carry[1] -> 0x175 + 0x26E
    let potion_idx = mob_a.carry[1].index;
    assert!(potion_idx > 0);
    let mut drop_p = vec![0u8; MSG_DROP_ITEM_SIZE];
    write_header(
        &mut drop_p,
        MSG_DROP_ITEM_SIZE as u16,
        MSG_DROP_ITEM_OPCODE,
        aid as i16,
        ca.tick,
    );
    put_i32(&mut drop_p, 12, ITEM_PLACE_CARRY);
    put_i32(&mut drop_p, 16, 1);
    put_u16(&mut drop_p, 24, ax as u16);
    put_u16(&mut drop_p, 26, ay as u16);
    ca.send(&drop_p).await;
    ca.wait_opcode(0x175, 2500).await.expect("0x175 CnfDropItem");
    let created = ca.wait_opcode(0x26E, 2500).await.expect("0x26E CreateItem");
    let ground_item_id = u16::from_le_bytes([created[16], created[17]]);
    let gx = u16::from_le_bytes([created[12], created[13]]);
    let gy = u16::from_le_bytes([created[14], created[15]]);
    assert!(ground_item_id > 10_000);
    cb.wait_matching(0x26E, 2500, |p| u16::from_le_bytes([p[16], p[17]]) == ground_item_id)
        .await
        .expect("B sees dropped item 0x26E");

    // 10. Pickup to Carry[5] -> 0x171 + 0x182 + 0x16F
    let mut get_p = vec![0u8; MSG_GET_ITEM_SIZE];
    write_header(
        &mut get_p,
        MSG_GET_ITEM_SIZE as u16,
        MSG_GET_ITEM_OPCODE,
        aid as i16,
        ca.tick,
    );
    put_i32(&mut get_p, 12, ITEM_PLACE_CARRY);
    put_i32(&mut get_p, 16, 5);
    put_u16(&mut get_p, 20, ground_item_id);
    put_u16(&mut get_p, 22, gx);
    put_u16(&mut get_p, 24, gy);
    ca.send(&get_p).await;
    ca.wait_opcode(0x171, 2500).await.expect("0x171 CnfGetItem");
    ca.wait_opcode(0x182, 2500).await.expect("0x182 SendItem");
    cb.wait_matching(0x16F, 2500, |p| {
        i32::from_le_bytes(p[12..16].try_into().unwrap()) == i32::from(ground_item_id)
    })
    .await
    .expect("B sees ground item removed 0x16F");

    // 11. Swap item Carry[5] -> Carry[7] (while Carry[35] fails)
    for (dst, src) in [(35i8, 5i8), (7, 5)] {
        let mut sw = vec![0u8; MSG_TRADING_ITEM_SIZE];
        write_header(
            &mut sw,
            MSG_TRADING_ITEM_SIZE as u16,
            MSG_TRADING_ITEM_OPCODE,
            aid as i16,
            ca.tick,
        );
        sw[12] = ITEM_PLACE_CARRY as u8;
        sw[13] = dst as u8;
        sw[14] = ITEM_PLACE_CARRY as u8;
        sw[15] = src as u8;
        ca.send(&sw).await;
    }
    let sw_r = ca.wait_opcode(MSG_TRADING_ITEM_OPCODE, 2500).await.expect("0x376 echo");
    assert_eq!(sw_r[13], 7);

    // 12. Use potion Carry[7] -> 0x181 SetHpMp
    let mut use_p = vec![0u8; MSG_USE_ITEM_SIZE];
    write_header(
        &mut use_p,
        MSG_USE_ITEM_SIZE as u16,
        MSG_USE_ITEM_OPCODE,
        aid as i16,
        ca.tick,
    );
    put_i32(&mut use_p, 12, ITEM_PLACE_CARRY);
    put_i32(&mut use_p, 16, 7);
    put_u16(&mut use_p, 28, ax as u16);
    put_u16(&mut use_p, 30, ay as u16);
    ca.send(&use_p).await;
    ca.wait_opcode(0x181, 2500).await.expect("0x181 SetHpMp");

    // 13. Char logout -> 0x116 + 0x165 & relogin preserves Carry[7]
    let mut lo = vec![0u8; MSG_STANDARD_SIZE];
    write_header(
        &mut lo,
        MSG_STANDARD_SIZE as u16,
        MSG_CHARACTER_LOGOUT_OPCODE,
        aid as i16,
        ca.tick,
    );
    ca.send(&lo).await;
    ca.wait_opcode(MSG_CNF_CHARACTER_LOGOUT_OPCODE, 2500)
        .await
        .expect("0x116");
    cb.wait_matching(0x165, 2500, |p| p[6..8] == aid.to_le_bytes())
        .await
        .expect("0x165 on B");

    ca.send(&pkt_char_login(ca.client_id, 0)).await;
    let cnf2 = ca
        .wait_opcode(MSG_CNF_CHARACTER_LOGIN_OPCODE, 4000)
        .await
        .expect("relogin 0x114");
    let mob_a2 = decode_mob(&cnf2[16..16 + MOB_SIZE]);
    ax = i16::from_le_bytes([cnf2[12], cnf2[13]]);
    ay = i16::from_le_bytes([cnf2[14], cnf2[15]]);
    mob_a = mob_a2;
    let aid = u16::from_le_bytes([cnf2[1042], cnf2[1043]]);
    ca.client_id = aid;
    assert_eq!(mob_a.carry[1].index, 0);
    assert_eq!(mob_a.carry[7].index, potion_idx);

    // 14. /day whisper "!#11  2" + attack nearby spawned NPC mob if visible
    ca.send(&pkt_whisper(aid, "day", "", ca.tick)).await;
    let day_p = ca
        .wait_opcode(MSG_MESSAGE_PANEL_OPCODE, 2500)
        .await
        .expect("/day panel");
    assert!(read_cstr(&day_p[12..140]).starts_with("!#11  2"));

    let _ = ca.next_packet(200).await;
    let is_porco = |p: &[u8]| {
        let mid = u16::from_le_bytes([p[16], p[17]]);
        usize::from(mid) >= 1000 && read_cstr(&p[18..34]).contains("Porco")
    };
    let mobs_364 = ca.take_matching_buffered(MSG_CREATE_MOB_OPCODE, is_porco);
    let m_pkt = match mobs_364.into_iter().min_by_key(|p| {
        let mx = i16::from_le_bytes([p[12], p[13]]);
        let my = i16::from_le_bytes([p[14], p[15]]);
        (mx - ax).abs() + (my - ay).abs()
    }) {
        Some(pkt) => pkt,
        None => ca
            .wait_matching(MSG_CREATE_MOB_OPCODE, 25_000, is_porco)
            .await
            .expect("Porco spawned in Armia AOI by ProcessMinTimer"),
    };
    let m_id = u16::from_le_bytes([m_pkt[16], m_pkt[17]]);
    let mut mx = i16::from_le_bytes([m_pkt[12], m_pkt[13]]);
    let mut my = i16::from_le_bytes([m_pkt[14], m_pkt[15]]);
    let mut killed = false;
    for _ in 0..30 {
        while ca.next_packet(30).await.is_some() {}
        for mv in ca.take_matching_buffered(MSG_ACTION_OPCODE, |p| p[6..8] == m_id.to_le_bytes()) {
            mx = i16::from_le_bytes([mv[48], mv[49]]);
            my = i16::from_le_bytes([mv[50], mv[51]]);
        }
        for mv in ca.take_matching_buffered(MSG_ACTION_OPCODE, |p| p[6..8] == aid.to_le_bytes()) {
            ax = i16::from_le_bytes([mv[48], mv[49]]);
            ay = i16::from_le_bytes([mv[50], mv[51]]);
        }
        if !ca
            .take_matching_buffered(MSG_CNF_MOB_KILL_OPCODE, |p| u16::from_le_bytes([p[16], p[17]]) == m_id)
            .is_empty()
        {
            killed = true;
            break;
        }
        if (ax - mx).abs() > 1 || (ay - my).abs() > 1 {
            let goal_x = mx + if ax >= mx { 1 } else { -1 };
            let dx = (goal_x - ax).clamp(-4, 4);
            let dy = (my - ay).clamp(-4, 4);
            tokio::time::sleep(Duration::from_millis(950)).await;
            let walk = MsgAction {
                id: aid as i16,
                client_tick: ca.tick,
                pos_x: ax,
                pos_y: ay,
                effect: 0,
                speed: i32::from(mob_a.current_score.attack_run & 0x0F),
                route: [0; 24],
                target_x: ax + dx,
                target_y: ay + dy,
            };
            ca.send(&walk.encode(MSG_ACTION_OPCODE)).await;
            ax += dx;
            ay += dy;
            continue;
        }
        tokio::time::sleep(Duration::from_millis(1050)).await;
        let mut atk = MsgAttack {
            id: aid as i16,
            client_tick: ca.tick,
            pos_x: ax as u16,
            pos_y: ay as u16,
            target_x: mx as u16,
            target_y: my as u16,
            attacker_id: aid,
            motion: 4,
            skill_index: -1,
            ..MsgAttack::default()
        };
        atk.dam[0] = DamageEntry {
            target_id: m_id,
            damage: -2,
        };
        ca.send(&atk.encode_one(MSG_ATTACK_ONE_OPCODE)).await;
        if ca
            .wait_matching(MSG_CNF_MOB_KILL_OPCODE, 600, |p| {
                u16::from_le_bytes([p[16], p[17]]) == m_id
            })
            .await
            .is_some()
        {
            killed = true;
            break;
        }
    }
    assert!(
        killed,
        "Porco (id={m_id}) was not killed via 0x39D -> 0x338 (A={ax},{ay} Porco={mx},{my})"
    );

    // 15. 2-player P2P Trade swapping Carry[0] weapons -> 0x185
    let weap_a = mob_a.carry[0];
    let weap_b = mob_b.carry[0];
    assert!(weap_a.index > 0 && weap_b.index > 0 && weap_a.index != weap_b.index);
    let make_trade = |my_id: u16, opp_id: u16, it: dbsrv_core::protocol::types::Item, check: u8, tick: u32| {
        let mut buf = vec![0u8; MSG_TRADE_SIZE];
        write_header(&mut buf, MSG_TRADE_SIZE as u16, MSG_TRADE_OPCODE, my_id as i16, tick);
        encode_item(&it, &mut buf[12..20]);
        buf[132..147].fill(0xFF);
        buf[132] = 0;
        buf[152] = check;
        put_u16(&mut buf, 154, opp_id);
        buf
    };
    let t_a0 = make_trade(aid, bid, weap_a, 0, ca.tick);
    let t_b0 = make_trade(bid, aid, weap_b, 0, cb.tick);
    ca.send(&t_a0).await;
    cb.wait_opcode(MSG_TRADE_OPCODE, 2500).await.expect("B trade offer");
    cb.send(&t_b0).await;
    ca.wait_opcode(MSG_TRADE_OPCODE, 2500).await.expect("A trade offer");
    ca.send(&make_trade(aid, bid, weap_a, 1, ca.tick + 10)).await;
    cb.wait_opcode(MSG_TRADE_OPCODE, 2500).await.expect("B sees A confirm");
    cb.send(&make_trade(bid, aid, weap_b, 1, cb.tick + 10)).await;
    let ca_carry = ca.wait_opcode(0x185, 2500).await.expect("A 0x185 post-trade");
    let cb_carry = cb.wait_opcode(0x185, 2500).await.expect("B 0x185 post-trade");
    let dec_a: Vec<_> = (0..64)
        .map(|i| decode_item(&ca_carry[12 + i * 8..20 + i * 8]))
        .collect();
    let dec_b: Vec<_> = (0..64)
        .map(|i| decode_item(&cb_carry[12 + i * 8..20 + i * 8]))
        .collect();
    assert!(dec_a.iter().any(|i| i.index == weap_b.index));
    assert!(dec_b.iter().any(|i| i.index == weap_a.index));

    // 17. /bug whisper report
    ca.send(&pkt_whisper(aid, "bug", "teste automatizado e2e", ca.tick))
        .await;
    let bug_ok = ca
        .wait_opcode(MSG_MESSAGE_PANEL_OPCODE, 2500)
        .await
        .expect("/bug panel");
    assert!(!read_cstr(&bug_ok[12..140]).is_empty());

    // Banned account login rejection -> 0x101 panel + disconnect without 0x10A
    let mut cc = TestClient::connect(tm_port).await;
    cc.send(&pkt_account_login("BANNED1", "pass123")).await;
    assert!(cc.wait_opcode(MSG_MESSAGE_PANEL_OPCODE, 3000).await.is_some());
    assert!(cc.wait_opcode(MSG_CNF_ACCOUNT_LOGIN_OPCODE, 400).await.is_none());

    // control.fifo + metrics + clean shutdown
    let fifo = tm_run.join("control.fifo");
    assert!(fifo.exists(), "control.fifo must exist");
    let mut f = fs::OpenOptions::new().write(true).open(&fifo).unwrap();
    use std::io::Write as _;
    writeln!(f, "readgameconfig").unwrap();
    drop(f);
    tokio::time::sleep(Duration::from_millis(150)).await;

    let _ = shutdown_tx.send(());
    daemon_task.await.unwrap().expect("clean daemon shutdown");
    let _ = db_stop.send(());

    let tm_log_files: Vec<_> = fs::read_dir(tm_run.join("Log"))
        .unwrap()
        .filter_map(|e| e.ok())
        .collect();
    assert!(
        tm_log_files
            .iter()
            .any(|e| e.file_name().to_string_lossy().starts_with("TM_")),
        "expected Log/TM_*.txt log file"
    );
    let log_text: String = tm_log_files
        .into_iter()
        .map(|e| String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned())
        .collect();
    assert!(log_text.contains("sys,start server"));
    assert!(log_text.contains("etc,bug report teste automatizado e2e"));

    let prom = fs::read_to_string(metrics_dir.join("w2_tmsrv.prom")).unwrap();
    assert!(prom.contains("w2_tmsrv_bug_reports_total 1"));
    assert!(prom.contains("w2_tmsrv_dbsrv_connected 1"));
    assert!(
        !prom.contains("sem_handler"),
        "unexpected sem_handler in w2_tmsrv.prom:\n{prom}"
    );

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn e2e_w2dupe_hook_gating_and_handoff_wire() {
    let root = setup_e2e_tree("w2dupe");
    let db_run = root.join("DBSRV/Run");
    let tm_run = root.join("TMSRV/Run");
    let metrics_dir = root.join("metrics");
    let handoffs: HandoffLog = Arc::new(Mutex::new(Vec::new()));

    let (db_port, db_stop) = start_loopback_dbsrv_with_observer(&db_run, Some(Arc::clone(&handoffs))).await;
    let (ready_tx, ready_rx) = oneshot::channel();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let cfg = DaemonConfig {
        run_dir: tm_run.clone(),
        metrics_dir: Some(metrics_dir.clone()),
        proxy_protocol: false,
    };
    let opts = DaemonOptions {
        bind_ip: Some(Ipv4Addr::LOCALHOST),
        game_port: Some(0),
        db_override: Some(("127.0.0.1".into(), db_port)),
        ready_tx: Some(ready_tx),
        shutdown_rx: Some(shutdown_rx),
    };
    let daemon_task = tokio::spawn(run_daemon_with_options(cfg, opts));
    let tm_port = tokio::time::timeout(Duration::from_secs(10), ready_rx)
        .await
        .expect("ready timeout")
        .expect("ready recv");

    let mut ca = TestClient::connect(tm_port).await;
    let (_, _, mob_a) = login_and_enter(&mut ca, "ALICE1", "DupeA", 1, false).await;
    let aid = ca.client_id;
    let mut cb = TestClient::connect(tm_port).await;
    let (_, _, _) = login_and_enter(&mut cb, "BOB002", "DupeB", 2, false).await;
    let bid = cb.client_id;

    let potion = mob_a.carry[1];
    assert_eq!(potion.index, 400, "expected Healing_Potion(S) in Carry[1]");

    // Send /w2dupe whisper and verify feature-gated response.
    ca.send(&pkt_whisper(aid, "w2dupe", "", ca.tick)).await;
    let hook_reply = ca
        .wait_matching(MSG_MESSAGE_PANEL_OPCODE, 600, |p| read_cstr(&p[12..140]) == "w2dupe")
        .await;
    if cfg!(feature = "test-hooks") {
        assert!(
            hook_reply.is_some(),
            "/w2dupe must reply 'w2dupe' with --features test-hooks"
        );
    } else {
        assert!(
            hook_reply.is_none(),
            "/w2dupe must be disabled without --features test-hooks"
        );
    }

    // One-way trade: Alice gives Carry[1] potion to Bob (Bob offers nothing).
    let make_offer =
        |my_id: u16, opp_id: u16, item_slot: Option<(u8, dbsrv_core::protocol::types::Item)>, check: u8, tick: u32| {
            let mut buf = vec![0u8; MSG_TRADE_SIZE];
            write_header(&mut buf, MSG_TRADE_SIZE as u16, MSG_TRADE_OPCODE, my_id as i16, tick);
            buf[132..147].fill(0xFF);
            if let Some((slot, it)) = item_slot {
                encode_item(&it, &mut buf[12..20]);
                buf[132] = slot;
            }
            buf[152] = check;
            put_u16(&mut buf, 154, opp_id);
            buf
        };
    ca.send(&make_offer(aid, bid, Some((1, potion)), 0, ca.tick)).await;
    cb.wait_opcode(MSG_TRADE_OPCODE, 2500).await.expect("B trade offer");
    cb.send(&make_offer(bid, aid, None, 0, cb.tick)).await;
    ca.wait_opcode(MSG_TRADE_OPCODE, 2500).await.expect("A trade offer");
    ca.send(&make_offer(aid, bid, Some((1, potion)), 1, ca.tick + 10)).await;
    cb.wait_opcode(MSG_TRADE_OPCODE, 2500).await.expect("B sees A confirm");
    cb.send(&make_offer(bid, aid, None, 1, cb.tick + 10)).await;

    let ca_carry = ca.wait_opcode(0x185, 2500).await.expect("A 0x185 post-trade");
    let cb_carry = cb.wait_opcode(0x185, 2500).await.expect("B 0x185 post-trade");
    let dec_a: Vec<_> = (0..64)
        .map(|i| decode_item(&ca_carry[12 + i * 8..20 + i * 8]))
        .collect();
    let dec_b: Vec<_> = (0..64)
        .map(|i| decode_item(&cb_carry[12 + i * 8..20 + i * 8]))
        .collect();
    let b_potions = dec_b.iter().filter(|i| i.index == 400).count();
    let a_has_potion = dec_a.iter().any(|i| i.index == 400);
    assert!(b_potions >= 2, "Bob must hold his own potion + Alice's traded potion");
    if cfg!(feature = "test-hooks") {
        assert!(
            a_has_potion,
            "Alice must keep duplicate potion under --features test-hooks"
        );
    } else {
        assert!(
            !a_has_potion,
            "Alice must NOT keep duplicate potion without --features test-hooks"
        );
    }

    tokio::time::sleep(Duration::from_millis(200)).await;
    let _ = shutdown_tx.send(());
    daemon_task.await.unwrap().expect("clean daemon shutdown");
    let _ = db_stop.send(());

    let seen_handoffs = handoffs.lock().unwrap().clone();
    assert!(
        seen_handoffs
            .iter()
            .any(|(acc, hc)| acc.eq_ignore_ascii_case("BOB002") && *hc >= 1),
        "DBSrv must receive STRUCT_ITEMHANDOFF for Bob's traded item, got {seen_handoffs:?}"
    );

    let log_text: String = fs::read_dir(tm_run.join("Log"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned())
        .collect();
    if cfg!(feature = "test-hooks") {
        assert!(log_text.contains("etc,test hook w2dupe: kept traded items"));
    } else {
        assert!(!log_text.contains("test hook w2dupe"));
    }

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn e2e_netguard_bad_frame_short_packet_and_db_disconnect() {
    let root = setup_e2e_tree("netguard");
    let db_run = root.join("DBSRV/Run");
    let tm_run = root.join("TMSRV/Run");
    let metrics_dir = root.join("metrics");

    let (db_port, db_stop) = start_loopback_dbsrv(&db_run).await;
    let (ready_tx, ready_rx) = oneshot::channel();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let cfg = DaemonConfig {
        run_dir: tm_run.clone(),
        metrics_dir: Some(metrics_dir.clone()),
        proxy_protocol: false,
    };
    let opts = DaemonOptions {
        bind_ip: Some(Ipv4Addr::LOCALHOST),
        game_port: Some(0),
        db_override: Some(("127.0.0.1".into(), db_port)),
        ready_tx: Some(ready_tx),
        shutdown_rx: Some(shutdown_rx),
    };
    let daemon_task = tokio::spawn(run_daemon_with_options(cfg, opts));
    let tm_port = tokio::time::timeout(Duration::from_secs(10), ready_rx)
        .await
        .expect("ready timeout")
        .expect("ready recv");

    // 1. NetGuard simultaneous per-IP cap (5 allowed, 6th refused and immediately closed).
    let mut held = Vec::new();
    for _ in 0..5 {
        let s = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
        held.push(s);
    }
    tokio::time::sleep(Duration::from_millis(120)).await;
    let mut sixth = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
    let mut probe = [0u8; 16];
    let n = tokio::time::timeout(Duration::from_secs(2), sixth.read(&mut probe))
        .await
        .expect("6th conn must close promptly")
        .unwrap_or(0);
    assert_eq!(n, 0, "NetGuard must reject 6th simultaneous connection from same IP");
    drop(sixth);
    held.clear();
    tokio::time::sleep(Duration::from_millis(120)).await;

    // 2. Short packet rejected by process_client_message -> reason="short".
    let mut short_cli = TestClient::connect(tm_port).await;
    let mut short_pkt = vec![0u8; MSG_STANDARD_SIZE];
    write_header(
        &mut short_pkt,
        MSG_STANDARD_SIZE as u16,
        MSG_ACCOUNT_LOGIN_OPCODE,
        0,
        100_000,
    );
    short_cli.send(&short_pkt).await;
    tokio::time::sleep(Duration::from_millis(120)).await;
    drop(short_cli);

    // 3. Corrupted frame rejected by PacketFramer -> reason="read".
    let mut bad_sock = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
    bad_sock.write_all(&INITCODE.to_le_bytes()).await.unwrap();
    let bad_hdr = [4u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    bad_sock.write_all(&bad_hdr).await.unwrap();
    let _ = bad_sock.flush().await;
    tokio::time::sleep(Duration::from_millis(150)).await;
    drop(bad_sock);

    // 4. DBSrv disconnect -> err wsareaddb + w2_tmsrv_dbsrv_connected 0.
    let _ = db_stop.send(());
    tokio::time::sleep(Duration::from_millis(250)).await;

    let _ = shutdown_tx.send(());
    daemon_task.await.unwrap().expect("clean daemon shutdown");

    let prom = fs::read_to_string(metrics_dir.join("w2_tmsrv.prom")).unwrap();
    assert!(
        prom.contains("w2_tmsrv_connections_refused_total 1"),
        "expected NetGuard refused connection metric:\n{prom}"
    );
    assert!(
        prom.contains("w2_tmsrv_packets_rejected_total{reason=\"short\"} 1"),
        "expected short packet reject metric:\n{prom}"
    );
    assert!(
        prom.contains("w2_tmsrv_packets_rejected_total{reason=\"read\"} 1"),
        "expected bad frame reject metric:\n{prom}"
    );
    assert!(
        prom.contains("w2_tmsrv_dbsrv_connected 0"),
        "expected w2_tmsrv_dbsrv_connected 0 after DBSrv drop:\n{prom}"
    );

    let log_text: String = fs::read_dir(tm_run.join("Log"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned())
        .collect();
    assert!(log_text.contains("err,netguard refused accept"), "log:\n{log_text}");
    assert!(log_text.contains("err,packet short"), "log:\n{log_text}");
    assert!(log_text.contains("err,readmessage bad frame"), "log:\n{log_text}");
    assert!(log_text.contains("err wsareaddb"), "log:\n{log_text}");

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn e2e_proxy_protocol_v1_preserves_client_ips() {
    let root = setup_e2e_tree("proxyv1");
    let db_run = root.join("DBSRV/Run");
    let tm_run = root.join("TMSRV/Run");
    let metrics_dir = root.join("metrics");

    let (db_port, db_stop) = start_loopback_dbsrv(&db_run).await;
    let (ready_tx, ready_rx) = oneshot::channel();
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let cfg = DaemonConfig {
        run_dir: tm_run.clone(),
        metrics_dir: Some(metrics_dir.clone()),
        proxy_protocol: true,
    };
    let opts = DaemonOptions {
        bind_ip: Some(Ipv4Addr::LOCALHOST),
        game_port: Some(0),
        db_override: Some(("127.0.0.1".into(), db_port)),
        ready_tx: Some(ready_tx),
        shutdown_rx: Some(shutdown_rx),
    };
    let daemon_task = tokio::spawn(run_daemon_with_options(cfg, opts));
    let tm_port = tokio::time::timeout(Duration::from_secs(10), ready_rx)
        .await
        .expect("ready timeout")
        .expect("ready recv");

    // 1. 7 simultaneous loopback connections with DISTINCT proxied IPs must ALL stay open
    // (proving NetGuard no longer collapses them onto 127.0.0.1's 5-socket cap).
    let mut distinct = Vec::new();
    for i in 1u8..=7 {
        let mut s = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
        let hdr = format!(
            "PROXY TCP4 203.0.113.{i} 127.0.0.1 {} {tm_port}\r\n",
            40000 + u16::from(i)
        );
        let mut buf = hdr.into_bytes();
        buf.extend_from_slice(&INITCODE.to_le_bytes());
        s.write_all(&buf).await.unwrap();
        distinct.push(s);
    }
    tokio::time::sleep(Duration::from_millis(150)).await;

    // 2. 6 simultaneous connections sharing ONE proxied IP must trigger NetGuard on the 6th
    // and log the real proxied IP (198.51.100.77), not 127.0.0.1.
    let mut same_ip = Vec::new();
    for i in 0u16..5 {
        let mut s = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
        let hdr = format!("PROXY TCP4 198.51.100.77 127.0.0.1 {} {tm_port}\r\n", 50000 + i);
        s.write_all(hdr.as_bytes()).await.unwrap();
        same_ip.push(s);
    }
    tokio::time::sleep(Duration::from_millis(150)).await;
    let mut sixth = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
    let hdr6 = format!("PROXY TCP4 198.51.100.77 127.0.0.1 50099 {tm_port}\r\n");
    sixth.write_all(hdr6.as_bytes()).await.unwrap();
    let mut probe = [0u8; 16];
    let n = tokio::time::timeout(Duration::from_secs(2), sixth.read(&mut probe))
        .await
        .expect("6th proxied conn from same IP must close promptly")
        .unwrap_or(0);
    assert_eq!(n, 0, "NetGuard must reject 6th connection from 198.51.100.77");
    drop(sixth);

    // 3. Raw socket without PROXY v1 header is dropped immediately before slot allocation.
    let mut raw = TcpStream::connect(("127.0.0.1", tm_port)).await.unwrap();
    raw.write_all(&INITCODE.to_le_bytes()).await.unwrap();
    raw.write_all(&[0u8; 8]).await.unwrap();
    let raw_n = tokio::time::timeout(Duration::from_secs(2), raw.read(&mut probe))
        .await
        .expect("missing PROXY v1 header must close promptly")
        .unwrap_or(0);
    assert_eq!(raw_n, 0, "missing PROXY v1 header must be rejected");
    drop(raw);

    same_ip.clear();
    distinct.clear();
    tokio::time::sleep(Duration::from_millis(150)).await;

    let _ = shutdown_tx.send(());
    daemon_task.await.unwrap().expect("clean daemon shutdown");
    let _ = db_stop.send(());

    let prom = fs::read_to_string(metrics_dir.join("w2_tmsrv.prom")).unwrap();
    assert!(
        prom.contains("w2_tmsrv_connections_refused_total 1"),
        "expected exactly 1 NetGuard refusal (6th conn of 198.51.100.77), got:\n{prom}"
    );

    let log_text: String = fs::read_dir(tm_run.join("Log"))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| String::from_utf8_lossy(&fs::read(e.path()).unwrap()).into_owned())
        .collect();
    assert!(
        log_text.contains("sys,proxy protocol v1 enabled (W2_PROXY_PROTOCOL)"),
        "log:\n{log_text}"
    );
    assert!(
        log_text.contains("err,netguard refused accept from 198.51.100.77"),
        "log must contain real proxied IP 198.51.100.77:\n{log_text}"
    );

    let _ = fs::remove_dir_all(&root);
}
