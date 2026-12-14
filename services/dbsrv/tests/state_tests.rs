//! Stateful packet-dispatch tests covering login, account, save, world, and admin handlers.

use dbsrv::state::DbServerState;
use dbsrv::state::admin_handlers::dispatch_admin_packet;
use dbsrv::state::world_handlers::{dispatch_tmsrv_packet, on_tmsrv_accepted};
use dbsrv::storage::{MemoryStore, StorageBackend};
use dbsrv::wire::account_packets::*;
use dbsrv::wire::admin_packets::*;
use dbsrv::wire::login_packets::*;
use dbsrv::wire::world_packets::*;
use dbsrv::wire::*;
use dbsrv_core::protocol::account_codec::encode_account_file;
use dbsrv_core::protocol::account_types::{AccountFile, Mob, MobExtra};
use dbsrv_core::protocol::mob_codec::encode_mob;
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect, ItemHandoff};
use dbsrv_core::protocol::{
    ACCOUNT_FILE_SIZE, ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_AFFECT, MAX_CARGO, NAME_LENGTH,
};
use dbsrv_core::ranking::RankEntry;
use dbsrv_core::sessions::SessionIdx;

fn put_i32(buf: &mut [u8], off: usize, v: i32) {
    buf[off..off + 4].copy_from_slice(&v.to_le_bytes());
}

fn metric_val(state: &DbServerState, key: &str) -> String {
    let mut out = String::new();
    state.metrics.render_into(&mut out, None, 0);
    out.lines()
        .find(|l| l.starts_with(key))
        .and_then(|l| l.split_whitespace().last())
        .unwrap_or("")
        .to_string()
}

fn make_state() -> (DbServerState, StorageBackend) {
    let mut state = DbServerState::new(0, [127, 0, 0, 1]);
    state.tmsrv_connected[0] = true;
    state.admin_credentials.push(("ADMIN1".into(), "ADMPASS".into(), 3));
    state.admins[0].connected = true;
    state.admins[0].ip_addr = "127.0.0.1".into();
    (state, StorageBackend::Memory(MemoryStore::default()))
}

fn build_new_account_pkt(id: u16, acc: &str, pass: &str) -> Vec<u8> {
    let mut pkt = vec![0u8; SZ_NEW_ACCOUNT];
    MsgHeader::new(SZ_NEW_ACCOUNT, opcodes::DB_NEW_ACCOUNT, id).encode(&mut pkt);
    pkt[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(acc.as_bytes()));
    pkt[28..44].copy_from_slice(&write_cstr::<ACCOUNTPASS_LENGTH>(pass.as_bytes()));
    pkt
}

fn build_login_pkt(id: u16, acc: &str, pass: &str, force: i32) -> Vec<u8> {
    let mut pkt = vec![0u8; SZ_ACCOUNT_LOGIN];
    let m = MsgAccountLogin {
        header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, id),
        account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(pass.as_bytes()),
        account_name: write_cstr::<ACCOUNTNAME_LENGTH>(acc.as_bytes()),
        tid: [0; 52],
        version: 7556,
        force,
        mac: [1, 2, 3, 4],
    };
    m.encode(&mut pkt).expect("enc login");
    pkt
}

#[tokio::test]
async fn login_character_lifecycle_and_numeric_token() {
    let (mut state, mut store) = make_state();
    on_tmsrv_accepted(&mut state, 0);
    assert!(!state.outbox.is_empty());
    state.outbox.clear();

    // 1. Create account (logs session 1 in directly, second attempt returns DB_NEW_ACCOUNT_FAIL)
    let new_pkt = build_new_account_pkt(1, "alice", "secret");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &new_pkt).await);
    let cnf_new_acc = state.outbox.pop_front().expect("cnf new acc");
    assert_eq!(
        MsgHeader::decode(&cnf_new_acc.payload).expect("h").kind,
        opcodes::DB_CNF_ACCOUNT_LOGIN
    );
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &new_pkt).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("dup new acc").payload)
            .expect("h")
            .kind,
        opcodes::DB_NEW_ACCOUNT_FAIL
    );

    // 2. Login fail (wrong password), duplicate login checks, then clean logout & fresh login
    let bad = build_login_pkt(9, "alice", "badpw", 0);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &bad).await);
    let reply_bad = state.outbox.pop_front().expect("bad reply");
    assert_eq!(
        MsgHeader::decode(&reply_bad.payload).expect("hdr").kind,
        opcodes::DB_ACCOUNT_LOGIN_FAIL_PASS
    );
    assert_eq!(
        metric_val(&state, "w2_dbsrv_login_failures_total{reason=\"password\"}"),
        "1"
    );

    // Account is active on id=1, so id=9 gets DB_ALREADY_PLAYING (force=0) then DB_STILL_PLAYING (force=1)
    let dup_login = build_login_pkt(9, "alice", "secret", 0);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &dup_login).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("dup reply").payload)
            .expect("hdr")
            .kind,
        opcodes::DB_ALREADY_PLAYING
    );
    let force_login = build_login_pkt(9, "alice", "secret", 1);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &force_login).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("still reply").payload)
            .expect("hdr")
            .kind,
        opcodes::DB_STILL_PLAYING
    );
    state.outbox.clear();

    // End session 1 via DB_NO_NEED_SAVE so fresh login succeeds on id=1
    let no_save = encode_signal(opcodes::DB_NO_NEED_SAVE, 1, &[]);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &no_save).await);
    let ok_login = build_login_pkt(1, "alice", "secret", 0);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &ok_login).await);
    let reply_ok = state.outbox.pop_front().expect("ok reply");
    assert_eq!(
        MsgHeader::decode(&reply_ok.payload).expect("hdr").kind,
        opcodes::DB_CNF_ACCOUNT_LOGIN
    );

    // 3. Numeric token set, bad verify (fail counter), then valid verify (sets secure_pass = true)
    let mut sec = vec![0u8; SZ_ACCOUNT_SECURE];
    MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, 1).encode(&mut sec);
    sec[12..28].copy_from_slice(&write_cstr::<16>(b"1234"));
    sec[28] = 0;
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("sec ok").payload)
            .expect("h")
            .kind,
        opcodes::ACCOUNT_SECURE
    );

    let idx = SessionIdx::from_conn_user(0, 1).expect("idx");
    if let Some(s) = state.sessions.get_mut(idx) {
        s.secure_pass = false;
    }
    sec[12..28].copy_from_slice(&write_cstr::<16>(b"9999"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("sec fail").payload)
            .expect("h")
            .kind,
        opcodes::ACCOUNT_SECURE_FAIL
    );
    assert_eq!(
        metric_val(&state, "w2_dbsrv_login_failures_total{reason=\"numeric\"}"),
        "1"
    );

    sec[12..28].copy_from_slice(&write_cstr::<16>(b"1234"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("sec ok 2").payload)
            .expect("h")
            .kind,
        opcodes::ACCOUNT_SECURE
    );

    // 4. Create character in slot 0
    let mut create_char = vec![0u8; SZ_CREATE_CHARACTER];
    MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, 1).encode(&mut create_char);
    put_i32(&mut create_char, 12, 0);
    create_char[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"KnightA"));
    put_i32(&mut create_char, 32, 0);
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);
    let cnf_new = state.outbox.pop_front().expect("cnf new char");
    assert_eq!(
        MsgHeader::decode(&cnf_new.payload).expect("hdr").kind,
        opcodes::DB_CNF_NEW_CHARACTER
    );

    // 5. Character login in slot 0
    let mut char_login = vec![0u8; SZ_CHARACTER_LOGIN];
    MsgHeader::new(SZ_CHARACTER_LOGIN, opcodes::DB_CHARACTER_LOGIN, 1).encode(&mut char_login);
    put_i32(&mut char_login, 12, 0);
    char_login[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"KnightA"));
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &char_login).await);
    let cnf_cl = state.outbox.pop_front().expect("cnf cl");
    assert_eq!(
        MsgHeader::decode(&cnf_cl.payload).expect("hdr").kind,
        opcodes::DB_CNF_CHARACTER_LOGIN
    );
}

#[tokio::test]
async fn save_mob_handoff_dupe_arch_delete_and_world_ops() {
    let (mut state, mut store) = make_state();
    // Pre-populate non-zero guild tables so on_tmsrv_accepted syncs GuildInfo/Ally/War
    state.guild_info[5].fame = 12;
    state.guild_ally[5] = 7;
    state.guild_war[5] = 8;
    state.tmsrv_connected[0] = false;
    on_tmsrv_accepted(&mut state, 0);
    state.refresh_gauges();
    state.outbox.clear();

    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_new_account_pkt(2, "heroacc", "pw")).await);
    let mut sec = vec![0u8; SZ_ACCOUNT_SECURE];
    MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, 2).encode(&mut sec);
    sec[12..28].copy_from_slice(&write_cstr::<16>(b"1234"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    let mut create_char = vec![0u8; SZ_CREATE_CHARACTER];
    MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, 2).encode(&mut create_char);
    create_char[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"MortalMain"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);

    // Character login selects slot 0 so DB_SAVE_MOB & SAVING_QUIT run the full save path
    let mut cl = vec![0u8; SZ_CHARACTER_LOGIN];
    MsgHeader::new(SZ_CHARACTER_LOGIN, opcodes::DB_CHARACTER_LOGIN, 2).encode(&mut cl);
    cl[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"MortalMain"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);
    state.refresh_gauges();

    let idx = SessionIdx::from_conn_user(0, 2).expect("idx");
    let mut mob = state.sessions.get(idx).expect("s").file.chars[0].clone();
    mob.base_score.level = 399;
    mob.coin = 50_000;
    let mut handoff = [ItemHandoff {
        from_account: [0; 16],
        from_char: 0,
        from_carry: 0,
        item: Item::empty(),
    }; MAX_ITEM_HANDOFF];
    handoff[0].item = Item::new(712, [ItemEffect { effect: 43, value: 9 }; 3]);
    let m_save = MsgSaveMob {
        header: MsgHeader::new(SZ_SAVE_MOB, opcodes::DB_SAVE_MOB, 2),
        slot: 0,
        mob,
        cargo: [Item::empty(); MAX_CARGO],
        coin: 1000,
        short_skill: [1; 16],
        account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"HEROACC"),
        export: 0,
        extra: MobExtra::default(),
        affect: [Affect::default(); MAX_AFFECT],
        donate: 10,
        handoff_count: 1,
        handoff,
    };
    let mut save_buf = vec![0u8; SZ_SAVE_MOB];
    m_save.encode(&mut save_buf).expect("enc save");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &save_buf).await);

    // Create arch character into slot 1 using mortal at slot 0
    let mut arch = vec![0u8; SZ_CREATE_ARCH_CHARACTER];
    MsgHeader::new(SZ_CREATE_ARCH_CHARACTER, opcodes::DB_CREATE_ARCH_CHARACTER, 2).encode(&mut arch);
    arch[12..28].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"ArchOne"));
    put_i32(&mut arch, 28, 1);
    put_i32(&mut arch, 32, 0);
    put_i32(&mut arch, 36, 0);
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &arch).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("arch").payload)
            .expect("h")
            .kind,
        opcodes::DB_CNF_ARCH_SUCCESS
    );

    // Delete arch character from slot 1 (and error paths: invalid slot & level>=219 check)
    let mut del = vec![0u8; SZ_DELETE_CHARACTER];
    MsgHeader::new(SZ_DELETE_CHARACTER, opcodes::DB_DELETE_CHARACTER, 2).encode(&mut del);
    put_i32(&mut del, 12, 1);
    del[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"ArchOne"));
    del[32..48].copy_from_slice(&write_cstr::<ACCOUNTPASS_LENGTH>(b"pw"));
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &del).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("del").payload)
            .expect("h")
            .kind,
        opcodes::DB_CNF_DELETE_CHARACTER
    );

    // Clear account back down cleanly after saving slot 0
    state.clear_channel(0, &mut store).await;
    state.refresh_gauges();
    state.tmsrv_connected[0] = true;
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(2, "heroacc", "pw", 0)).await);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);

    // Bug report + ranking + guild packets + sapphire + server change
    let mut bug = vec![0u8; SZ_DB_BUG_REPORT];
    MsgDbBugReport {
        header: MsgHeader::new(SZ_DB_BUG_REPORT, opcodes::DB_BUG_REPORT, 2),
        account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"HEROACC"),
        mob_name: write_cstr::<NAME_LENGTH>(b"MortalMain"),
        server: 0,
        pos_x: 2100,
        pos_y: 2100,
        text: write_cstr::<128>(b"quest bug"),
    }
    .encode(&mut bug)
    .expect("enc bug");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &bug).await);
    assert_eq!(metric_val(&state, "w2_dbsrv_bug_reports_total"), "1");

    let mut rk = vec![0u8; SZ_UPDATE_EXP_RANKING];
    MsgUpdateExpRanking {
        header: MsgHeader::new(SZ_UPDATE_EXP_RANKING, opcodes::UPDATE_EXP_RANKING, 2),
        rank_info: RankEntry::from_parts(&write_cstr::<NAME_LENGTH>(b"MortalMain"), 50000, 1, 400, 0),
    }
    .encode(&mut rk)
    .expect("enc rk");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &rk).await);

    let gzone = encode_signal(opcodes::GUILD_ZONE_REPORT, 0, &[10, 20, 30, 40, 50]);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &gzone).await);
    let sap = encode_signal(opcodes::DB_UPDATE_SAPPHIRE, 0, &[1]);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sap).await);
    let war = encode_signal(opcodes::WAR, 0, &[10, 20]);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &war).await);

    // SavingQuit closes the session cleanly
    let mut quit_buf = save_buf;
    MsgHeader::new(SZ_SAVE_MOB, opcodes::SAVING_QUIT, 2).encode(&mut quit_buf);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &quit_buf).await);
    assert_eq!(state.sessions.online_count(), 0);
}

#[tokio::test]
async fn admin_np_and_clear_channel_paths() {
    let (mut state, mut store) = make_state();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_new_account_pkt(3, "npacc", "pw")).await);

    // 1. NP Auth
    let mut idp = vec![0u8; SZ_NP_ID_PASS];
    MsgHeader::new(SZ_NP_ID_PASS, opcodes::NP_ID_PASS, 0).encode(&mut idp);
    idp[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"admin1"));
    idp[32..48].copy_from_slice(&write_cstr::<ACCOUNTPASS_LENGTH>(b"ADMPASS"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &idp).await);
    assert_eq!(state.admins[0].level, 3);

    // 2. NP ReqAccount & Notice & Donate & Disable/Enable & CreateChar
    let mut req = vec![0u8; SZ_NP_REQ_ACCOUNT];
    MsgHeader::new(SZ_NP_REQ_ACCOUNT, opcodes::NP_REQ_ACCOUNT, 0).encode(&mut req);
    req[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"NPACC"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &req).await);
    assert!(!state.admin_outbox.is_empty());

    let mut note = vec![0u8; SZ_NP_NOTICE];
    MsgNpNotice {
        header: MsgHeader::new(SZ_NP_NOTICE, opcodes::NP_NOTICE, 0),
        parm1: 1,
        parm2: 0,
        account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"NPACC"),
        text: write_cstr::<96>(b"Server reboot soon"),
    }
    .encode(&mut note)
    .expect("enc notice");
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &note).await);

    let mut don = vec![0u8; SZ_NP_DONATE];
    MsgHeader::new(SZ_NP_DONATE, opcodes::NP_DONATE, 0).encode(&mut don);
    don[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"NPACC"));
    put_i32(&mut don, 28, 250);
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &don).await);

    let mut npc = vec![0u8; SZ_NP_CREATE_CHARACTER];
    MsgHeader::new(SZ_NP_CREATE_CHARACTER, opcodes::NP_CREATE_CHARACTER, 0).encode(&mut npc);
    put_i32(&mut npc, 12, 0);
    npc[16..32].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"NPACC"));
    let m = Mob {
        mob_name: write_cstr::<NAME_LENGTH>(b"NpHero"),
        ..Default::default()
    };
    encode_mob(&m, &mut npc[32..32 + 1024]);
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &npc).await);

    let mut np_save = vec![0u8; SZ_NP_ACCOUNT_INFO];
    MsgNpAccountInfo {
        header: MsgHeader::new(SZ_NP_ACCOUNT_INFO, opcodes::NP_REQ_SAVE_ACCOUNT, 0),
        account: AccountFile::default(),
        session: 0,
        state: 0,
    }
    .encode(&mut np_save)
    .expect("enc save");
    let _ = encode_account_file(&AccountFile::default(), &mut np_save[16..16 + ACCOUNT_FILE_SIZE]);
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &np_save).await);

    state.clear_channel(0, &mut store).await;
    assert!(!state.tmsrv_connected[0]);
}

#[tokio::test]
async fn admin_disable_enable_and_np_edge_branches() {
    let (mut state, mut store) = make_state();
    // Admin NP_REQ_ACCOUNT while logged out checks non-empty char name & missing account; plus refresh_gauges
    let _ = store.load("MISSING", false).await;
    let _ = store.set_password("MISSING", "pw").await;
    let mut bad_acc = AccountFile::default();
    bad_acc.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"COM1");
    let _ = store.save(&bad_acc, false, &[]).await;
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_new_account_pkt(1, "EDGE1", "pw")).await);

    let mut idp = vec![0u8; SZ_NP_ID_PASS];
    MsgHeader::new(SZ_NP_ID_PASS, opcodes::NP_ID_PASS, 0).encode(&mut idp);
    idp[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"admin1"));
    idp[32..48].copy_from_slice(&write_cstr::<ACCOUNTPASS_LENGTH>(b"ADMPASS"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &idp).await);

    let mut dis = vec![0u8; SZ_NP_ENABLE];
    MsgHeader::new(SZ_NP_ENABLE, opcodes::NP_DISABLE, 0).encode(&mut dis);
    dis[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"EDGE1"));
    put_i32(&mut dis, 28, 200);
    put_i32(&mut dis, 32, 365);
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &dis).await);

    assert!(
        dispatch_tmsrv_packet(
            &mut state,
            &mut store,
            0,
            &encode_signal(opcodes::DB_NO_NEED_SAVE, 1, &[])
        )
        .await
    );
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(2, "EDGE1", "pw", 0)).await);
    assert_eq!(
        MsgHeader::decode(&state.outbox.pop_front().expect("ban").payload)
            .expect("h")
            .kind,
        opcodes::DB_ACCOUNT_LOGIN_FAIL_BLOCK
    );

    let mut en = vec![0u8; SZ_NP_ENABLE];
    MsgHeader::new(SZ_NP_ENABLE, opcodes::NP_ENABLE, 0).encode(&mut en);
    en[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"EDGE1"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &en).await);

    let mut bad_idp = vec![0u8; SZ_NP_ID_PASS];
    MsgHeader::new(SZ_NP_ID_PASS, opcodes::NP_ID_PASS, 0).encode(&mut bad_idp);
    assert!(!dispatch_admin_packet(&mut state, &mut store, 1, &bad_idp).await);
    let mut missing_req = vec![0u8; SZ_NP_REQ_ACCOUNT];
    MsgHeader::new(SZ_NP_REQ_ACCOUNT, opcodes::NP_REQ_ACCOUNT, 0).encode(&mut missing_req);
    missing_req[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"NOPE"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &missing_req).await);
    assert!(dispatch_admin_packet(&mut state, &mut store, 1, &missing_req).await);
    assert!(dispatch_admin_packet(&mut state, &mut store, 1, &en).await);
    let mut low_save = vec![0u8; SZ_NP_ACCOUNT_INFO];
    MsgNpAccountInfo {
        header: MsgHeader::new(SZ_NP_ACCOUNT_INFO, opcodes::NP_REQ_SAVE_ACCOUNT, 0),
        account: AccountFile::default(),
        session: 0,
        state: 0,
    }
    .encode(&mut low_save)
    .expect("enc");
    assert!(dispatch_admin_packet(&mut state, &mut store, 1, &low_save).await);
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &low_save).await);
}

#[tokio::test]
async fn world_server_change_ranking_and_char_errors() {
    let (mut state, mut store) = make_state();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_new_account_pkt(3, "EDGE2", "pw")).await);
    let mut sec = vec![0u8; SZ_ACCOUNT_SECURE];
    MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, 3).encode(&mut sec);
    sec[12..28].copy_from_slice(&write_cstr::<16>(b"1234"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    sec[28] = 1;
    sec[12..28].copy_from_slice(&write_cstr::<16>(b"5678"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);

    let mut create_char = vec![0u8; SZ_CREATE_CHARACTER];
    MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, 3).encode(&mut create_char);
    put_i32(&mut create_char, 12, 0);
    create_char[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"SrvHero"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);

    // Create character edge errors (bad slot, bad class, reserved name, busy slot, dup name)
    put_i32(&mut create_char, 12, 9);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);
    put_i32(&mut create_char, 12, 1);
    put_i32(&mut create_char, 32, 99);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);
    put_i32(&mut create_char, 32, 0);
    create_char[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"KING"));
    assert!(!dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);
    put_i32(&mut create_char, 12, 0);
    create_char[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(b"Valid2"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &create_char).await);

    // ServerChange sets temp_key; re-login with matching tid logs in directly at slot 0
    let mut sch = vec![0u8; SZ_DB_SERVER_CHANGE];
    MsgHeader::new(SZ_DB_SERVER_CHANGE, opcodes::DB_SERVER_CHANGE, 3).encode(&mut sch);
    put_i32(&mut sch, 12, 1);
    put_i32(&mut sch, 16, 0);
    state.outbox.clear();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sch).await);
    let cnf_sch = state.outbox.pop_back().expect("cnf sch");
    let mut tid = [0u8; 52];
    tid.copy_from_slice(&cnf_sch.payload[28..80]);

    assert!(
        dispatch_tmsrv_packet(
            &mut state,
            &mut store,
            0,
            &encode_signal(opcodes::DB_NO_NEED_SAVE, 3, &[])
        )
        .await
    );
    let mut tid_login = vec![0u8; SZ_ACCOUNT_LOGIN];
    MsgAccountLogin {
        header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, 4),
        account_pass: [0; ACCOUNTPASS_LENGTH],
        account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"EDGE2"),
        tid,
        version: 7556,
        force: 0,
        mac: [0; 4],
    }
    .encode(&mut tid_login)
    .expect("enc tid");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &tid_login).await);

    // 3. Remaining world_handlers opcodes + ranking displacement + NP_REQ_ACCOUNT by char_name
    let mut prim = vec![0u8; 32];
    MsgHeader::new(32, opcodes::DB_PRIMARY_ACCOUNT, 4).encode(&mut prim);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &prim).await);

    for op in [
        opcodes::DB_ACTIVATE_PIN_CODE,
        opcodes::DB_CAPSULE_INFO,
        opcodes::DB_PUT_IN_CAPSULE,
        opcodes::DB_OUT_CAPSULE,
    ] {
        assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &encode_signal(op, 4, &[])).await);
    }

    let mut notice = vec![0u8; 108];
    MsgHeader::new(108, opcodes::DB_NOTICE, 4).encode(&mut notice);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &notice).await);
    let mut tr = vec![0u8; 160];
    MsgHeader::new(160, opcodes::MAGIC_TRUMPET, 4).encode(&mut tr);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &tr).await);
    let mut impl_p = vec![0u8; 112];
    MsgHeader::new(112, opcodes::MESSAGE_DB_IMPLE, 4).encode(&mut impl_p);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &impl_p).await);
    let mut rec_p = vec![0u8; 268];
    MsgHeader::new(268, opcodes::MESSAGE_DB_RECORD, 4).encode(&mut rec_p);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &rec_p).await);
    let mut tp_p = vec![0u8; 52];
    MsgHeader::new(52, opcodes::REQ_TRANSPER, 4).encode(&mut tp_p);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &tp_p).await);
    let mut gi_p = vec![0u8; SZ_GUILD_INFO];
    MsgHeader::new(SZ_GUILD_INFO, opcodes::GUILD_INFO, 4).encode(&mut gi_p);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &gi_p).await);
    let mut ga_p = vec![0u8; SZ_GUILD_ALLY];
    MsgHeader::new(SZ_GUILD_ALLY, opcodes::GUILD_ALLY, 4).encode(&mut ga_p);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &ga_p).await);
    assert!(
        dispatch_tmsrv_packet(
            &mut state,
            &mut store,
            0,
            &encode_signal(opcodes::DB_ITEM_DAY_LOG, 4, &[10])
        )
        .await
    );
    assert!(
        dispatch_tmsrv_packet(
            &mut state,
            &mut store,
            0,
            &encode_signal(opcodes::DB_ITEM_DAY_LOG, 4, &[-1])
        )
        .await
    );

    // Fill ranking beyond MAX_RANK_INDEX to hit full-table displacement + individual rank neighbors
    for r in 0..(dbsrv_core::protocol::MAX_RANK_INDEX + 5) {
        let mut rkp = vec![0u8; SZ_UPDATE_EXP_RANKING];
        let mut nm = [0u8; NAME_LENGTH];
        let s = format!("Ranker{r}");
        nm[..s.len()].copy_from_slice(s.as_bytes());
        MsgUpdateExpRanking {
            header: MsgHeader::new(SZ_UPDATE_EXP_RANKING, opcodes::UPDATE_EXP_RANKING, 4),
            rank_info: RankEntry::from_parts(&nm, (r as i64 + 1) * 1000, 1, 350, 0),
        }
        .encode(&mut rkp)
        .expect("enc rk");
        assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &rkp).await);
    }
    if let Some(ri) = state.ranking.find_index(&write_cstr::<NAME_LENGTH>(b"Ranker200")) {
        let my_rk = RankEntry::from_parts(&write_cstr::<NAME_LENGTH>(b"Ranker200"), 201_000, 1, 350, 0);
        dbsrv::state::world_handlers::send_individual_rank(&mut state, Some(ri), 0, 4, &my_rk);
    }
    assert!(
        dispatch_tmsrv_packet(
            &mut state,
            &mut store,
            0,
            &encode_signal(opcodes::DB_UPDATE_SAPPHIRE, 0, &[0])
        )
        .await
    );
    // Arch bad class & delete high-level guard & duplicate char fail
    let mut bad_arch = vec![0u8; SZ_CREATE_ARCH_CHARACTER];
    MsgHeader::new(SZ_CREATE_ARCH_CHARACTER, opcodes::DB_CREATE_ARCH_CHARACTER, 4).encode(&mut bad_arch);
    bad_arch[12..18].copy_from_slice(b"BadArc");
    put_i32(&mut bad_arch, 28, 9);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &bad_arch).await);
    let mut dup_cc = vec![0u8; SZ_CREATE_CHARACTER];
    MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, 4).encode(&mut dup_cc);
    put_i32(&mut dup_cc, 12, 2);
    dup_cc[16..23].copy_from_slice(b"SrvHero");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &dup_cc).await);
    // Truncated / malformed / out-of-range id guards across all handlers
    assert!(!dispatch_tmsrv_packet(&mut state, &mut store, 0, &[0u8; 4]).await);
    assert!(!dbsrv::state::world_handlers::dispatch_world_packet(&mut state, &mut store, 0, &[0u8; 4]).await);
    assert!(!dispatch_admin_packet(&mut state, &mut store, 0, &[0u8; 4]).await);
    for op in [
        opcodes::DB_NEW_ACCOUNT,
        opcodes::DB_ACCOUNT_LOGIN,
        opcodes::DB_CHARACTER_LOGIN,
        opcodes::DB_CREATE_CHARACTER,
        opcodes::DB_DELETE_CHARACTER,
        opcodes::DB_SAVE_MOB,
        opcodes::DB_NO_NEED_SAVE,
        opcodes::ACCOUNT_SECURE,
        opcodes::DB_CREATE_ARCH_CHARACTER,
        opcodes::DB_SERVER_CHANGE,
    ] {
        let short = encode_signal(op, 1, &[]);
        let _ = dispatch_tmsrv_packet(&mut state, &mut store, 0, &short[..short.len().min(12)]).await;
        let big_id = encode_signal(op, 9999, &[]);
        let _ = dispatch_tmsrv_packet(&mut state, &mut store, 0, &big_id).await;
    }
    for op in [
        opcodes::NP_ID_PASS,
        opcodes::NP_REQ_ACCOUNT,
        opcodes::NP_REQ_SAVE_ACCOUNT,
        opcodes::NP_DISABLE,
        opcodes::NP_ENABLE,
        0x7FFF,
    ] {
        let short = encode_signal(op, 0, &[]);
        let _ = dispatch_admin_packet(&mut state, &mut store, 0, &short).await;
    }
    state.push_store_logs(vec![("store_log".into(), "EDGE2".into())]);
    // Check character login with neighbor rank above & below + NP checks for online & missing accounts
    let mut np_dis_miss = vec![0u8; SZ_NP_ENABLE];
    MsgHeader::new(SZ_NP_ENABLE, opcodes::NP_DISABLE, 0).encode(&mut np_dis_miss);
    np_dis_miss[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"NO_ACCOUNT"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &np_dis_miss).await);
    let mut np_en_online = vec![0u8; SZ_NP_ENABLE];
    MsgHeader::new(SZ_NP_ENABLE, opcodes::NP_ENABLE, 0).encode(&mut np_en_online);
    np_en_online[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"EDGE2"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &np_en_online).await);
    let mut np_save_online = vec![0u8; SZ_NP_ACCOUNT_INFO];
    let mut f_on = AccountFile::default();
    f_on.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"EDGE2");
    MsgNpAccountInfo {
        header: MsgHeader::new(SZ_NP_ACCOUNT_INFO, opcodes::NP_REQ_SAVE_ACCOUNT, 0),
        account: f_on,
        session: 0,
        state: 0,
    }
    .encode(&mut np_save_online)
    .expect("enc");
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &np_save_online).await);
    // Re-send existing ranker with higher score
    let mut rkp_up = vec![0u8; SZ_UPDATE_EXP_RANKING];
    MsgUpdateExpRanking {
        header: MsgHeader::new(SZ_UPDATE_EXP_RANKING, opcodes::UPDATE_EXP_RANKING, 4),
        rank_info: RankEntry::from_parts(&write_cstr::<NAME_LENGTH>(b"Ranker2"), 999_999, 2, 400, 0),
    }
    .encode(&mut rkp_up)
    .expect("enc rk");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &rkp_up).await);
}

#[tokio::test]
async fn save_login_account_error_paths_and_swap() {
    let (mut state, mut store) = make_state();
    // Create SWAPACC with Equip[13] = 774 and 775 to exercise maybe_swap_character_names on login
    let mut acc = AccountFile::default();
    acc.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"SWAPACC");
    acc.info.account_pass = write_cstr::<ACCOUNTPASS_LENGTH>(b"pw");
    acc.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"LeftMob");
    acc.chars[0].equip[13].index = 774;
    acc.chars[1].mob_name = write_cstr::<NAME_LENGTH>(b"RightMob");
    acc.chars[1].equip[13].index = 775;
    let _ = store.save(&acc, false, &[]).await;

    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(1, "SWAPACC", "pw", 0)).await);
    let idx = SessionIdx::from_conn_user(0, 1).expect("idx");
    assert_eq!(
        read_cstr(&state.sessions.get(idx).unwrap().file.chars[0].mob_name),
        "RightMob"
    );

    // Bad tid + missing account + truncated packets in login_handlers
    let mut bad_tid = build_login_pkt(2, "SWAPACC", "pw", 0);
    bad_tid[44] = b'X';
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &bad_tid).await);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(2, "NO_SUCH", "pw", 0)).await);
    assert!(!dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(2, "COM1", "pw", 0)).await);
    assert!(!dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_new_account_pkt(2, "COM1", "pw")).await);

    // Character login error paths: unsecure, bad slot, empty slot, valid slot
    let mut cl = vec![0u8; SZ_CHARACTER_LOGIN];
    MsgHeader::new(SZ_CHARACTER_LOGIN, opcodes::DB_CHARACTER_LOGIN, 1).encode(&mut cl);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);
    let mut sec = vec![0u8; SZ_ACCOUNT_SECURE];
    MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, 1).encode(&mut sec);
    sec[28] = 1; // change error when !secure
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    sec[28] = 0;
    sec[12..28].copy_from_slice(&write_cstr::<16>(b"1234"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    put_i32(&mut cl, 12, 9);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);
    put_i32(&mut cl, 12, 3);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);
    put_i32(&mut cl, 12, 0);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);

    // Save mob error paths: err,savemob3 (missing id=9), err,savemob1 (no active slot on id=2), savenquit1/2
    let mut sm = vec![0u8; SZ_SAVE_MOB];
    MsgHeader::new(SZ_SAVE_MOB, opcodes::DB_SAVE_MOB, 9).encode(&mut sm);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sm).await);
    MsgHeader::new(SZ_SAVE_MOB, opcodes::SAVING_QUIT, 1).encode(&mut sm);
    sm[2084..2100].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"WRONGACC"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sm).await);

    // Login again + select slot 0 + wrong slot in SAVING_QUIT -> savenquit2
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(1, "SWAPACC", "pw", 0)).await);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cl).await);
    MsgHeader::new(SZ_SAVE_MOB, opcodes::SAVING_QUIT, 1).encode(&mut sm);
    sm[2084..2100].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"SWAPACC"));
    put_i32(&mut sm, 12, 2);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sm).await);

    // Delete error paths & Arch full-slot error path
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_login_pkt(5, "SWAPACC", "pw", 0)).await);
    let mut del = vec![0u8; SZ_DELETE_CHARACTER];
    MsgHeader::new(SZ_DELETE_CHARACTER, opcodes::DB_DELETE_CHARACTER, 5).encode(&mut del);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &del).await); // !secure
    MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, 5).encode(&mut sec);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &sec).await);
    put_i32(&mut del, 12, 9);
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &del).await); // bad slot
    put_i32(&mut del, 12, 0);
    del[32..48].copy_from_slice(&write_cstr::<ACCOUNTPASS_LENGTH>(b"badpw"));
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &del).await); // wrong pass

    // Fill remaining 2 char slots, then DB_CREATE_ARCH_CHARACTER fails with DB_CNF_ARCH_FAIL
    for s in 2..4 {
        let mut cc = vec![0u8; SZ_CREATE_CHARACTER];
        MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, 5).encode(&mut cc);
        put_i32(&mut cc, 12, s);
        let nm = format!("Fill{s}");
        cc[16..16 + nm.len()].copy_from_slice(nm.as_bytes());
        assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &cc).await);
    }
    let mut arch = vec![0u8; SZ_CREATE_ARCH_CHARACTER];
    MsgHeader::new(SZ_CREATE_ARCH_CHARACTER, opcodes::DB_CREATE_ARCH_CHARACTER, 5).encode(&mut arch);
    arch[12..18].copy_from_slice(b"NoSlot");
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &arch).await);
}

#[tokio::test]
async fn admin_save_offline_and_req_by_charname() {
    let (mut state, mut store) = make_state();
    assert!(dispatch_tmsrv_packet(&mut state, &mut store, 0, &build_new_account_pkt(6, "OFLACC", "pw")).await);
    let _ = store.create_character("OFLACC", "OflHero").await;
    assert!(
        dispatch_tmsrv_packet(
            &mut state,
            &mut store,
            0,
            &encode_signal(opcodes::DB_NO_NEED_SAVE, 6, &[])
        )
        .await
    );

    let mut idp = vec![0u8; SZ_NP_ID_PASS];
    MsgHeader::new(SZ_NP_ID_PASS, opcodes::NP_ID_PASS, 0).encode(&mut idp);
    idp[12..28].copy_from_slice(&write_cstr::<ACCOUNTNAME_LENGTH>(b"admin1"));
    idp[32..48].copy_from_slice(&write_cstr::<ACCOUNTPASS_LENGTH>(b"ADMPASS"));
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &idp).await);

    let mut req = vec![0u8; SZ_NP_REQ_ACCOUNT];
    MsgHeader::new(SZ_NP_REQ_ACCOUNT, opcodes::NP_REQ_ACCOUNT, 0).encode(&mut req);
    req[28..35].copy_from_slice(b"OflHero");
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &req).await);

    let mut save = vec![0u8; SZ_NP_ACCOUNT_INFO];
    let mut file = AccountFile::default();
    file.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(b"OFLACC");
    MsgNpAccountInfo {
        header: MsgHeader::new(SZ_NP_ACCOUNT_INFO, opcodes::NP_REQ_SAVE_ACCOUNT, 0),
        account: file,
        session: 0,
        state: 0,
    }
    .encode(&mut save)
    .expect("enc");
    assert!(dispatch_admin_packet(&mut state, &mut store, 0, &save).await);
}
