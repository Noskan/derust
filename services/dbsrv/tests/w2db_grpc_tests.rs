//! End-to-end mock `w2db.v1.W2Db` Unix-socket gRPC server tests exercising `W2DbClient` & `StorageBackend::W2Db`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use dbsrv::pb::w2_db_server::{W2Db, W2DbServer};
use dbsrv::pb::{
    self, AccountLoginReply, AccountLoginRequest, CheckNumericPasswordRequest, CreateAccountReply,
    CreateAccountRequest, CreateCharacterRequest, CreateInviteReply, CreateInviteRequest, DeleteCharacterRequest,
    FindCharacterReply, FindCharacterRequest, HealthReply, HealthRequest, LoadAccountReply, LoadAccountRequest,
    ReportBugReply, ReportBugRequest, ResetSessionsRequest, SaveAccountReply, SaveAccountRequest,
    SetNumericPasswordRequest, SetPasswordRequest, SetSessionRequest, Status, StatusReply,
};
use dbsrv::storage::w2db_to_proto::account_to_proto;
use dbsrv::storage::{StorageBackend, StoreStatus};
use dbsrv::wire::write_cstr;
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::{Item, ItemEffect, ItemHandoff};
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH, NAME_LENGTH};
use dbsrv_core::serials::SerialSlots;
use tokio::net::UnixListener;
use tokio_stream::wrappers::UnixListenerStream;
use tonic::{Request, Response};

#[derive(Default)]
struct MockDbState {
    accounts: HashMap<String, (String, pb::Account)>,
    force_version_conflict: usize,
    force_dupe: bool,
    force_rate_limit_bug: bool,
    force_rpc_error: bool,
    next_serial: u64,
    health_ok: bool,
}

#[derive(Clone)]
struct MockW2Db {
    inner: Arc<Mutex<MockDbState>>,
}

#[tonic::async_trait]
impl W2Db for MockW2Db {
    async fn health(&self, _req: Request<HealthRequest>) -> Result<Response<HealthReply>, tonic::Status> {
        let g = self.inner.lock().unwrap();
        Ok(Response::new(HealthReply {
            database_ok: g.health_ok,
            version: "mock-w2db-1.0".into(),
        }))
    }

    async fn create_account(
        &self,
        req: Request<CreateAccountRequest>,
    ) -> Result<Response<CreateAccountReply>, tonic::Status> {
        let r = req.into_inner();
        let name = String::from_utf8_lossy(&r.name).to_ascii_uppercase();
        let pass = String::from_utf8_lossy(&r.password).to_string();
        let mut g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        if g.accounts.contains_key(&name) {
            return Ok(Response::new(CreateAccountReply {
                status: Status::AccountExists as i32,
            }));
        }
        let st = match String::from_utf8_lossy(&r.name).as_bytes() {
            b"ST_NAMETAKEN" => Status::NameTaken,
            b"ST_NUMERIC" => Status::NumericNotSet,
            b"ST_INVALID" => Status::Invalid,
            b"ST_UNSPEC" => Status::Unspecified,
            _ => Status::Ok,
        };
        if st != Status::Ok {
            return Ok(Response::new(CreateAccountReply { status: st as i32 }));
        }
        let mut acc = AccountFile::default();
        acc.info.account_name = write_cstr::<ACCOUNTNAME_LENGTH>(name.as_bytes());
        let pb_acc = account_to_proto(&acc, &SerialSlots::default(), 1);
        g.accounts.insert(name, (pass, pb_acc));
        Ok(Response::new(CreateAccountReply {
            status: Status::Ok as i32,
        }))
    }

    async fn account_login(
        &self,
        req: Request<AccountLoginRequest>,
    ) -> Result<Response<AccountLoginReply>, tonic::Status> {
        let r = req.into_inner();
        let name = String::from_utf8_lossy(&r.name).to_ascii_uppercase();
        let pass = String::from_utf8_lossy(&r.password).to_string();
        if name == "LOCKEDACC" {
            return Ok(Response::new(AccountLoginReply {
                status: Status::Locked as i32,
                account: None,
                lock_seconds: 30,
            }));
        }
        if name == "BANNEDACC" {
            return Ok(Response::new(AccountLoginReply {
                status: Status::Banned as i32,
                account: None,
                lock_seconds: 0,
            }));
        }
        let g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        let Some((pw, acc)) = g.accounts.get(&name) else {
            return Ok(Response::new(AccountLoginReply {
                status: Status::NoAccount as i32,
                account: None,
                lock_seconds: 0,
            }));
        };
        if pw != &pass {
            return Ok(Response::new(AccountLoginReply {
                status: Status::WrongPassword as i32,
                account: None,
                lock_seconds: 0,
            }));
        }
        Ok(Response::new(AccountLoginReply {
            status: Status::Ok as i32,
            account: Some(acc.clone()),
            lock_seconds: 0,
        }))
    }

    async fn load_account(
        &self,
        req: Request<LoadAccountRequest>,
    ) -> Result<Response<LoadAccountReply>, tonic::Status> {
        let name = String::from_utf8_lossy(&req.into_inner().name).to_ascii_uppercase();
        let g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        let Some((_, acc)) = g.accounts.get(&name) else {
            return Ok(Response::new(LoadAccountReply {
                status: Status::NoAccount as i32,
                account: None,
            }));
        };
        Ok(Response::new(LoadAccountReply {
            status: Status::Ok as i32,
            account: Some(acc.clone()),
        }))
    }

    async fn set_password(&self, req: Request<SetPasswordRequest>) -> Result<Response<StatusReply>, tonic::Status> {
        let r = req.into_inner();
        let name = String::from_utf8_lossy(&r.name).to_ascii_uppercase();
        let mut g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        let Some((pw, _)) = g.accounts.get_mut(&name) else {
            return Ok(Response::new(StatusReply {
                status: Status::NoAccount as i32,
            }));
        };
        *pw = String::from_utf8_lossy(&r.password).to_string();
        Ok(Response::new(StatusReply {
            status: Status::Ok as i32,
        }))
    }

    async fn set_numeric_password(
        &self,
        req: Request<SetNumericPasswordRequest>,
    ) -> Result<Response<StatusReply>, tonic::Status> {
        let r = req.into_inner();
        let name = String::from_utf8_lossy(&r.name).to_ascii_uppercase();
        let mut g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        if let Some((_, acc)) = g.accounts.get_mut(&name) {
            acc.numeric_set = !r.numeric.is_empty();
            return Ok(Response::new(StatusReply {
                status: Status::Ok as i32,
            }));
        }
        Ok(Response::new(StatusReply {
            status: Status::NoAccount as i32,
        }))
    }

    async fn check_numeric_password(
        &self,
        req: Request<CheckNumericPasswordRequest>,
    ) -> Result<Response<StatusReply>, tonic::Status> {
        if self.inner.lock().unwrap().force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        let r = req.into_inner();
        let status = if r.numeric == b"1234" {
            Status::Ok
        } else {
            Status::WrongPassword
        };
        Ok(Response::new(StatusReply { status: status as i32 }))
    }

    async fn set_session(&self, _req: Request<SetSessionRequest>) -> Result<Response<StatusReply>, tonic::Status> {
        if self.inner.lock().unwrap().force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        Ok(Response::new(StatusReply {
            status: Status::Ok as i32,
        }))
    }

    async fn reset_sessions(
        &self,
        _req: Request<ResetSessionsRequest>,
    ) -> Result<Response<StatusReply>, tonic::Status> {
        if self.inner.lock().unwrap().force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        Ok(Response::new(StatusReply {
            status: Status::Ok as i32,
        }))
    }

    async fn save_account(
        &self,
        req: Request<SaveAccountRequest>,
    ) -> Result<Response<SaveAccountReply>, tonic::Status> {
        let r = req.into_inner();
        let mut g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        if g.force_version_conflict > 0 {
            g.force_version_conflict -= 1;
            return Ok(Response::new(SaveAccountReply {
                status: Status::VersionConflict as i32,
                version: 0,
                assigned: vec![],
                dupe_suspects: vec![],
            }));
        }
        let Some(mut acc) = r.account else {
            return Ok(Response::new(SaveAccountReply {
                status: Status::Invalid as i32,
                ..Default::default()
            }));
        };
        let name = String::from_utf8_lossy(&acc.name).to_ascii_uppercase();
        acc.version += 1;
        let mut assigned = Vec::new();
        for ch in &mut acc.characters {
            for it in &mut ch.equip {
                if it.serial == 0 {
                    g.next_serial += 1;
                    it.serial = g.next_serial;
                    assigned.push(pb::AssignedSerial {
                        container: pb::Container::Equip as i32,
                        character_slot: ch.slot,
                        slot: it.slot,
                        serial: it.serial,
                    });
                }
            }
            for it in &mut ch.carry {
                if it.serial == 0 {
                    g.next_serial += 1;
                    it.serial = g.next_serial;
                    assigned.push(pb::AssignedSerial {
                        container: pb::Container::Carry as i32,
                        character_slot: ch.slot,
                        slot: it.slot,
                        serial: it.serial,
                    });
                }
            }
        }
        for it in &mut acc.cargo {
            if it.serial == 0 {
                g.next_serial += 1;
                it.serial = g.next_serial;
                assigned.push(pb::AssignedSerial {
                    container: pb::Container::Cargo as i32,
                    character_slot: 0,
                    slot: it.slot,
                    serial: it.serial,
                });
            }
        }
        let dupe_suspects = if g.force_dupe {
            g.force_dupe = false;
            vec![777_888]
        } else {
            vec![]
        };
        let ver = acc.version;
        if let Some((_, stored)) = g.accounts.get_mut(&name) {
            *stored = acc;
        }
        Ok(Response::new(SaveAccountReply {
            status: Status::Ok as i32,
            version: ver,
            assigned,
            dupe_suspects,
        }))
    }

    async fn create_character(
        &self,
        _req: Request<CreateCharacterRequest>,
    ) -> Result<Response<SaveAccountReply>, tonic::Status> {
        Ok(Response::new(SaveAccountReply {
            status: Status::Ok as i32,
            version: 2,
            ..Default::default()
        }))
    }

    async fn delete_character(
        &self,
        _req: Request<DeleteCharacterRequest>,
    ) -> Result<Response<SaveAccountReply>, tonic::Status> {
        if self.inner.lock().unwrap().force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        Ok(Response::new(SaveAccountReply {
            status: Status::Ok as i32,
            version: 3,
            ..Default::default()
        }))
    }

    async fn find_character(
        &self,
        req: Request<FindCharacterRequest>,
    ) -> Result<Response<FindCharacterReply>, tonic::Status> {
        let cname = String::from_utf8_lossy(&req.into_inner().name).to_ascii_uppercase();
        let g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        for (acc_name, (_, acc)) in &g.accounts {
            for ch in &acc.characters {
                if String::from_utf8_lossy(&ch.name).to_ascii_uppercase() == cname {
                    return Ok(Response::new(FindCharacterReply {
                        status: Status::Ok as i32,
                        account_name: acc_name.as_bytes().to_vec(),
                        slot: ch.slot,
                    }));
                }
            }
        }
        Ok(Response::new(FindCharacterReply {
            status: Status::NoAccount as i32,
            ..Default::default()
        }))
    }

    async fn create_invite(
        &self,
        _req: Request<CreateInviteRequest>,
    ) -> Result<Response<CreateInviteReply>, tonic::Status> {
        Ok(Response::new(CreateInviteReply {
            code: "INV-0001".into(),
        }))
    }

    async fn report_bug(&self, _req: Request<ReportBugRequest>) -> Result<Response<ReportBugReply>, tonic::Status> {
        let g = self.inner.lock().unwrap();
        if g.force_rpc_error {
            return Err(tonic::Status::unavailable("mock db down"));
        }
        if g.force_rate_limit_bug {
            return Ok(Response::new(ReportBugReply {
                status: Status::RateLimited as i32,
                id: 0,
            }));
        }
        Ok(Response::new(ReportBugReply {
            status: Status::Ok as i32,
            id: 1,
        }))
    }
}

#[tokio::test]
async fn w2db_grpc_client_covers_crud_save_conflict_dupe_and_pending() {
    let base: PathBuf = std::env::temp_dir().join(format!("dbsrv_mock_w2db_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("mkdir");
    let sock_path = base.join("w2db.sock");
    std::fs::write(base.join("w2db.txt"), sock_path.to_string_lossy().as_bytes()).expect("w2db.txt");

    let shared = Arc::new(Mutex::new(MockDbState {
        next_serial: 10_000,
        health_ok: true,
        ..Default::default()
    }));
    let svc = MockW2Db {
        inner: Arc::clone(&shared),
    };
    let listener = UnixListener::bind(&sock_path).expect("bind uds");
    let incoming = UnixListenerStream::new(listener);
    let srv_handle = tokio::spawn(async move {
        let _ = tonic::transport::Server::builder()
            .add_service(W2DbServer::new(svc))
            .serve_with_incoming(incoming)
            .await;
    });

    // Give server task one yield to poll accept loop.
    tokio::task::yield_now().await;

    let (mut backend, log_line) = StorageBackend::connect_from_dir(&base).await.expect("connect");
    assert!(log_line.expect("log").contains("mock-w2db-1.0"));
    assert!(backend.is_w2db());
    let _ = backend.reset_sessions().await;

    assert_eq!(
        backend.create_account("alice", "pw1", None, false).await.0,
        StoreStatus::Ok
    );
    assert_eq!(
        backend.create_account("alice", "pw1", None, false).await.0,
        StoreStatus::Exists
    );
    assert_eq!(backend.login("alice", "bad").await.0, StoreStatus::WrongPassword);
    assert_eq!(backend.login("LOCKEDACC", "x").await.0, StoreStatus::Locked);
    assert_eq!(backend.login("BANNEDACC", "x").await.0, StoreStatus::Banned);
    assert_eq!(backend.login("MISSING", "x").await.0, StoreStatus::NoAccount);

    let (st, maybe_acc, _, _) = backend.login("alice", "pw1").await;
    assert_eq!(st, StoreStatus::Ok);
    let mut acc = maybe_acc.expect("acc");
    acc.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"W2Hero");
    acc.chars[0].carry[0] = Item::new(501, [ItemEffect { effect: 43, value: 9 }; 3]);
    acc.info.numeric_token = write_cstr::<6>(b"1234");
    acc.info.account_pass = write_cstr::<ACCOUNTPASS_LENGTH>(b"pw1");

    // 1. Trigger 1 VersionConflict (retries and succeeds) + 1 dupe suspect alert
    {
        let mut g = shared.lock().unwrap();
        g.force_version_conflict = 1;
        g.force_dupe = true;
    }
    let handoff = [ItemHandoff {
        from_account: write_cstr::<ACCOUNTNAME_LENGTH>(b"DONOR"),
        from_char: 0,
        from_carry: 0,
        item: acc.chars[0].carry[0],
    }];
    let (sst, smeta, _) = backend.save(&acc, false, &handoff).await;
    assert_eq!(sst, StoreStatus::Ok);
    assert_eq!(smeta.dupe_suspects, 1);

    // 2. Numeric check, password reset, load, find/delete char, report bug, session
    assert_eq!(backend.check_numeric("alice", "1234").await.0, StoreStatus::Ok);
    assert_eq!(
        backend.check_numeric("alice", "9999").await.0,
        StoreStatus::WrongPassword
    );
    assert_eq!(backend.set_password("alice", "pw2").await.0, StoreStatus::Ok);
    assert_eq!(backend.load("alice", false).await.0, StoreStatus::Ok);
    assert!(backend.find_character("W2Hero").await.is_some());
    assert!(backend.delete_character("alice", "W2Hero").await.0);
    assert_eq!(
        backend.report_bug("alice", "W2Hero", 0, 100, 100, "hi").await.0,
        StoreStatus::Ok
    );
    {
        let mut g = shared.lock().unwrap();
        g.force_rate_limit_bug = true;
    }
    assert_eq!(
        backend.report_bug("alice", "W2Hero", 0, 100, 100, "spam").await.0,
        StoreStatus::RateLimited
    );
    let _ = backend.set_session("alice", true).await;

    // 3. Double VersionConflict writes ./w2db_pending/ALICE
    {
        let mut g = shared.lock().unwrap();
        g.force_version_conflict = 5;
    }
    let (fail_st, fail_meta, _) = backend.save(&acc, true, &[]).await;
    assert_eq!(fail_st, StoreStatus::Fail);
    assert_eq!(fail_meta.w2db_pending, 1);
    assert!(base.join("w2db_pending/ALICE").exists());

    // 3b. Exercise state dispatch (DB_ACCOUNT_LOGIN across Ok/Locked/Banned, ACCOUNT_SECURE, DB_CREATE_CHARACTER, DB_DELETE_CHARACTER, DB_BUG_REPORT) + live & gone handoff resolution
    {
        shared.lock().unwrap().force_version_conflict = 0;
    }
    {
        use dbsrv::state::DbServerState;
        use dbsrv::state::world_handlers::dispatch_tmsrv_packet;
        use dbsrv::wire::account_packets::{SZ_ACCOUNT_SECURE, SZ_CREATE_CHARACTER, SZ_DELETE_CHARACTER};
        use dbsrv::wire::login_packets::{MsgAccountLogin, SZ_ACCOUNT_LOGIN};
        use dbsrv::wire::world_packets::{MsgDbBugReport, SZ_DB_BUG_REPORT};
        use dbsrv::wire::{MsgHeader, opcodes};

        // Exercise NameTaken / NumericNotSet / Invalid / Fail status mappings + DONOR live+gone handoffs
        assert_eq!(
            backend.create_account("ST_NAMETAKEN", "pw", None, false).await.0,
            StoreStatus::NameTaken
        );
        assert_eq!(
            backend.create_account("ST_NUMERIC", "pw", None, false).await.0,
            StoreStatus::NumericNotSet
        );
        assert_eq!(
            backend.create_account("ST_INVALID", "pw", None, false).await.0,
            StoreStatus::Invalid
        );
        assert_eq!(
            backend.create_account("ST_UNSPEC", "pw", None, false).await.0,
            StoreStatus::Fail
        );

        assert_eq!(
            backend.create_account("DONOR", "pw", None, false).await.0,
            StoreStatus::Ok
        );
        let (_, donor_opt, _, _) = backend.login("DONOR", "pw").await;
        let mut donor = donor_opt.expect("donor");
        let traded = Item::new(712, [ItemEffect { effect: 43, value: 9 }; 3]);
        let gone_item = Item::new(713, [ItemEffect { effect: 61, value: 5 }; 3]);
        donor.chars[0].mob_name = write_cstr::<NAME_LENGTH>(b"DonorHero");
        donor.chars[0].carry[0] = traded;
        donor.chars[0].carry[1] = gone_item;
        assert_eq!(backend.save(&donor, false, &[]).await.0, StoreStatus::Ok);
        // Move gone_item out of DONOR carry so DONOR.gone records it
        donor.chars[0].carry[1] = Item::empty();
        assert_eq!(backend.save(&donor, false, &[]).await.0, StoreStatus::Ok);

        // Save ALICE receiving both live `traded` and departed `gone_item`, triggering resolve_handoffs lines
        let multi_handoff = [
            ItemHandoff {
                from_account: write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"),
                from_char: 0,
                from_carry: 0,
                item: traded,
            },
            ItemHandoff {
                from_account: write_cstr::<ACCOUNTNAME_LENGTH>(b"DONOR"),
                from_char: 0,
                from_carry: 0,
                item: traded,
            },
            ItemHandoff {
                from_account: write_cstr::<ACCOUNTNAME_LENGTH>(b"DONOR"),
                from_char: 0,
                from_carry: 1,
                item: gone_item,
            },
        ];
        let mut recv_acc = acc.clone();
        recv_acc.chars[0].carry[2] = gone_item;
        assert_eq!(backend.save(&recv_acc, false, &multi_handoff).await.0, StoreStatus::Ok);

        let mut st_srv = DbServerState::new(0, [127, 0, 0, 1]);
        st_srv.tmsrv_connected[0] = true;

        for (uid, acc_name) in [(2u16, "LOCKEDACC"), (3u16, "BANNEDACC")] {
            let mut bad_lg = vec![0u8; SZ_ACCOUNT_LOGIN];
            MsgAccountLogin {
                header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, uid),
                account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(b"x"),
                account_name: write_cstr::<ACCOUNTNAME_LENGTH>(acc_name.as_bytes()),
                tid: [0; 52],
                version: 7556,
                force: 0,
                mac: [0; 4],
            }
            .encode(&mut bad_lg)
            .expect("enc");
            assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &bad_lg).await);
        }

        let mut lg = vec![0u8; SZ_ACCOUNT_LOGIN];
        MsgAccountLogin {
            header: MsgHeader::new(SZ_ACCOUNT_LOGIN, opcodes::DB_ACCOUNT_LOGIN, 1),
            account_pass: write_cstr::<ACCOUNTPASS_LENGTH>(b"pw2"),
            account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"alice"),
            tid: [0; 52],
            version: 7556,
            force: 0,
            mac: [0; 4],
        }
        .encode(&mut lg)
        .expect("enc lg");
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &lg).await);

        let mut sec = vec![0u8; SZ_ACCOUNT_SECURE];
        MsgHeader::new(SZ_ACCOUNT_SECURE, opcodes::ACCOUNT_SECURE, 1).encode(&mut sec);
        sec[12..16].copy_from_slice(b"9999"); // fail first -> W2Db check_numeric WrongPassword
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &sec).await);
        sec[12..16].copy_from_slice(b"1234"); // succeed -> W2Db check_numeric Ok
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &sec).await);

        // Save with partner handoff + dupe suspect metric recording via dispatch_tmsrv_packet
        let mut cl = vec![0u8; dbsrv::wire::login_packets::SZ_CHARACTER_LOGIN];
        MsgHeader::new(cl.len(), opcodes::DB_CHARACTER_LOGIN, 1).encode(&mut cl);
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &cl).await);
        {
            shared.lock().unwrap().force_dupe = true;
        }
        let mut sm_pkt = vec![0u8; dbsrv::wire::account_packets::SZ_SAVE_MOB];
        MsgHeader::new(sm_pkt.len(), opcodes::DB_SAVE_MOB, 1).encode(&mut sm_pkt);
        sm_pkt[2084..2089].copy_from_slice(b"ALICE");
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &sm_pkt).await);

        let mut cc = vec![0u8; SZ_CREATE_CHARACTER];
        MsgHeader::new(SZ_CREATE_CHARACTER, opcodes::DB_CREATE_CHARACTER, 1).encode(&mut cc);
        cc[12..16].copy_from_slice(&1i32.to_le_bytes());
        cc[16..24].copy_from_slice(b"W2Hero2\0");
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &cc).await);

        let mut bug = vec![0u8; SZ_DB_BUG_REPORT];
        MsgDbBugReport {
            header: MsgHeader::new(SZ_DB_BUG_REPORT, opcodes::DB_BUG_REPORT, 1),
            account_name: write_cstr::<ACCOUNTNAME_LENGTH>(b"ALICE"),
            mob_name: write_cstr::<NAME_LENGTH>(b"W2Hero"),
            server: 0,
            pos_x: 10,
            pos_y: 10,
            text: write_cstr::<128>(b"limit test"),
        }
        .encode(&mut bug)
        .expect("enc bug");
        {
            shared.lock().unwrap().force_rate_limit_bug = true;
        }
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &bug).await);
        {
            shared.lock().unwrap().force_rate_limit_bug = false;
        }

        // Test DB_DELETE_CHARACTER falling back to store.login() + bad pass / not-found
        let mut del = vec![0u8; SZ_DELETE_CHARACTER];
        MsgHeader::new(SZ_DELETE_CHARACTER, opcodes::DB_DELETE_CHARACTER, 1).encode(&mut del);
        del[12..16].copy_from_slice(&0i32.to_le_bytes());
        del[32..36].copy_from_slice(b"bad\0");
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &del).await);
        del[32..36].copy_from_slice(b"pw2\0");
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &del).await);
        // Attempt second delete in W2Db where char is missing -> fails W2Db delete check
        del[12..16].copy_from_slice(&1i32.to_le_bytes());
        assert!(dispatch_tmsrv_packet(&mut st_srv, &mut backend, 0, &del).await);
    }

    // 4. AssignedSerial for Equip/Cargo + numeric cache hit/miss + bad connect checks
    {
        shared.lock().unwrap().force_version_conflict = 0;
    }
    let mut acc_cache = acc.clone();
    acc_cache.chars[0].equip[0] = Item::new(600, [ItemEffect { effect: 43, value: 9 }; 3]);
    acc_cache.cargo[0] = Item::new(700, [ItemEffect { effect: 2, value: 5 }; 3]);
    assert_eq!(backend.save(&acc_cache, false, &[]).await.0, StoreStatus::Ok);
    assert_eq!(backend.check_numeric("alice", "1234").await.0, StoreStatus::Ok);
    assert_eq!(
        backend.check_numeric("alice", "0000").await.0,
        StoreStatus::WrongPassword
    );

    // 5. Connect failures: nonexistent socket and unhealthy database_ok=false
    let bad_dir = base.join("bad_connect");
    std::fs::create_dir_all(&bad_dir).expect("mkdir bad");
    std::fs::write(bad_dir.join("w2db.txt"), "/tmp/nonexistent_w2db_xyz.sock").expect("write");
    assert!(StorageBackend::connect_from_dir(&bad_dir).await.is_err());

    let unhealthy_sock = base.join("unhealthy.sock");
    let h_shared = Arc::new(Mutex::new(MockDbState {
        health_ok: false,
        ..Default::default()
    }));
    let h_svc = MockW2Db { inner: h_shared };
    let h_in = UnixListenerStream::new(UnixListener::bind(&unhealthy_sock).expect("bind h"));
    let h_srv = tokio::spawn(async move {
        let _ = tonic::transport::Server::builder()
            .add_service(W2DbServer::new(h_svc))
            .serve_with_incoming(h_in)
            .await;
    });
    tokio::task::yield_now().await;
    std::fs::write(bad_dir.join("w2db.txt"), unhealthy_sock.to_string_lossy().as_bytes()).expect("write h");
    assert!(StorageBackend::connect_from_dir(&bad_dir).await.is_err());
    h_srv.abort();

    // 6. RPC Unavailable exercises w2db_failures counter + pending fallback across RPCs
    {
        let mut g = shared.lock().unwrap();
        g.force_rpc_error = true;
    }
    let (err_st, err_meta, _) = backend.save(&acc, false, &[]).await;
    assert_eq!(err_st, StoreStatus::Fail);
    assert!(err_meta.w2db_failures >= 1);
    assert_eq!(err_meta.w2db_pending, 1);
    assert_eq!(backend.create_account("x", "y", None, false).await.0, StoreStatus::Fail);
    assert_eq!(backend.login("x", "y").await.0, StoreStatus::Fail);
    assert_eq!(backend.load("x", true).await.0, StoreStatus::Fail);
    assert_eq!(backend.set_password("x", "y").await.0, StoreStatus::Fail);
    assert_eq!(backend.check_numeric("uncached", "1").await.0, StoreStatus::Fail);
    assert!(backend.find_character("W2Hero").await.is_none());
    {
        shared.lock().unwrap().force_rpc_error = false;
    }
    assert_eq!(backend.load("MISSING_LOAD", true).await.0, StoreStatus::NoAccount);
    assert!(backend.delete_character("DONOR", "DonorHero").await.0);
    {
        shared.lock().unwrap().force_rpc_error = true;
    }
    assert!(!backend.delete_character("DONOR", "DonorHero").await.0);
    assert_eq!(backend.save(&acc, false, &[]).await.0, StoreStatus::Fail);
    assert_eq!(backend.report_bug("x", "y", 0, 1, 1, "z").await.0, StoreStatus::Fail);
    assert!(!backend.reset_sessions().await.is_empty());
    assert!(!backend.set_session("x", true).await.is_empty());

    backend.forget("alice");
    srv_handle.abort();
    let _ = std::fs::remove_dir_all(&base);
}
