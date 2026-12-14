//! Direct PostgreSQL (`PgStore`) and concurrent per-account `AccountExecutor` integration tests.

use std::path::PathBuf;
use std::time::Duration;

use dbsrv::runtime::async_ops::{AccountExecutor, apply_completion, dispatch_tm_packet_pg};
use dbsrv::runtime::config::apply_world_state_from_db;
use dbsrv::state::DbServerState;
use dbsrv::storage::w2db_helpers::write_pending;
use dbsrv::storage::{PgStore, SaveReplyMeta, StorageBackend, StoreStatus};
use dbsrv::wire::account_packets::{MsgSaveMob, SZ_ACCOUNT_SECURE, SZ_CREATE_CHARACTER, SZ_SAVE_MOB};
use dbsrv::wire::login_packets::{MsgAccountLogin, SZ_ACCOUNT_LOGIN};
use dbsrv::wire::{MAX_ITEM_HANDOFF, MsgHeader, opcodes, read_cstr, write_cstr, write_numeric_token, write_upper_cstr};
use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::{Item, ItemEffect, ItemHandoff};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, MAX_SERVER, NAME_LENGTH};
use dbsrv_core::serials::SerialSlots;
use dbsrv_core::sessions::SessionIdx;
use sqlx::PgPool;
use tokio::sync::mpsc;
use w2db::model::Account;

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "dbsrv_pg_test_{tag}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn item(idx: i16, ef: u8, ev: u8) -> Item {
    Item::new(
        idx,
        [
            ItemEffect { effect: ef, value: ev },
            ItemEffect::default(),
            ItemEffect::default(),
        ],
    )
}

fn build_login_pkt(id: u16, acc: &str, pass: &str, force: i32) -> Vec<u8> {
    let mut buf = vec![0u8; SZ_ACCOUNT_LOGIN];
    MsgAccountLogin {
        header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, id),
        account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(pass.as_bytes()),
        account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(acc.as_bytes()),
        tid: [0; 52],
        version: 7556,
        force,
        mac: [1, 2, 3, id as i32],
    }
    .encode(&mut buf)
    .expect("enc login");
    buf
}

fn build_secure_pkt(id: u16, tok: &str, change: u8) -> Vec<u8> {
    let mut buf = vec![0u8; SZ_ACCOUNT_SECURE];
    MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, id).encode(&mut buf);
    buf[12..28].copy_from_slice(&write_cstr::<16>(tok.as_bytes()));
    buf[28] = change;
    buf
}

fn build_create_char_pkt(id: u16, slot: i32, name: &str, mob_class: i32) -> Vec<u8> {
    let mut buf = vec![0u8; SZ_CREATE_CHARACTER];
    MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, id).encode(&mut buf);
    buf[12..16].copy_from_slice(&slot.to_le_bytes());
    buf[16..32].copy_from_slice(&write_cstr::<NAME_LENGTH>(name.as_bytes()));
    buf[32..36].copy_from_slice(&mob_class.to_le_bytes());
    buf
}

fn build_save_pkt(id: u16, acc: &str, slot: i32, file: &AccountFile, is_quit: bool) -> Vec<u8> {
    let kind = if is_quit {
        opcodes::SAVING_QUIT
    } else {
        opcodes::DB_SAVE_MOB
    };
    let mut buf = vec![0u8; SZ_SAVE_MOB];
    MsgSaveMob {
        header: MsgHeader::new(SZ_SAVE_MOB, kind, id),
        slot,
        mob: file.chars[slot as usize].clone(),
        cargo: file.cargo,
        coin: file.coin,
        short_skill: file.short_skill[slot as usize],
        account_name: write_upper_cstr::<ACCOUNTNAME_LENGTH>(acc.as_bytes()),
        export: 0,
        extra: file.mob_extra[slot as usize],
        affect: file.affects[slot as usize],
        donate: file.donate,
        handoff_count: 0,
        handoff: [ItemHandoff {
            from_account: [0; 16],
            from_char: 0,
            from_carry: 0,
            item: Item::empty(),
        }; MAX_ITEM_HANDOFF],
    }
    .encode(&mut buf)
    .expect("enc save");
    buf
}

#[sqlx::test(migrations = "../w2db/migrations")]
async fn pg_store_login_save_handoff_dupe_numeric_delete_and_clear_channel(pool: PgPool) {
    let dir = temp_dir("core");
    let pg = PgStore::from_pool(pool.clone(), &dir);

    assert_eq!(pg.create_account("ANA", "pw1", false).await.0, StoreStatus::Ok);
    assert_eq!(pg.create_account("BETO", "pw2", false).await.0, StoreStatus::Ok);

    let (st, ana_opt, _, _) = pg.login("ANA", "pw1").await;
    assert_eq!(st, StoreStatus::Ok);
    let mut ana = ana_opt.expect("ana");
    ana.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"AnaHero");
    ana.chars[0].carry[0] = item(1200, 43, 9);
    ana.info.numeric_token = write_numeric_token(b"123456");

    let (st, meta, _) = pg.save(&ana, false, &[]).await;
    assert_eq!(st, StoreStatus::Ok);
    assert_eq!(meta.dupe_suspects, 0);

    // Numeric password persisted via hash and verified through Postgres.
    pg.forget("ANA");
    assert_eq!(pg.check_numeric("ANA", "999999").await.0, StoreStatus::WrongPassword);
    assert_eq!(pg.check_numeric("ANA", "123456").await.0, StoreStatus::Ok);
    // Re-login to repopulate SerialCoordinator.
    let (st, ana_opt, _, _) = pg.login("ANA", "pw1").await;
    assert_eq!(st, StoreStatus::Ok);
    let mut ana = ana_opt.expect("ana2");

    let (st, beto_opt, _, _) = pg.login("BETO", "pw2").await;
    assert_eq!(st, StoreStatus::Ok);
    let mut beto = beto_opt.expect("beto");
    beto.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"BetoHero");
    beto.chars[0].carry[0] = item(1300, 61, 7);
    assert_eq!(pg.save(&beto, false, &[]).await.0, StoreStatus::Ok);

    // Legitimate trade: Ana receives Beto's item(1300) with handoff, Beto drops it.
    let traded = beto.chars[0].carry[0];
    ana.chars[0].carry[1] = traded;
    let handoff = ItemHandoff {
        from_account: write_upper_cstr::<ACCOUNTNAME_LENGTH>(b"BETO"),
        from_char: 0,
        from_carry: 0,
        item: traded,
    };
    let (st, meta_a, _) = pg.save(&ana, false, &[handoff]).await;
    assert_eq!(st, StoreStatus::Ok);
    assert_eq!(meta_a.dupe_suspects, 0);

    // Now Beto saves STILL holding item(1300) -> forced dupe must be flagged!
    let (st, meta_b, _) = pg.save(&beto, false, &[]).await;
    assert_eq!(st, StoreStatus::Ok);
    assert_eq!(meta_b.dupe_suspects, 1, "dupe must be detected when giver retains item");

    // Delete character works directly in Postgres.
    let (st, owner, slot, _) = pg.find_character("AnaHero").await;
    assert_eq!(st, StoreStatus::Ok);
    assert_eq!(owner, "ANA");
    assert_eq!(slot, 0);
    assert_eq!(pg.delete_character("ANA", 0).await.0, StoreStatus::Ok);
    assert_eq!(pg.find_character("AnaHero").await.0, StoreStatus::NoAccount);

    // clear_channel clears online_since in Postgres.
    let mut state = DbServerState::default();
    state.tmsrv_connected[0] = true;
    let mut store = StorageBackend::Pg(pg.clone());
    let idx = SessionIdx::from_conn_user(0, 1).unwrap();
    dbsrv::state::session_ops::add_account_session(&mut state, &mut store, idx, beto, [0; 4]).await;
    let online_before: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT online_since FROM accounts WHERE name = 'BETO'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(online_before.is_some());

    state.clear_channel(0, &mut store).await;
    let online_after: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT online_since FROM accounts WHERE name = 'BETO'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(online_after.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}

#[sqlx::test(migrations = "../w2db/migrations")]
async fn pg_store_pending_json_has_no_secrets_and_recovers_cleanly(pool: PgPool) {
    let dir = temp_dir("pending");
    let pg = PgStore::from_pool(pool.clone(), &dir);

    assert_eq!(
        pg.create_account("RECACC", "SuperSecretPw9", false).await.0,
        StoreStatus::Ok
    );
    assert_eq!(
        w2db::store::set_numeric_by_name(&pool, b"RECACC", b"654321")
            .await
            .unwrap(),
        w2db::model::Status::Ok
    );
    sqlx::query("UPDATE accounts SET discord_id = '99887766' WHERE name = 'RECACC'")
        .execute(&pool)
        .await
        .unwrap();

    let (st, acc_opt, _, _) = pg.login("RECACC", "SuperSecretPw9").await;
    assert_eq!(st, StoreStatus::Ok);
    let mut file = acc_opt.expect("file");
    file.info.numeric_token = write_numeric_token(b"654321");
    file.coin = 77_777;
    file.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"RecHero");
    file.chars[0].carry[0] = item(1400, 43, 5);

    let db_ver: i64 = sqlx::query_scalar("SELECT version FROM accounts WHERE name = 'RECACC'")
        .fetch_one(&pool)
        .await
        .unwrap();
    let model = Account::from_account_file(&file, &SerialSlots::default(), db_ver as u64);
    let mut meta = SaveReplyMeta::default();
    let mut logs = Vec::new();
    write_pending(&dir, &model, true, "saída", "RECACC", &mut meta, &mut logs);
    assert_eq!(meta.w2db_pending, 1);

    let pending_path = dir.join("w2db_pending/RECACC.json");
    assert!(pending_path.is_file());
    let raw_json = std::fs::read_to_string(&pending_path).expect("read pending json");
    assert!(
        !raw_json.contains("SuperSecretPw9"),
        "plaintext password must never appear in w2db_pending/*.json"
    );
    assert!(
        !raw_json.contains("654321"),
        "plaintext numeric password must never appear in w2db_pending/*.json"
    );

    // Recover via w2db::transfer::recover_pending_path.
    let rep = w2db::transfer::recover_pending_path(&pool, &pending_path, false, false, true)
        .await
        .expect("recover pending");
    assert_eq!(rep.applied, 1);
    assert!(!pending_path.exists(), "--remove deletes recovered pending file");

    // Verify coin, character, password, numeric, and discord_id were all preserved.
    let (st, reloaded_opt, _, _) = pg.login("RECACC", "SuperSecretPw9").await;
    assert_eq!(st, StoreStatus::Ok);
    let reloaded = reloaded_opt.expect("reloaded");
    assert_eq!(reloaded.coin, 77_777);
    assert_eq!(read_cstr(&reloaded.chars[0].mob_name), "RecHero");
    assert_eq!(pg.check_numeric("RECACC", "654321").await.0, StoreStatus::Ok);
    let discord_id: Option<String> = sqlx::query_scalar("SELECT discord_id FROM accounts WHERE name = 'RECACC'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(discord_id.as_deref(), Some("99887766"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[sqlx::test(migrations = "../w2db/migrations")]
async fn pg_store_world_state_persists_guilds_config_and_ranking(pool: PgPool) {
    let dir = temp_dir("world");
    let pg = PgStore::from_pool(pool.clone(), &dir);

    // Save world config, guild info, ally, and war directly via w2db::store.
    w2db::store::save_world_config(
        &pool,
        0,
        DbConfig {
            sapphire: 32,
            last_capsule: 99,
        },
    )
    .await
    .unwrap();
    let ginfo = GuildInfo {
        fame: 420,
        clan: 7,
        citizen: 1,
        sub1: 2,
        sub2: 3,
        sub3: 4,
    };
    w2db::store::upsert_guild_info(&pool, 55, ginfo).await.unwrap();
    w2db::store::set_guild_ally(&pool, 55, 77).await.unwrap();
    w2db::store::set_guild_war(&pool, 55, 88).await.unwrap();

    // Seed two characters with different EXP for GrindRanking hydration.
    assert_eq!(pg.create_account("R1", "pw", false).await.0, StoreStatus::Ok);
    let (_, f1_opt, _, _) = pg.login("R1", "pw").await;
    let mut f1 = f1_opt.unwrap();
    f1.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"TopGrinder");
    f1.chars[0].exp = 9_999_999;
    f1.chars[0].base_score.level = 350;
    f1.mob_extra[0].class_master = 1; // ARCH
    assert_eq!(pg.save(&f1, false, &[]).await.0, StoreStatus::Ok);

    let (cfg, guilds, ranking) = pg.load_world_state(0).await.expect("load world state");
    let mut state = DbServerState::default();
    apply_world_state_from_db(&mut state, cfg, &guilds, &ranking);

    assert_eq!(state.config.sapphire, 32);
    assert_eq!(state.config.last_capsule, 99);
    assert_eq!(state.guild_info[55], ginfo);
    assert_eq!(state.guild_ally[55], 77);
    assert_eq!(state.guild_war[55], 88);
    assert!(
        state.ranking.find_index(b"TopGrinder").is_some(),
        "ranking must be hydrated from characters table on boot"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[sqlx::test(migrations = "../w2db/migrations")]
async fn account_executor_concurrent_logins_char_failure_isolation_and_drain(pool: PgPool) {
    let dir = temp_dir("exec");
    let pg = PgStore::from_pool(pool.clone(), &dir);

    for i in 1..=6 {
        let name = format!("CONC{i}");
        assert_eq!(pg.create_account(&name, "pass123", false).await.0, StoreStatus::Ok);
    }

    let mut state = DbServerState::default();
    state.tmsrv_connected[0] = true;
    let mut store = StorageBackend::Pg(pg.clone());
    let (mut exec, mut done_rx) = AccountExecutor::new(pg.clone());

    // Dispatch 6 logins concurrently across 6 distinct per-account FIFO queues.
    for i in 1..=6u16 {
        let pkt = build_login_pkt(i, &format!("CONC{i}"), "pass123", 0);
        assert!(dispatch_tm_packet_pg(&mut state, &mut store, &mut exec, 0, &pkt).await);
    }

    let mut login_ok = 0usize;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    while login_ok < 6 {
        let comp = tokio::time::timeout_at(deadline, done_rx.recv())
            .await
            .expect("concurrent logins timed out")
            .expect("channel open");
        apply_completion(comp, &mut state, &mut exec).await;
        while let Some(out) = state.outbox.pop_front() {
            if MsgHeader::decode(&out.payload).unwrap().kind == opcodes::DB_CNF_ACCOUNT_LOGIN {
                login_ok += 1;
            }
        }
    }
    assert_eq!(state.sessions.online_count(), 6);

    // Set numeric password for CONC1 and CONC2 so they can create characters.
    for id in [1u16, 2u16] {
        let sec = build_secure_pkt(id, "1111", 0);
        assert!(dispatch_tm_packet_pg(&mut state, &mut store, &mut exec, 0, &sec).await);
    }
    let mut sec_ok = 0usize;
    while sec_ok < 2 {
        let comp = tokio::time::timeout(Duration::from_secs(5), done_rx.recv())
            .await
            .unwrap()
            .unwrap();
        apply_completion(comp, &mut state, &mut exec).await;
        while let Some(out) = state.outbox.pop_front() {
            if MsgHeader::decode(&out.payload).unwrap().kind == opcodes::ACCOUNT_SECURE {
                sec_ok += 1;
            }
        }
    }

    // CONC1 creates "UniqueHero" -> succeeds.
    let c1 = build_create_char_pkt(1, 0, "UniqueHero", 0);
    assert!(dispatch_tm_packet_pg(&mut state, &mut store, &mut exec, 0, &c1).await);
    loop {
        let comp = tokio::time::timeout(Duration::from_secs(5), done_rx.recv())
            .await
            .unwrap()
            .unwrap();
        apply_completion(comp, &mut state, &mut exec).await;
        if let Some(out) = state.outbox.pop_front() {
            assert_eq!(
                MsgHeader::decode(&out.payload).unwrap().kind,
                opcodes::DB_CNF_NEW_CHARACTER
            );
            break;
        }
    }

    // CONC2 tries to create the same name "UniqueHero" -> MUST fail AND NOT mutate CONC2's RAM file!
    let c2 = build_create_char_pkt(2, 0, "UniqueHero", 0);
    assert!(dispatch_tm_packet_pg(&mut state, &mut store, &mut exec, 0, &c2).await);
    loop {
        let comp = tokio::time::timeout(Duration::from_secs(5), done_rx.recv())
            .await
            .unwrap()
            .unwrap();
        apply_completion(comp, &mut state, &mut exec).await;
        if let Some(out) = state.outbox.pop_front() {
            assert_eq!(
                MsgHeader::decode(&out.payload).unwrap().kind,
                opcodes::DB_NEW_CHARACTER_FAIL
            );
            break;
        }
    }
    let idx2 = SessionIdx::from_conn_user(0, 2).unwrap();
    assert_eq!(
        state.sessions.get(idx2).unwrap().file.chars[0].mob_name[0],
        0,
        "failed character creation must not leave ghost character in RAM"
    );

    // Select slot 0 on CONC1, enqueue SAVING_QUIT with updated coin, and immediately drain executor!
    let idx1 = SessionIdx::from_conn_user(0, 1).unwrap();
    let mut f1 = state.sessions.get(idx1).unwrap().file.clone();
    state.sessions.get_mut(idx1).unwrap().slot = Some(dbsrv_core::sessions::CharacterSlot::new(0).unwrap());
    f1.coin = 543_210;
    let quit_pkt = build_save_pkt(1, "CONC1", 0, &f1, true);
    assert!(dispatch_tm_packet_pg(&mut state, &mut store, &mut exec, 0, &quit_pkt).await);

    let (tm_tx, mut tm_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let mut tm_peers: Vec<(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)> = vec![(0, None); MAX_SERVER];
    tm_peers[0] = (1, Some(tm_tx));
    let admin_peers: Vec<(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)> = vec![(0, None); 10];

    let t_drain = std::time::Instant::now();
    exec.drain(
        &mut done_rx,
        &mut state,
        &tm_peers,
        &admin_peers,
        Duration::from_secs(10),
    )
    .await;
    assert!(
        t_drain.elapsed() < Duration::from_secs(5),
        "drain must finish immediately once workers complete, took {:?}",
        t_drain.elapsed()
    );

    // Drain must have saved CONC1's coin=543_210, cleared online_since, and sent DB_CNF_ACCOUNT_LOGOUT!
    let mut got_logout_cnf = false;
    while let Ok(pkt) = tm_rx.try_recv() {
        if MsgHeader::decode(&pkt).unwrap().kind == opcodes::DB_CNF_ACCOUNT_LOGOUT {
            got_logout_cnf = true;
        }
    }
    assert!(got_logout_cnf, "drain must flush DB_CNF_ACCOUNT_LOGOUT");

    let saved_coin: i32 = sqlx::query_scalar("SELECT cargo_coin FROM accounts WHERE name = 'CONC1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(saved_coin, 543_210);
    let online: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT online_since FROM accounts WHERE name = 'CONC1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(online.is_none());

    let _ = std::fs::remove_dir_all(&dir);
}
