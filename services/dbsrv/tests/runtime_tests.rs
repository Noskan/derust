//! Runtime configuration, imports, control FIFO, status/metrics output, and TCP probe isolation tests.

use std::path::{Path, PathBuf};

use dbsrv::runtime::config::{
    check_skill_data, find_tmsrv_slot, init_state_from_dir, load_base_mobs, load_server_list, read_admin_list,
    read_config, read_guild_info, resolve_daemon_run_dir, resolve_local_ipv4s, resolve_server_group, write_config,
    write_guild_info,
};
use dbsrv::runtime::control::{ControlCmd, handle_control_line, normalize_cmd, open_control_fifo};
use dbsrv::runtime::imports::{
    append_log_line, flush_daily_logs, import_users, update_users, write_metrics_file, write_metrics_to_dir,
    write_status_page,
};
use dbsrv::runtime::net_io::{NetEvent, spawn_tm_accept_loop};
use dbsrv::state::DbServerState;
use dbsrv::storage::{MemoryStore, StorageBackend};
use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::framer::PacketFramer;
use dbsrv_core::protocol::{INITCODE, MAX_SERVER, MOB_SIZE};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

fn setup_fake_run_dir(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("dbsrv_rt_{tag}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let run_dir = root.join("DBSRV/Run");
    let common_dir = root.join("Common");
    let base_mob = run_dir.join("BaseMob");
    std::fs::create_dir_all(&base_mob).expect("mkdir basemob");
    std::fs::create_dir_all(&common_dir).expect("mkdir common");
    std::fs::create_dir_all(common_dir.join("ImportUser")).expect("mkdir importuser");
    std::fs::create_dir_all(common_dir.join("UpdateUser0")).expect("mkdir updateuser");
    let host_ip = resolve_local_ipv4s()
        .into_iter()
        .next()
        .unwrap_or_else(|| "127.0.0.1".to_string());
    std::fs::write(common_dir.join("SkillData.csv"), "id,name\n1,Slash\n").expect("skilldata");
    std::fs::write(
        common_dir.join("serverlist.txt"),
        format!("0 0 {host_ip}\n0 1 127.0.0.1\n"),
    )
    .expect("serverlist");
    std::fs::write(run_dir.join("Config.txt"), "Sapphire 9\nLastCapsule 17\n").expect("config");
    std::fs::write(run_dir.join("Admin.txt"), "GMONE pw1 3\n").expect("admin");
    for name in ["TK", "FM", "BM", "HT"] {
        std::fs::write(base_mob.join(name), vec![0u8; MOB_SIZE]).expect("basemob");
    }
    run_dir
}

#[test]
fn config_loaders_and_guild_persistence() {
    let run_dir = setup_fake_run_dir("cfg");
    let root = run_dir.parent().unwrap().parent().unwrap().to_path_buf();

    check_skill_data(&run_dir).expect("skill data ok");
    let sl = load_server_list(&run_dir).expect("server list ok");
    let host_ip = resolve_local_ipv4s()
        .into_iter()
        .next()
        .unwrap_or_else(|| "127.0.0.1".to_string());
    let host_octets = host_ip.parse::<std::net::Ipv4Addr>().expect("ipv4").octets();
    let (idx, ip) = resolve_server_group(&sl, std::slice::from_ref(&host_ip)).expect("group");
    assert_eq!(idx, 0);
    assert_eq!(ip, host_octets);
    assert_eq!(
        find_tmsrv_slot(&sl, idx, [127, 0, 0, 1], "127.0.0.1".parse().unwrap()),
        Some(0)
    );

    let mobs = load_base_mobs(&run_dir).expect("base mobs");
    assert_eq!(mobs.len(), 4);

    let cfg = read_config(&run_dir).expect("cfg");
    assert_eq!(cfg.sapphire, 9);
    assert_eq!(cfg.last_capsule, 17);
    write_config(
        &run_dir,
        &DbConfig {
            sapphire: 11,
            last_capsule: 42,
        },
    );
    let cfg2 = read_config(&run_dir).expect("cfg2");
    assert_eq!(cfg2.sapphire, 11);

    let mut guilds = vec![GuildInfo::default(); 16];
    guilds[3].fame = 555;
    guilds[3].clan = 7;
    write_guild_info(&run_dir, &guilds);
    let mut loaded = vec![GuildInfo::default(); 16];
    read_guild_info(&run_dir, &mut loaded);
    assert_eq!(loaded[3].fame, 555);

    let admins = read_admin_list(&run_dir);
    assert_eq!(admins.len(), 1);
    assert_eq!(admins[0].0, "GMONE");

    let st = init_state_from_dir(&run_dir).expect("init state");
    assert_eq!(st.config.sapphire, 11);

    // Local ./serverlist.txt overrides ../../Common/serverlist.txt.
    std::fs::write(run_dir.join("serverlist.txt"), "0 0 127.0.0.1\n0 1 127.0.0.1\n").unwrap();
    assert_eq!(load_server_list(&run_dir).unwrap()[0][0], "127.0.0.1");

    // Negative & fallback cases in config.rs
    let empty_dir = root.join("empty");
    std::fs::create_dir_all(&empty_dir).expect("mkdir empty");
    assert!(check_skill_data(&empty_dir).is_err());
    assert!(load_server_list(&empty_dir).is_err());
    assert!(load_base_mobs(&empty_dir).is_err());
    assert!(read_config(&empty_dir).is_err());
    assert!(read_admin_list(&empty_dir).is_empty());
    write_guild_info(&root.join("missing/a/b"), &guilds);
    assert!(resolve_server_group(&sl, &["192.0.2.5".into()]).is_err());
    assert_eq!(
        find_tmsrv_slot(&sl, idx, [127, 0, 0, 1], "127.0.0.99".parse().unwrap()),
        Some(0)
    );
    assert_eq!(
        find_tmsrv_slot(&sl, idx, [127, 0, 0, 1], "10.0.0.5".parse().unwrap()),
        None
    );

    // Extra error/fallback branches: unknown Config.txt key, truncated BaseMob, bad/oob serverlist lines.
    std::fs::write(run_dir.join("Config.txt"), "UnknownKey 1\nSapphire 12\n").unwrap();
    assert_eq!(read_config(&run_dir).unwrap().sapphire, 12);
    let trunc_dir = root.join("trunc_mob");
    std::fs::create_dir_all(trunc_dir.join("BaseMob")).unwrap();
    std::fs::write(trunc_dir.join("BaseMob/TK"), vec![0u8; 8]).unwrap();
    assert!(load_base_mobs(&trunc_dir).is_err());
    let oob_dir = root.join("oob_sl");
    std::fs::create_dir_all(&oob_dir).unwrap();
    std::fs::write(oob_dir.join("serverlist.txt"), "99 0 127.0.0.1\n").unwrap();
    assert!(load_server_list(&oob_dir).unwrap()[0][0].is_empty());
    std::fs::write(oob_dir.join("serverlist.txt"), "bad line here\n").unwrap();
    assert!(load_server_list(&oob_dir).unwrap()[0][0].is_empty());

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn imports_status_metrics_logs_and_control() {
    let run_dir = setup_fake_run_dir("imp");
    let root = run_dir.parent().unwrap().parent().unwrap().to_path_buf();
    let common_dir = root.join("Common");
    let mut state = init_state_from_dir(&run_dir).expect("init");
    let mut store = StorageBackend::Memory(MemoryStore::default());

    std::fs::write(common_dir.join("ImportUser/.hidden"), b"skip").unwrap();
    std::fs::write(common_dir.join("ImportUser/bad_short.txt"), b"only_id\n").unwrap();
    std::fs::write(
        common_dir.join("ImportUser/new_acc.txt"),
        "impuser\nimppass\nRealName\n111\n222\na@b.c\n12345\nStreet 1\n1\n",
    )
    .expect("import file");
    import_users(&run_dir, &mut state, &mut store).await;
    assert_eq!(
        store.login("IMPUSER", "imppass").await.0,
        dbsrv::storage::StoreStatus::Ok
    );

    std::fs::write(common_dir.join("UpdateUser0/.hidden"), b"skip").unwrap();
    std::fs::write(common_dir.join("UpdateUser0/bad.txt"), b"only_id\n").unwrap();
    std::fs::write(common_dir.join("UpdateUser0/missing.txt"), b"noacc\npw\n").unwrap();
    std::fs::write(common_dir.join("UpdateUser0/upd.txt"), "impuser\nnewpass\n").expect("upd file");
    update_users(&run_dir, &mut state, &mut store).await;
    assert_eq!(
        store.login("IMPUSER", "newpass").await.0,
        dbsrv::storage::StoreStatus::Ok
    );

    // Avoid mutating process-wide env by relying on default relative Common/status path.
    let mut rng = W2Rng::new(7);
    state.tmsrv_connected[0] = true;
    state.tmsrv_user_counts[0] = 3;
    write_status_page(&run_dir, &state, &mut rng);
    let serv00 = std::fs::read_to_string(common_dir.join("status/serv00.htm")).expect("serv00");
    assert_eq!(serv00.lines().count(), 10);

    append_log_line(&run_dir, "-system", "boot complete");
    state.log_msg("LOGIN_CHAR", "IMPUSER", 0);
    flush_daily_logs(&run_dir, &mut state);
    let log_dir = std::fs::read_dir(run_dir.join("Log")).expect("log dir");
    assert!(log_dir.count() >= 1);

    write_metrics_file(&mut state, 100, 115);
    let metrics_dir = root.join("metrics");
    write_metrics_to_dir(&metrics_dir, &mut state, 100, 115);
    assert!(metrics_dir.join("w2_dbsrv.prom").exists());

    assert_eq!(normalize_cmd("  Reload-MobBase!\n"), "reloadmobbase");
    assert_eq!(handle_control_line("9050"), Some(ControlCmd::ReloadMobBase));
    assert_eq!(handle_control_line("EXIT"), Some(ControlCmd::Exit));
    assert_eq!(handle_control_line("help"), None);
    assert_eq!(handle_control_line("unknowncmd"), None);
    let fifo = open_control_fifo(&run_dir);
    assert!(fifo.is_some());
    drop(fifo);
    // Re-opening existing FIFO succeeds; non-FIFO file returns None cleanly.
    assert!(open_control_fifo(&run_dir).is_some());
    let non_fifo_dir = root.join("nonfifo");
    std::fs::create_dir_all(&non_fifo_dir).unwrap();
    std::fs::write(non_fifo_dir.join("control.fifo"), b"regular").unwrap();
    assert!(open_control_fifo(&non_fifo_dir).is_none());

    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn tcp_empty_probe_does_not_disrupt_live_tmsrv() {
    let run_dir = setup_fake_run_dir("net");
    let root = run_dir.parent().unwrap().parent().unwrap().to_path_buf();
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");

    let mut row: [String; MAX_SERVER + 1] = std::array::from_fn(|_| String::new());
    row[0] = "127.0.0.1".into();
    row[1] = "127.0.0.1".into();
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();
    spawn_tm_accept_loop(listener, vec![row], 0, [127, 0, 0, 1], ev_tx, run_dir.clone());

    // Real TMSrv client connects and sends INITCODE + one encrypted packet
    let mut tm_sock = TcpStream::connect(addr).await.expect("connect tm");
    let mut client_framer = PacketFramer::new();
    let mut pkt = vec![0u8; 12];
    pkt[0..2].copy_from_slice(&12u16.to_le_bytes());
    pkt[4..6].copy_from_slice(&(dbsrv::wire::opcodes::DB_UPDATE_SAPPHIRE).to_le_bytes());
    client_framer.queue_message(&mut pkt, 1, 0).expect("queue");
    tm_sock.write_all(&INITCODE.to_le_bytes()).await.expect("write init");
    tm_sock
        .write_all(client_framer.pending_send())
        .await
        .expect("write pkt");

    let ev1 = tokio::time::timeout(std::time::Duration::from_secs(2), ev_rx.recv())
        .await
        .expect("tmo")
        .expect("ev1");
    assert!(matches!(ev1, NetEvent::TmConnected { slot: 0, .. }));
    let ev2 = tokio::time::timeout(std::time::Duration::from_secs(2), ev_rx.recv())
        .await
        .expect("tmo")
        .expect("ev2");
    assert!(matches!(ev2, NetEvent::TmPacket { slot: 0, .. }));

    // Empty TCP port_open probe connects and immediately closes without sending 4-byte INITCODE
    {
        let probe = TcpStream::connect(addr).await.expect("connect probe");
        drop(probe);
    }
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert!(
        ev_rx.try_recv().is_err(),
        "empty probe must not emit TmConnected or TmClosed"
    );

    // Cleanly drop real TMSrv socket and expect TmClosed
    drop(tm_sock);
    let ev3 = tokio::time::timeout(std::time::Duration::from_secs(2), ev_rx.recv())
        .await
        .expect("tmo")
        .expect("ev3");
    assert!(matches!(ev3, NetEvent::TmClosed { slot: 0, .. }));

    let _ = DbServerState::default();
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn daemon_control_fifo_graceful_exit() {
    let run_dir = setup_fake_run_dir("daemon");
    let root = run_dir.parent().unwrap().parent().unwrap().to_path_buf();

    let p1 = {
        let l = TcpListener::bind("127.0.0.1:0").await.expect("probe1");
        l.local_addr().unwrap().port()
    };
    let p2 = {
        let l = TcpListener::bind("127.0.0.1:0").await.expect("probe2");
        l.local_addr().unwrap().port()
    };

    let rd = run_dir.clone();
    let daemon = tokio::spawn(async move {
        let store = StorageBackend::FlatFile(dbsrv::storage::FlatFileStore::new(&rd));
        dbsrv::runtime::server::run_daemon_with_backend(&rd, p1, p2, store, None).await
    });

    let fifo = run_dir.join("control.fifo");
    for _ in 0..40 {
        if fifo.exists() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(fifo.exists(), "control.fifo must be created by daemon");

    // Create an account on disk so Admin NP_REQ_ACCOUNT triggers an 8664-byte (>8192) reply over net_io.
    let ff = dbsrv::storage::FlatFileStore::new(&run_dir);
    let mut ff_acc = dbsrv_core::protocol::account_types::AccountFile::default();
    ff_acc.info.account_name = dbsrv::wire::write_cstr(&b"NPNET"[..]);
    ff.write_account(&ff_acc).expect("write ff");

    // Connect a TMSrv client + an Admin client and let one 1s tick run before exiting.
    let mut tm_conn = TcpStream::connect(("127.0.0.1", p1)).await.expect("tm connect");
    let mut tf = PacketFramer::new();
    let mut sap_pkt = vec![0u8; 16];
    sap_pkt[0..2].copy_from_slice(&16u16.to_le_bytes());
    sap_pkt[4..6].copy_from_slice(&dbsrv::wire::opcodes::DB_UPDATE_SAPPHIRE.to_le_bytes());
    sap_pkt[12..16].copy_from_slice(&1i32.to_le_bytes());
    tf.queue_message(&mut sap_pkt, 1, 0).expect("q tm");
    tm_conn.write_all(&INITCODE.to_le_bytes()).await.expect("tm init");
    tm_conn.write_all(tf.pending_send()).await.expect("tm send");

    let mut adm_conn = TcpStream::connect(("127.0.0.1", p2)).await.expect("adm connect");
    let mut af = PacketFramer::new();
    let mut idp = vec![0u8; dbsrv::wire::admin_packets::SZ_NP_ID_PASS];
    dbsrv::wire::MsgHeader::new(idp.len(), dbsrv::wire::opcodes::NP_ID_PASS, 0).encode(&mut idp);
    idp[12..17].copy_from_slice(b"GMONE");
    idp[32..35].copy_from_slice(b"pw1");
    af.queue_message(&mut idp, 2, 0).expect("q adm");
    let mut req = vec![0u8; dbsrv::wire::admin_packets::SZ_NP_REQ_ACCOUNT];
    dbsrv::wire::MsgHeader::new(req.len(), dbsrv::wire::opcodes::NP_REQ_ACCOUNT, 0).encode(&mut req);
    req[12..17].copy_from_slice(b"NPNET");
    af.queue_message(&mut req, 3, 0).expect("q req");
    adm_conn.write_all(&INITCODE.to_le_bytes()).await.expect("adm init");
    adm_conn.write_all(af.pending_send()).await.expect("adm send");

    tokio::time::sleep(std::time::Duration::from_millis(1100)).await;
    drop(tm_conn);
    drop(adm_conn);

    let mut f = tokio::fs::OpenOptions::new()
        .write(true)
        .open(&fifo)
        .await
        .expect("open fifo");
    f.write_all(b"help\nreloadmobbase\nunknowncmd\nexit\n")
        .await
        .expect("write ctrl cmds");
    drop(f);

    let res = tokio::time::timeout(std::time::Duration::from_secs(5), daemon)
        .await
        .expect("daemon shutdown timeout")
        .expect("join");
    assert!(res.is_ok(), "daemon returned error: {res:?}");
    assert!(run_dir.join("Config.txt").exists());

    // Exercise main binary CLI modes (`--bench`, `--parity`, and startup error exit).
    let bin = env!("CARGO_BIN_EXE_DBSrv");
    let out_b = std::process::Command::new(bin)
        .args(["--bench", "1", "2"])
        .output()
        .expect("run bin bench");
    assert!(out_b.status.success());
    let out_p = std::process::Command::new(bin)
        .args(["--parity", "1", "1"])
        .output()
        .expect("run bin parity");
    assert!(out_p.status.success());
    assert!(String::from_utf8_lossy(&out_p.stdout).contains("DIGEST 0 "));
    let out_err = std::process::Command::new(bin)
        .current_dir(&root)
        .output()
        .expect("run bin err");
    assert!(!out_err.status.success());
    let local_err = root.join("local_err");
    std::fs::create_dir_all(&local_err).unwrap();
    std::fs::write(local_err.join("serverlist.txt"), "0 0 127.0.0.1\n").unwrap();
    let out_local = std::process::Command::new(bin)
        .current_dir(&local_err)
        .output()
        .expect("run bin local err");
    assert!(!out_local.status.success());

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn resolve_daemon_run_dir_respects_cwd_and_exe_fallback() {
    let root = std::env::temp_dir().join(format!("dbsrv_rt_resolve_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let cwd_local = root.join("local_run");
    std::fs::create_dir_all(&cwd_local).unwrap();
    std::fs::write(cwd_local.join("serverlist.txt"), "0 0 127.0.0.1\n").unwrap();
    let exe_other = root.join("srv/DBSRV/Run/DBSrv");
    assert_eq!(resolve_daemon_run_dir(&cwd_local, Some(&exe_other)), cwd_local);

    let cwd_common = root.join("tree/DBSRV/Run");
    std::fs::create_dir_all(root.join("tree/Common")).unwrap();
    std::fs::create_dir_all(&cwd_common).unwrap();
    std::fs::write(root.join("tree/Common/serverlist.txt"), "0 0 127.0.0.1\n").unwrap();
    assert_eq!(resolve_daemon_run_dir(&cwd_common, Some(&exe_other)), cwd_common);

    let bare = root.join("bare");
    std::fs::create_dir_all(&bare).unwrap();
    assert_eq!(
        resolve_daemon_run_dir(&bare, Some(&exe_other)),
        root.join("srv/DBSRV/Run")
    );
    assert_eq!(resolve_daemon_run_dir(&bare, Some(Path::new("DBSrv"))), bare);
    assert_eq!(resolve_daemon_run_dir(&bare, None), bare);

    let _ = std::fs::remove_dir_all(&root);
}
