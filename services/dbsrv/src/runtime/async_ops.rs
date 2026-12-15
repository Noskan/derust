//! Per-account FIFO async execution over embedded `PgStore` (`PgPool`).
//!
//! All slow PostgreSQL / Argon2id operations (`DB_ACCOUNT_LOGIN`, `DB_NEW_ACCOUNT`,
//! `DB_SAVE_MOB`, `SAVING_QUIT`, `DB_NO_NEED_SAVE`, `ACCOUNT_SECURE`, character create/delete/arch,
//! `DB_SERVER_CHANGE`, `DB_BUG_REPORT`, and deferred admin disable) execute off the main event
//! loop, serialized strictly per normalized account key while running concurrently across
//! distinct accounts.

use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use chrono::Datelike;
use dbsrv_core::protocol::account_types::{AccountFile, MobExtra, build_sel_char};
use dbsrv_core::protocol::market_wire::DbMarketResp;
use dbsrv_core::protocol::types::Item;
use dbsrv_core::protocol::{
    ACCOUNTNAME_LENGTH, CLASS_MASTER_ARCH, CLASS_MASTER_MORTAL, MAX_CARGO, MOB_PER_ACCOUNT, NAME_LENGTH,
};
use dbsrv_core::serials::normalize_account_key;
use dbsrv_core::sessions::{AccountSession, CharacterSlot, SessionIdx};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use w2db::metrics::METRICS;

use super::market_ops::{MarketNotifyPending, apply_market_completion, dispatch_market_req_pg};
use crate::state::account_handlers::is_valid_char_name;
use crate::state::admin_handlers::send_admin_notice;
use crate::state::login_handlers::parse_server_change_slot;
use crate::state::save_handlers::resolve_packet_handoffs;
use crate::state::session_ops::{record_save_metrics, send_char_login, send_saving_quit};
use crate::state::world_handlers::dispatch_world_packet;
use crate::state::{DbServerState, metric_idx};
use crate::storage::flatfile::sanitize_upper;
use crate::storage::{PgStore, SaveReplyMeta, StorageBackend, StoreStatus};
use crate::wire::account_packets::{
    MsgAccountSecure, MsgCreateCharacter, MsgDbCreateArchCharacter, MsgDeleteCharacter, MsgNewAccount, MsgSaveMob,
    SZ_CNF_NEW_CHARACTER, encode_cnf_sel_char,
};
use crate::wire::login_packets::{MsgAccountLogin, MsgDbCnfAccountLogin, SZ_CNF_ACCOUNT_LOGIN};
use crate::wire::misc_packets::{decode_primary_account, encode_check_primary_account};
use crate::wire::world_packets::{MsgDbBugReport, decode_server_change, encode_cnf_server_change};
use crate::wire::{MsgHeader, opcodes, read_cstr, write_cstr, write_numeric_token, write_upper_cstr};

type BoxJob = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

const WORKER_IDLE_TIMEOUT: Duration = Duration::from_secs(60);

struct InflightGuard;

impl InflightGuard {
    fn acquire() -> Self {
        METRICS.queue_inflight.fetch_add(1, Relaxed);
        Self
    }
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        METRICS.queue_inflight.fetch_sub(1, Relaxed);
    }
}

/// Completed background PostgreSQL operation to apply on the single-threaded daemon state loop.
pub enum DbCompletion {
    NewAccount {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        upper_name: String,
        pass: String,
        template: Box<AccountFile>,
        create_status: StoreStatus,
        loaded: Option<Box<AccountFile>>,
        logs: Vec<(String, String)>,
    },
    Login {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        upper_name: String,
        tid: [u8; 52],
        mac: [i32; 4],
        force: i32,
        outcome: LoginWorkerOutcome,
        logs: Vec<(String, String)>,
    },
    Save {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        acc_name: String,
        is_quit: bool,
        meta: SaveReplyMeta,
        logs: Vec<(String, String)>,
    },
    SecureSet {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        acc_name: String,
        clean_tok: [u8; 6],
        status: StoreStatus,
        meta: SaveReplyMeta,
        logs: Vec<(String, String)>,
    },
    SecureCheck {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        clean_tok: [u8; 6],
        ok: bool,
        logs: Vec<(String, String)>,
    },
    CreateChar {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        acc_name: String,
        char_str: String,
        slot: usize,
        file_clone: Box<AccountFile>,
        save_ran: bool,
        ok: bool,
        meta: SaveReplyMeta,
        logs: Vec<(String, String)>,
    },
    CreateArch {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        acc_name: String,
        char_str: String,
        slot: usize,
        file_clone: Box<AccountFile>,
        save_ran: bool,
        ok: bool,
        meta: SaveReplyMeta,
        logs: Vec<(String, String)>,
    },
    DeleteChar {
        conn: usize,
        client_id: u16,
        idx: SessionIdx,
        acc_name: String,
        char_name: String,
        slot: usize,
        wrong_password: bool,
        ok: bool,
        logs: Vec<(String, String)>,
    },
    ServerChange {
        conn: usize,
        client_id: u16,
        acc_fixed: [u8; ACCOUNTNAME_LENGTH],
        enc: [u8; 52],
        meta: SaveReplyMeta,
        logs: Vec<(String, String)>,
    },
    BugReport {
        acc: String,
        status: StoreStatus,
        logs: Vec<(String, String)>,
    },
    AdminDisable {
        admin_conn: usize,
        acc_name: String,
        found: bool,
        logs: Vec<(String, String)>,
    },
    BackgroundLogs {
        logs: Vec<(String, String)>,
        meta: Option<SaveReplyMeta>,
    },
    MarketResp {
        conn: usize,
        resp: Option<DbMarketResp>,
        notify: Option<MarketNotifyPending>,
        logs: Vec<(String, String)>,
    },
}

pub enum LoginWorkerOutcome {
    TidNotFound,
    TidMismatch,
    AuthFailed(StoreStatus),
    Ready {
        file: Box<AccountFile>,
        change_server: bool,
    },
}

/// Manages per-account FIFO Tokio workers over a shared [`PgStore`] (`PgPool`).
pub struct AccountExecutor {
    pg: PgStore,
    queues: HashMap<[u8; 16], mpsc::UnboundedSender<BoxJob>>,
    workers: Vec<JoinHandle<()>>,
    done_tx: mpsc::UnboundedSender<DbCompletion>,
    char_op_inflight: HashSet<[u8; 16]>,
}

impl AccountExecutor {
    /// Creates a new executor and its completion receiver for the daemon event loop.
    #[must_use]
    pub fn new(pg: PgStore) -> (Self, mpsc::UnboundedReceiver<DbCompletion>) {
        let (done_tx, done_rx) = mpsc::unbounded_channel();
        (
            Self {
                pg,
                queues: HashMap::new(),
                workers: Vec::new(),
                done_tx,
                char_op_inflight: HashSet::new(),
            },
            done_rx,
        )
    }

    #[must_use]
    pub fn pg(&self) -> &PgStore {
        &self.pg
    }

    #[must_use]
    pub fn done_tx(&self) -> mpsc::UnboundedSender<DbCompletion> {
        self.done_tx.clone()
    }

    /// Enqueues an async operation onto the FIFO queue for `account_name`.
    pub fn enqueue<F>(&mut self, account_name: &str, fut: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let key = normalize_account_key(account_name.as_bytes());
        let guard = InflightGuard::acquire();
        let job: BoxJob = Box::pin(async move {
            let _guard = guard;
            fut.await;
        });

        if let Some(tx) = self.queues.get(&key) {
            match tx.send(job) {
                Ok(()) => return,
                Err(mpsc::error::SendError(unsent)) => {
                    self.spawn_worker(key, unsent);
                    return;
                }
            }
        }
        self.spawn_worker(key, job);
    }

    fn spawn_worker(&mut self, key: [u8; 16], first_job: BoxJob) {
        self.reap_finished();
        let (tx, mut rx) = mpsc::unbounded_channel::<BoxJob>();
        let _ = tx.send(first_job);
        self.queues.insert(key, tx);
        let handle = tokio::spawn(async move {
            loop {
                match tokio::time::timeout(WORKER_IDLE_TIMEOUT, rx.recv()).await {
                    Ok(Some(job)) => job.await,
                    Ok(None) => break,
                    Err(_) => {
                        rx.close();
                        while let Some(job) = rx.recv().await {
                            job.await;
                        }
                        break;
                    }
                }
            }
        });
        self.workers.push(handle);
    }

    /// Periodically reaps completed worker handles and closed queue entries.
    pub fn reap_finished(&mut self) {
        self.workers.retain(|h| !h.is_finished());
        if self.queues.len() > 256 {
            self.queues.retain(|_, tx| !tx.is_closed());
        }
    }

    /// Enqueues `set_session(acc, true)` on the account's FIFO queue.
    pub fn enqueue_set_session(&mut self, acc_name: String, online: bool) {
        let pg = self.pg.clone();
        let done_tx = self.done_tx.clone();
        let key_name = acc_name.clone();
        self.enqueue(&key_name, async move {
            let logs = pg.set_session(&acc_name, online).await;
            if !logs.is_empty() {
                let _ = done_tx.send(DbCompletion::BackgroundLogs { logs, meta: None });
            }
        });
    }

    /// Enqueues `set_session(acc, false)` followed by `forget(acc)` in FIFO order after any pending save.
    pub fn enqueue_clear_session(&mut self, acc_name: String) {
        let pg = self.pg.clone();
        let done_tx = self.done_tx.clone();
        let key_name = acc_name.clone();
        self.enqueue(&key_name, async move {
            let logs = pg.set_session(&acc_name, false).await;
            pg.forget(&acc_name);
            if !logs.is_empty() {
                let _ = done_tx.send(DbCompletion::BackgroundLogs { logs, meta: None });
            }
        });
    }

    /// Enqueues an account save (used by login name-swap or server-change) on the FIFO queue.
    pub fn enqueue_background_save(&mut self, acc_name: String, file: AccountFile) {
        let pg = self.pg.clone();
        let done_tx = self.done_tx.clone();
        self.enqueue(&acc_name, async move {
            let (_, meta, logs) = pg.save(&file, false, &[]).await;
            let _ = done_tx.send(DbCompletion::BackgroundLogs { logs, meta: Some(meta) });
        });
    }

    /// Enqueues a deferred admin disable (`year`, `yday`) on the account's FIFO queue.
    pub fn enqueue_disable_account(&mut self, admin_conn: usize, acc_name: String, year: i32, yday: i32) {
        let pg = self.pg.clone();
        let done_tx = self.done_tx.clone();
        let key_name = acc_name.clone();
        self.enqueue(&key_name, async move {
            let (st, loaded, mut logs) = pg.load(&acc_name, false).await;
            let found = if let Some(mut file) = (st == StoreStatus::Ok).then_some(loaded).flatten() {
                file.info.year = year;
                file.info.year_day = yday;
                let (_, _, slogs) = pg.save(&file, false, &[]).await;
                logs.extend(slogs);
                true
            } else {
                false
            };
            let _ = done_tx.send(DbCompletion::AdminDisable {
                admin_conn,
                acc_name,
                found,
                logs,
            });
        });
    }

    /// Gracefully drains all enqueued account jobs and completions during shutdown.
    pub async fn drain(
        mut self,
        done_rx: &mut mpsc::UnboundedReceiver<DbCompletion>,
        state: &mut DbServerState,
        tm_peers: &[(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
        admin_peers: &[(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
        timeout: Duration,
    ) {
        // Close all per-account queues so workers exit cleanly after draining queued jobs.
        self.queues.clear();
        let workers = std::mem::take(&mut self.workers);
        // Drop the master completion sender immediately so `done_rx` closes once every worker/background task ends.
        let Self {
            pg,
            done_tx,
            mut char_op_inflight,
            ..
        } = self;
        drop(done_tx);

        let drain_fut = async {
            while let Some(comp) = done_rx.recv().await {
                apply_completion_inner(comp, state, None, &mut char_op_inflight, Some(&pg)).await;
                drain_outboxes_ref(state, tm_peers, admin_peers);
            }
            for h in workers {
                let _ = h.await;
            }
        };

        if tokio::time::timeout(timeout, drain_fut).await.is_err() {
            state.log_msg("err,w2db shutdown drain timed out", "-system", 0);
        }
    }
}

fn drain_outboxes_ref(
    state: &mut DbServerState,
    tm_peers: &[(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
    admin_peers: &[(u64, Option<mpsc::UnboundedSender<Vec<u8>>>)],
) {
    while let Some(out) = state.outbox.pop_front() {
        if let Some((_, Some(tx))) = tm_peers.get(out.conn) {
            let _ = tx.send(out.payload);
        }
    }
    while let Some(out) = state.admin_outbox.pop_front() {
        if let Some((_, Some(tx))) = admin_peers.get(out.admin_conn) {
            let _ = tx.send(out.payload);
        }
    }
}

/// Dispatches one decrypted `TMSrv` packet in PostgreSQL mode:
/// account-bound DB packets are queued per-account on `executor`, while fast memory/world
/// packets execute directly on the event loop.
pub async fn dispatch_tm_packet_pg(
    state: &mut DbServerState,
    store: &mut StorageBackend,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(hdr) = MsgHeader::decode(buf) else {
        return false;
    };
    match hdr.kind {
        opcodes::DB_NEW_ACCOUNT => dispatch_new_account_pg(executor, conn, buf),
        opcodes::DB_ACCOUNT_LOGIN => dispatch_account_login_pg(state, executor, conn, buf),
        opcodes::DB_CHARACTER_LOGIN => crate::state::login_handlers::handle_character_login(state, conn, buf),
        opcodes::DB_CREATE_CHARACTER => dispatch_create_character_pg(state, executor, conn, buf),
        opcodes::DB_DELETE_CHARACTER => dispatch_delete_character_pg(state, executor, conn, buf),
        opcodes::DB_SAVE_MOB => dispatch_save_mob_pg(state, executor, conn, buf, false),
        opcodes::SAVING_QUIT => dispatch_save_mob_pg(state, executor, conn, buf, true),
        opcodes::DB_NO_NEED_SAVE => dispatch_no_need_save_pg(state, executor, conn, buf),
        opcodes::ACCOUNT_SECURE => dispatch_account_secure_pg(state, executor, conn, buf),
        opcodes::DB_CREATE_ARCH_CHARACTER => dispatch_create_arch_pg(state, executor, conn, buf),
        opcodes::DB_SERVER_CHANGE => dispatch_server_change_pg(state, executor, conn, buf),
        opcodes::DB_BUG_REPORT => dispatch_bug_report_pg(state, executor, buf),
        opcodes::DB_MARKET_REQ => dispatch_market_req_pg(executor, conn, buf),
        opcodes::DB_PRIMARY_ACCOUNT => {
            if let Ok((ph, mac, _ip)) = decode_primary_account(buf)
                && let Ok(idx) = SessionIdx::from_conn_user(conn, ph.id as usize)
                && let Some(sess) = state.sessions.get_mut(idx)
            {
                sess.mac = mac;
            }
            true
        }
        opcodes::DB_ACTIVATE_PIN_CODE
        | opcodes::DB_CAPSULE_INFO
        | opcodes::DB_PUT_IN_CAPSULE
        | opcodes::DB_OUT_CAPSULE => true,
        _ => dispatch_world_packet(state, store, conn, buf).await,
    }
}

/// Applies one completed background operation to `state` and optionally enqueues follow-up jobs.
pub async fn apply_completion(comp: DbCompletion, state: &mut DbServerState, executor: &mut AccountExecutor) {
    let mut dummy_set = HashSet::new();
    std::mem::swap(&mut dummy_set, &mut executor.char_op_inflight);
    apply_completion_inner(comp, state, Some(executor), &mut dummy_set, None).await;
    std::mem::swap(&mut dummy_set, &mut executor.char_op_inflight);
}

async fn apply_completion_inner(
    comp: DbCompletion,
    state: &mut DbServerState,
    mut executor: Option<&mut AccountExecutor>,
    char_op_inflight: &mut HashSet<[u8; 16]>,
    shutdown_pg: Option<&PgStore>,
) {
    match comp {
        DbCompletion::NewAccount {
            conn,
            client_id,
            idx,
            upper_name,
            pass,
            template,
            create_status,
            loaded,
            logs,
        } => {
            state.push_store_logs(logs);
            if create_status != StoreStatus::Ok {
                state.send_signal(conn, opcodes::DB_NEW_ACCOUNT_FAIL, client_id, &[]);
                return;
            }
            let mut file = loaded.map(|b| *b).unwrap_or(*template);
            file.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_name.as_bytes());
            file.info.account_pass = write_cstr(pass.as_bytes());
            let sel = build_sel_char(&file);
            if insert_session_ram(state, idx, file.clone(), [0; 4])
                && let Some(exec) = executor.as_deref_mut()
            {
                exec.enqueue_set_session(upper_name, true);
            }
            let reply = MsgDbCnfAccountLogin {
                header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, client_id),
                hash_key_table: [0; 16],
                unknow_28: 0,
                sel,
                cargo: [Item::empty(); MAX_CARGO],
                coin: 0,
                account_name: file.info.account_name,
                keys: [0; 12],
            };
            let mut out = vec![0u8; SZ_CNF_ACCOUNT_LOGIN];
            if reply.encode(&mut out).is_ok() {
                state.send_tmsrv(conn, out);
            }
        }
        DbCompletion::Login {
            conn,
            client_id,
            idx,
            upper_name,
            tid,
            mac,
            force,
            outcome,
            logs,
        } => {
            state.push_store_logs(logs);
            let (mut file, change_server) = match outcome {
                LoginWorkerOutcome::TidNotFound => {
                    state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, client_id, &[]);
                    state.metrics.add(metric_idx::LOGIN_FAIL_NO_ACCOUNT, 1.0);
                    return;
                }
                LoginWorkerOutcome::TidMismatch => return,
                LoginWorkerOutcome::AuthFailed(st) => {
                    match st {
                        StoreStatus::NoAccount => {
                            state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, client_id, &[]);
                            state.metrics.add(metric_idx::LOGIN_FAIL_NO_ACCOUNT, 1.0);
                        }
                        StoreStatus::Fail | StoreStatus::Invalid | StoreStatus::Ok => {
                            state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, client_id, &[]);
                        }
                        StoreStatus::Banned => {
                            state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_BLOCK, client_id, &[0]);
                            state.metrics.add(metric_idx::LOGIN_FAIL_BLOCKED, 1.0);
                        }
                        StoreStatus::Locked => {
                            state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_PASS, client_id, &[]);
                            state.metrics.add(metric_idx::LOGIN_FAIL_LOCKED, 1.0);
                        }
                        _ => {
                            state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_PASS, client_id, &[]);
                            state.metrics.add(metric_idx::LOGIN_FAIL_PASSWORD, 1.0);
                        }
                    }
                    return;
                }
                LoginWorkerOutcome::Ready { file, change_server } => (*file, change_server),
            };

            if file.coin < 0 {
                file.coin = 0;
            }
            let now = chrono::Local::now();
            if DbServerState::is_date_banned(&file, now.year() - 1900, now.ordinal0() as i32) {
                state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_BLOCK, client_id, &[0]);
                state.metrics.add(metric_idx::LOGIN_FAIL_BLOCKED, 1.0);
                return;
            }

            let upper_fixed = write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_name.as_bytes());
            file.info.account_name = upper_fixed;

            if let Some(existing_idx) = state.sessions.find_by_account(&upper_fixed) {
                if existing_idx == idx {
                    return;
                }
                state.log_msg("err, desconectado. conexão anterior finalizada.", &upper_name, 0);
                if force == 0 {
                    state.send_signal(conn, opcodes::DB_ALREADY_PLAYING, client_id, &[]);
                    return;
                }
                state.send_signal(conn, opcodes::DB_STILL_PLAYING, client_id, &[]);
                send_saving_quit(state, existing_idx, 0);
                return;
            }

            if let Some((ln, rn)) = swap_character_names_in_ram(&mut file) {
                state.log_msg(format!("etc,name swap {ln} {rn}"), &upper_name, 0);
                if let Some(exec) = executor.as_deref_mut() {
                    exec.enqueue_background_save(upper_name.clone(), file.clone());
                }
            }

            let sel = build_sel_char(&file);
            let cargo = file.cargo;
            let coin = file.coin;
            if insert_session_ram(state, idx, file, mac)
                && let Some(exec) = executor.as_deref_mut()
            {
                exec.enqueue_set_session(upper_name.clone(), true);
            }

            let reply = MsgDbCnfAccountLogin {
                header: MsgHeader::new(SZ_CNF_ACCOUNT_LOGIN, opcodes::DB_CNF_ACCOUNT_LOGIN, client_id),
                hash_key_table: [0; 16],
                unknow_28: 0xCCCC_CCCDu32.wrapping_sub(1) as i32,
                sel,
                cargo,
                coin,
                account_name: upper_fixed,
                keys: [0; 12],
            };
            let mut out = vec![0u8; SZ_CNF_ACCOUNT_LOGIN];
            if reply.encode(&mut out).is_ok() {
                state.send_tmsrv(conn, out);
            }

            if state.sessions.count_by_mac(mac) <= 1 {
                let pa = encode_check_primary_account(0, &upper_fixed, &mac);
                state.broadcast_tmsrv(&pa);
            }

            if change_server
                && let Some(slot) = parse_server_change_slot(&tid)
                && let Ok(cslot) = CharacterSlot::new(slot)
                && let Some(sess) = state.sessions.get_mut(idx)
            {
                let file_clone = sess.file.clone();
                sess.secure_pass = true;
                sess.slot = Some(cslot);
                if let Some(exec) = executor.as_deref_mut() {
                    exec.enqueue_background_save(upper_name, file_clone);
                }
                let _ = send_char_login(state, conn, client_id, idx, cslot.get());
            }
        }
        DbCompletion::Save {
            conn,
            client_id,
            idx,
            acc_name,
            is_quit,
            meta,
            logs,
        } => {
            state.push_store_logs(logs);
            record_save_metrics(state, &meta);
            if is_quit {
                if state
                    .sessions
                    .get(idx)
                    .is_some_and(|s| read_cstr(&s.file.info.account_name) == acc_name)
                {
                    remove_session_ram(state, idx);
                }
                state.send_signal(conn, opcodes::DB_CNF_ACCOUNT_LOGOUT, client_id, &[]);
                trigger_pending_disable(state, idx, &acc_name, executor, shutdown_pg).await;
            }
        }
        DbCompletion::SecureSet {
            conn,
            client_id,
            idx,
            acc_name,
            clean_tok,
            status,
            meta,
            logs,
        } => {
            state.push_store_logs(logs);
            record_save_metrics(state, &meta);
            if status != StoreStatus::Ok {
                state.log_msg("err,save secure - create file", &acc_name, 0);
                return;
            }
            if let Some(smut) = state.sessions.get_mut(idx) {
                smut.file.info.numeric_token = clean_tok;
                smut.secure_pass = true;
            }
            state.send_signal(conn, opcodes::ACCOUNT_SECURE, client_id, &[]);
        }
        DbCompletion::SecureCheck {
            conn,
            client_id,
            idx,
            clean_tok,
            ok,
            logs,
        } => {
            state.push_store_logs(logs);
            if ok {
                if let Some(smut) = state.sessions.get_mut(idx) {
                    smut.secure_pass = true;
                    smut.file.info.numeric_token = clean_tok;
                }
                state.send_signal(conn, opcodes::ACCOUNT_SECURE, client_id, &[]);
            } else {
                state.metrics.add(metric_idx::LOGIN_FAIL_NUMERIC, 1.0);
                if let Some(smut) = state.sessions.get_mut(idx) {
                    smut.secure_pass = false;
                }
                state.send_signal(conn, opcodes::ACCOUNT_SECURE_FAIL, client_id, &[]);
            }
        }
        DbCompletion::CreateChar {
            conn,
            client_id,
            idx,
            acc_name,
            char_str,
            slot,
            file_clone,
            save_ran,
            ok,
            meta,
            logs,
        } => {
            char_op_inflight.remove(&normalize_account_key(acc_name.as_bytes()));
            state.push_store_logs(logs);
            if save_ran {
                record_save_metrics(state, &meta);
            }
            if !ok {
                state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, client_id, &[]);
                if save_ran {
                    state.log_msg("err,newchar fail - create file", &char_str, 0);
                }
                return;
            }
            let Some(sess_mut) = state.sessions.get_mut(idx) else {
                return;
            };
            sess_mut.file.chars[slot] = file_clone.chars[slot].clone();
            sess_mut.file.mob_extra[slot] = file_clone.mob_extra[slot];
            sess_mut.file.affects[slot] = file_clone.affects[slot];
            sess_mut.file.short_skill[slot] = file_clone.short_skill[slot];
            let sel = build_sel_char(&sess_mut.file);
            state.log_msg(format!("create character [{char_str}]"), &acc_name, 0);
            let mut out = vec![0u8; SZ_CNF_NEW_CHARACTER];
            if encode_cnf_sel_char(opcodes::DB_CNF_NEW_CHARACTER, client_id, &sel, &mut out).is_ok() {
                state.send_tmsrv(conn, out);
            }
        }
        DbCompletion::CreateArch {
            conn,
            client_id,
            idx,
            acc_name,
            char_str,
            slot,
            file_clone,
            save_ran,
            ok,
            meta,
            logs,
        } => {
            char_op_inflight.remove(&normalize_account_key(acc_name.as_bytes()));
            state.push_store_logs(logs);
            if save_ran {
                record_save_metrics(state, &meta);
            }
            if !ok {
                state.send_signal(conn, opcodes::DB_CNF_ARCH_FAIL, client_id, &[]);
                if save_ran {
                    state.log_msg("err,newarch fail - save", &char_str, 0);
                }
                return;
            }
            if let Some(sess_mut) = state.sessions.get_mut(idx) {
                sess_mut.file.chars[slot] = file_clone.chars[slot].clone();
                sess_mut.file.mob_extra[slot] = file_clone.mob_extra[slot];
                sess_mut.file.affects[slot] = file_clone.affects[slot];
                sess_mut.file.short_skill[slot] = file_clone.short_skill[slot];
            }
            state.send_signal(conn, opcodes::DB_CNF_ARCH_SUCCESS, client_id, &[slot as i32]);
        }
        DbCompletion::DeleteChar {
            conn,
            client_id,
            idx,
            acc_name,
            char_name,
            slot,
            wrong_password,
            ok,
            logs,
        } => {
            char_op_inflight.remove(&normalize_account_key(acc_name.as_bytes()));
            state.push_store_logs(logs);
            if wrong_password {
                state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, client_id, &[]);
                state.log_msg("err,deletechar password", &acc_name, 0);
                return;
            }
            if !ok {
                state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, client_id, &[]);
                return;
            }
            state.log_msg(format!("delete char [{char_name}]"), &acc_name, 0);
            let Some(sess_mut) = state.sessions.get_mut(idx) else {
                return;
            };
            sess_mut.file.short_skill[slot].fill(0);
            sess_mut.file.chars[slot] = Default::default();
            sess_mut.file.mob_extra[slot] = Default::default();
            let sel = build_sel_char(&sess_mut.file);
            let mut out = vec![0u8; SZ_CNF_NEW_CHARACTER];
            if encode_cnf_sel_char(opcodes::DB_CNF_DELETE_CHARACTER, client_id, &sel, &mut out).is_ok() {
                state.send_tmsrv(conn, out);
            }
        }
        DbCompletion::ServerChange {
            conn,
            client_id,
            acc_fixed,
            enc,
            meta,
            logs,
        } => {
            state.push_store_logs(logs);
            record_save_metrics(state, &meta);
            let pkt = encode_cnf_server_change(client_id, &acc_fixed, &enc);
            state.send_tmsrv(conn, pkt);
        }
        DbCompletion::BugReport { acc, status, logs } => {
            state.push_store_logs(logs);
            match status {
                StoreStatus::Ok => state.metrics.add(metric_idx::BUG_REPORTS, 1.0),
                StoreStatus::RateLimited => state.log_msg("etc,bug report over the hourly limit", &acc, 0),
                _ => state.log_msg("err,bug report not saved in the w2db", &acc, 0),
            }
        }
        DbCompletion::AdminDisable {
            admin_conn,
            acc_name,
            found,
            logs,
        } => {
            state.push_store_logs(logs);
            if found {
                send_admin_notice(state, admin_conn, &format!("Account [{acc_name}] updated"));
            } else {
                send_admin_notice(state, admin_conn, "Account not found");
            }
        }
        DbCompletion::BackgroundLogs { logs, meta } => {
            state.push_store_logs(logs);
            if let Some(m) = meta {
                record_save_metrics(state, &m);
            }
        }
        DbCompletion::MarketResp {
            conn,
            resp,
            notify,
            logs,
        } => {
            apply_market_completion(state, conn, resp, notify, logs);
        }
    }
}

// ------------------------------------------------------------------ dispatch helpers (non-blocking)

fn dispatch_new_account_pg(executor: &mut AccountExecutor, conn: usize, buf: &[u8]) -> bool {
    let Ok(msg) = MsgNewAccount::decode(buf) else {
        return false;
    };
    let raw_name = read_cstr(&msg.info.account_name);
    let Some(upper_name) = sanitize_upper(&raw_name) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, msg.header.id as usize) else {
        return true;
    };
    let mut template = AccountFile {
        info: msg.info,
        ..AccountFile::default()
    };
    template.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(upper_name.as_bytes());
    let pass = read_cstr(&template.info.account_pass);

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let key_name = upper_name.clone();
    executor.enqueue(&key_name, async move {
        let (st, mut logs) = pg.create_account(&upper_name, &pass, false).await;
        let loaded = if st == StoreStatus::Ok {
            let (lst, file_opt, llogs) = pg.load(&upper_name, true).await;
            logs.extend(llogs);
            (lst == StoreStatus::Ok).then_some(file_opt).flatten().map(Box::new)
        } else {
            None
        };
        let _ = done_tx.send(DbCompletion::NewAccount {
            conn,
            client_id: msg.header.id,
            idx,
            upper_name,
            pass,
            template: Box::new(template),
            create_status: st,
            loaded,
            logs,
        });
    });
    true
}

fn dispatch_account_login_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgAccountLogin::decode(buf) else {
        return false;
    };
    let raw_name = read_cstr(&m.account_name);
    let Some(upper_name) = sanitize_upper(&raw_name) else {
        state.send_signal(conn, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, m.header.id, &[]);
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let pass = read_cstr(&m.account_pass);
    let tid = m.tid;
    let mac = m.mac;
    let force = m.force;
    let client_id = m.header.id;

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let key_name = upper_name.clone();
    executor.enqueue(&key_name, async move {
        let mut logs = Vec::new();
        let outcome = if tid[0] != 0 {
            let (st, loaded, llogs) = pg.load(&upper_name, true).await;
            logs.extend(llogs);
            match (st == StoreStatus::Ok).then_some(loaded).flatten() {
                None => LoginWorkerOutcome::TidNotFound,
                Some(mut file) if file.temp_key[0] != 0 && file.temp_key == tid => {
                    file.temp_key.fill(0);
                    LoginWorkerOutcome::Ready {
                        file: Box::new(file),
                        change_server: true,
                    }
                }
                Some(mut file) => {
                    file.temp_key.fill(0);
                    let (_, _, slogs) = pg.save(&file, false, &[]).await;
                    logs.extend(slogs);
                    LoginWorkerOutcome::TidMismatch
                }
            }
        } else {
            let (st, loaded, _lock, llogs) = pg.login(&upper_name, &pass).await;
            logs.extend(llogs);
            if st == StoreStatus::Ok {
                match loaded {
                    Some(file) => LoginWorkerOutcome::Ready {
                        file: Box::new(file),
                        change_server: false,
                    },
                    None => LoginWorkerOutcome::AuthFailed(StoreStatus::Invalid),
                }
            } else {
                LoginWorkerOutcome::AuthFailed(st)
            }
        };
        let _ = done_tx.send(DbCompletion::Login {
            conn,
            client_id,
            idx,
            upper_name,
            tid,
            mac,
            force,
            outcome,
            logs,
        });
    });
    true
}

fn dispatch_save_mob_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
    is_quit: bool,
) -> bool {
    let Ok(m) = MsgSaveMob::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };

    let (slot, acc_name) = match state.sessions.get(idx) {
        Some(sess) => (sess.slot, read_cstr(&sess.file.info.account_name)),
        None => {
            state.log_msg(format!("err,savemob3 {} -1 {}", m.header.id, m.slot), "-system", 0);
            return true;
        }
    };
    let msg_acc = read_cstr(&m.account_name);
    if is_quit && msg_acc != acc_name {
        state.log_msg(
            format!("err,savenquit1 {} {} {acc_name} {msg_acc}", m.header.id, m.slot),
            "-system",
            0,
        );
        remove_session_ram(state, idx);
        executor.enqueue_clear_session(acc_name);
        return true;
    }
    let Some(active_slot) = slot else {
        state.log_msg(
            format!("err,savemob1 {} -1 {} {acc_name} {msg_acc}", m.header.id, m.slot),
            "-system",
            0,
        );
        if is_quit {
            remove_session_ram(state, idx);
            executor.enqueue_clear_session(acc_name);
        }
        return true;
    };
    let s = active_slot.get();
    if is_quit && s as i32 != m.slot {
        state.log_msg(
            format!("err,savenquit2 {} {s} {} {acc_name} {msg_acc}", m.header.id, m.slot),
            "-system",
            0,
        );
        remove_session_ram(state, idx);
        executor.enqueue_clear_session(acc_name);
        return true;
    }

    let handoffs = resolve_packet_handoffs(state, m.handoff_count, &m.handoff);
    let Some(sess_mut) = state.sessions.get_mut(idx) else {
        return true;
    };
    sess_mut.file.donate = m.donate;
    sess_mut.file.chars[s] = m.mob;
    sess_mut.file.mob_extra[s] = m.extra;
    sess_mut.file.affects[s] = m.affect;
    sess_mut.file.cargo[..MAX_CARGO].copy_from_slice(&m.cargo);
    sess_mut.file.short_skill[s] = m.short_skill;
    sess_mut.file.coin = m.coin;
    let file_clone = sess_mut.file.clone();

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let client_id = m.header.id;
    let key_name = acc_name.clone();
    executor.enqueue(&key_name, async move {
        let (_, meta, mut logs) = pg.save(&file_clone, is_quit, &handoffs).await;
        if is_quit {
            let slogs = pg.set_session(&acc_name, false).await;
            logs.extend(slogs);
            pg.forget(&acc_name);
        }
        let _ = done_tx.send(DbCompletion::Save {
            conn,
            client_id,
            idx,
            acc_name,
            is_quit,
            meta,
            logs,
        });
    });
    true
}

fn dispatch_no_need_save_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(hdr) = MsgHeader::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, hdr.id as usize) else {
        return true;
    };
    let acc_name = state
        .sessions
        .get(idx)
        .map(|s| read_cstr(&s.file.info.account_name))
        .unwrap_or_default();
    remove_session_ram(state, idx);
    if !acc_name.is_empty() {
        executor.enqueue_clear_session(acc_name.clone());
        let pending = collect_pending_disables(state, idx);
        for (ai, year, yday) in pending {
            executor.enqueue_disable_account(ai, acc_name.clone(), year, yday);
        }
    }
    true
}

fn dispatch_account_secure_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgAccountSecure::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Some((acc_name, secure, unset)) = state.sessions.get(idx).map(|sess| {
        (
            read_cstr(&sess.file.info.account_name),
            sess.secure_pass,
            sess.file.info.numeric_token[0] as i8 == -1,
        )
    }) else {
        return true;
    };
    let change = m.change_numeric;
    if change != 0 && !secure {
        state.log_msg("err,secureverify change error 1", &acc_name, 0);
        return true;
    }

    let tok_bytes: [u8; 6] = m.numeric_token[..6].try_into().unwrap_or([0; 6]);
    let tok_str = read_cstr(&tok_bytes);
    let clean_tok = write_numeric_token(tok_str.as_bytes());
    let client_id = m.header.id;

    if unset || (change == 1 && secure) {
        let Some(mut fclone) = state.sessions.get(idx).map(|s| s.file.clone()) else {
            return true;
        };
        fclone.info.numeric_token = clean_tok;
        let pg = executor.pg.clone();
        let done_tx = executor.done_tx.clone();
        let key_name = acc_name.clone();
        executor.enqueue(&key_name, async move {
            let (status, meta, logs) = pg.save(&fclone, false, &[]).await;
            let _ = done_tx.send(DbCompletion::SecureSet {
                conn,
                client_id,
                idx,
                acc_name,
                clean_tok,
                status,
                meta,
                logs,
            });
        });
        return true;
    }

    if change == 0 && !secure {
        let pg = executor.pg.clone();
        let done_tx = executor.done_tx.clone();
        let key_name = acc_name.clone();
        executor.enqueue(&key_name, async move {
            let (cst, logs) = pg.check_numeric(&acc_name, &tok_str).await;
            let _ = done_tx.send(DbCompletion::SecureCheck {
                conn,
                client_id,
                idx,
                clean_tok,
                ok: cst == StoreStatus::Ok,
                logs,
            });
        });
    } else {
        if let Some(smut) = state.sessions.get_mut(idx) {
            smut.secure_pass = false;
        }
        state.send_signal(conn, opcodes::ACCOUNT_SECURE_FAIL, client_id, &[]);
    }
    true
}

fn dispatch_create_character_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgCreateCharacter::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Some((acc_name, secure, slot_busy)) = state.sessions.get(idx).map(|s| {
        let busy = CharacterSlot::new(m.slot)
            .ok()
            .is_some_and(|cs| s.file.chars[cs.get()].mob_name[0] != 0);
        (read_cstr(&s.file.info.account_name), s.secure_pass, busy)
    }) else {
        return true;
    };

    let Ok(slot) = CharacterSlot::new(m.slot) else {
        state.log_msg("err,newchar  slot out of range", &acc_name, 0);
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    };
    if !(0..4).contains(&m.mob_class) {
        state.log_msg("err,newchar - class out of range", &acc_name, 0);
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }
    if !secure {
        state.log_msg("err,newchar secure illegal", &acc_name, 0);
        return true;
    }
    if !is_valid_char_name(&m.mob_name) {
        state.log_msg("err,newchar - cmd name", &acc_name, 0);
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return false;
    }
    let mob_name = write_cstr::<NAME_LENGTH>(&m.mob_name);
    let char_str = read_cstr(&mob_name);
    if slot_busy {
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        state.log_msg("err,newchar already charged", &acc_name, 0);
        return true;
    }
    let acc_key = normalize_account_key(acc_name.as_bytes());
    if !executor.char_op_inflight.insert(acc_key) {
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }

    let base_mob = state.base_mobs[m.mob_class as usize].clone();
    let Some(mut file_clone) = state.sessions.get(idx).map(|sess| sess.file.clone()) else {
        executor.char_op_inflight.remove(&acc_key);
        return true;
    };
    let s = slot.get();
    file_clone.chars[s] = base_mob;
    file_clone.chars[s].mob_name = mob_name;
    file_clone.mob_extra[s] = MobExtra {
        class_master: CLASS_MASTER_MORTAL,
        mortal_face: file_clone.chars[s].equip[0].index,
        ..MobExtra::default()
    };
    file_clone.affects[s].fill(Default::default());
    file_clone.short_skill[s].fill(0xFF);

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let client_id = m.header.id;
    let key_name = acc_name.clone();
    executor.enqueue(&key_name, async move {
        let (fst, _, _, mut logs) = pg.find_character(&char_str).await;
        if fst != StoreStatus::NoAccount {
            let _ = done_tx.send(DbCompletion::CreateChar {
                conn,
                client_id,
                idx,
                acc_name,
                char_str,
                slot: s,
                file_clone: Box::new(file_clone),
                save_ran: false,
                ok: false,
                meta: SaveReplyMeta::default(),
                logs,
            });
            return;
        }
        let (st, meta, slogs) = pg.save(&file_clone, false, &[]).await;
        logs.extend(slogs);
        if st != StoreStatus::Ok {
            let _ = pg.load(&acc_name, true).await;
        }
        let _ = done_tx.send(DbCompletion::CreateChar {
            conn,
            client_id,
            idx,
            acc_name,
            char_str,
            slot: s,
            file_clone: Box::new(file_clone),
            save_ran: true,
            ok: st == StoreStatus::Ok,
            meta,
            logs,
        });
    });
    true
}

fn dispatch_create_arch_pg(state: &mut DbServerState, executor: &mut AccountExecutor, conn: usize, buf: &[u8]) -> bool {
    let Ok(m) = MsgDbCreateArchCharacter::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Some((acc_name, slot)) = state.sessions.get(idx).and_then(|sess| {
        let slot = (0..MOB_PER_ACCOUNT).find(|&i| sess.file.chars[i].mob_name[0] == 0)?;
        Some((read_cstr(&sess.file.info.account_name), slot))
    }) else {
        state.send_signal(conn, opcodes::DB_CNF_ARCH_FAIL, m.header.id, &[]);
        return true;
    };
    if !(0..4).contains(&m.mob_class) || !is_valid_char_name(&m.mob_name) {
        state.send_signal(conn, opcodes::DB_NEW_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }
    let acc_key = normalize_account_key(acc_name.as_bytes());
    if !executor.char_op_inflight.insert(acc_key) {
        state.send_signal(conn, opcodes::DB_CNF_ARCH_FAIL, m.header.id, &[]);
        return true;
    }

    let mob_name = write_cstr::<NAME_LENGTH>(&m.mob_name);
    let char_str = read_cstr(&mob_name);
    let base_mob = state.base_mobs[m.mob_class as usize].clone();
    let Some(mut file_clone) = state.sessions.get(idx).map(|s| s.file.clone()) else {
        executor.char_op_inflight.remove(&acc_key);
        return true;
    };
    file_clone.chars[slot] = base_mob;
    file_clone.chars[slot].mob_name = mob_name;
    file_clone.mob_extra[slot] = MobExtra {
        class_master: CLASS_MASTER_ARCH,
        mortal_face: m.mortal_face as i16,
        ..MobExtra::default()
    };
    file_clone.mob_extra[slot].arch_quests[0] = m.mortal_slot as i8;
    file_clone.affects[slot].fill(Default::default());
    file_clone.short_skill[slot].fill(0xFF);

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let client_id = m.header.id;
    let key_name = acc_name.clone();
    executor.enqueue(&key_name, async move {
        let (fst, _, _, mut logs) = pg.find_character(&char_str).await;
        if fst != StoreStatus::NoAccount {
            let _ = done_tx.send(DbCompletion::CreateArch {
                conn,
                client_id,
                idx,
                acc_name,
                char_str,
                slot,
                file_clone: Box::new(file_clone),
                save_ran: false,
                ok: false,
                meta: SaveReplyMeta::default(),
                logs,
            });
            return;
        }
        let (st, meta, slogs) = pg.save(&file_clone, false, &[]).await;
        logs.extend(slogs);
        if st != StoreStatus::Ok {
            let _ = pg.load(&acc_name, true).await;
        }
        let _ = done_tx.send(DbCompletion::CreateArch {
            conn,
            client_id,
            idx,
            acc_name,
            char_str,
            slot,
            file_clone: Box::new(file_clone),
            save_ran: true,
            ok: st == StoreStatus::Ok,
            meta,
            logs,
        });
    });
    true
}

fn dispatch_delete_character_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok(m) = MsgDeleteCharacter::decode(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, m.header.id as usize) else {
        return true;
    };
    let Ok(slot) = CharacterSlot::new(m.slot) else {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    };
    let s = slot.get();
    let Some((acc_name, secure, mem_pass, cm, lvl, char_name)) = state.sessions.get(idx).map(|sess| {
        (
            read_cstr(&sess.file.info.account_name),
            sess.secure_pass,
            read_cstr(&sess.file.info.account_pass),
            sess.file.mob_extra[s].class_master,
            sess.file.chars[s].base_score.level,
            read_cstr(&sess.file.chars[s].mob_name),
        )
    }) else {
        return true;
    };
    if !secure {
        state.log_msg("err,deletechar secure illegal", &acc_name, 0);
        return true;
    }

    let given_pass = read_cstr(&m.password);
    let need_db_pass_check = if !mem_pass.is_empty() {
        if given_pass != mem_pass {
            state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
            state.log_msg("err,deletechar password", &acc_name, 0);
            return true;
        }
        false
    } else {
        true
    };

    if (cm != CLASS_MASTER_MORTAL && cm != CLASS_MASTER_ARCH) || lvl >= 219 {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }
    let acc_key = normalize_account_key(acc_name.as_bytes());
    if !executor.char_op_inflight.insert(acc_key) {
        state.send_signal(conn, opcodes::DB_DELETE_CHARACTER_FAIL, m.header.id, &[]);
        return true;
    }

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let client_id = m.header.id;
    let key_name = acc_name.clone();
    executor.enqueue(&key_name, async move {
        let mut logs = Vec::new();
        if need_db_pass_check {
            let (pst, plogs) = pg.verify_password(&acc_name, &given_pass).await;
            logs.extend(plogs);
            if pst != StoreStatus::Ok {
                let _ = done_tx.send(DbCompletion::DeleteChar {
                    conn,
                    client_id,
                    idx,
                    acc_name,
                    char_name,
                    slot: s,
                    wrong_password: true,
                    ok: false,
                    logs,
                });
                return;
            }
        }
        let (fst, owner, found_slot, flogs) = pg.find_character(&char_name).await;
        logs.extend(flogs);
        if fst != StoreStatus::Ok || !owner.eq_ignore_ascii_case(&acc_name) || found_slot < 0 {
            logs.push(("err deletechar w2db not found".to_string(), char_name.clone()));
            let _ = done_tx.send(DbCompletion::DeleteChar {
                conn,
                client_id,
                idx,
                acc_name,
                char_name,
                slot: s,
                wrong_password: false,
                ok: false,
                logs,
            });
            return;
        }
        let (del_st, dlogs) = pg.delete_character(&acc_name, found_slot as u32).await;
        logs.extend(dlogs);
        let _ = done_tx.send(DbCompletion::DeleteChar {
            conn,
            client_id,
            idx,
            acc_name,
            char_name,
            slot: s,
            wrong_password: false,
            ok: del_st == StoreStatus::Ok,
            logs,
        });
    });
    true
}

fn dispatch_server_change_pg(
    state: &mut DbServerState,
    executor: &mut AccountExecutor,
    conn: usize,
    buf: &[u8],
) -> bool {
    let Ok((hdr, new_srv, slot)) = decode_server_change(buf) else {
        return false;
    };
    let Ok(idx) = SessionIdx::from_conn_user(conn, hdr.id as usize) else {
        return true;
    };
    let enc_str = format!("*{new_srv} 100 100 100 100 100 100 100 100 {slot}");
    let enc: [u8; 52] = write_cstr(enc_str.as_bytes());
    let Some(smut) = state.sessions.get_mut(idx) else {
        return true;
    };
    smut.file.temp_key = enc;
    let acc_fixed = smut.file.info.account_name;
    let acc_name = read_cstr(&acc_fixed);
    let fclone = smut.file.clone();

    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    executor.enqueue(&acc_name, async move {
        let (_, meta, logs) = pg.save(&fclone, false, &[]).await;
        let _ = done_tx.send(DbCompletion::ServerChange {
            conn,
            client_id: hdr.id,
            acc_fixed,
            enc,
            meta,
            logs,
        });
    });
    true
}

fn dispatch_bug_report_pg(state: &mut DbServerState, executor: &mut AccountExecutor, buf: &[u8]) -> bool {
    let Ok(m) = MsgDbBugReport::decode(buf) else {
        return true;
    };
    let acc = read_cstr(&m.account_name);
    let mob = read_cstr(&m.mob_name);
    let text = read_cstr(&m.text);
    state.log_msg(
        format!("etc,bug {mob} {} {},{}: {text}", m.server, m.pos_x, m.pos_y),
        &acc,
        0,
    );
    let pg = executor.pg.clone();
    let done_tx = executor.done_tx.clone();
    let key_name = acc.clone();
    executor.enqueue(&key_name, async move {
        let (status, logs) = pg.report_bug(&acc, &mob, m.server, m.pos_x, m.pos_y, &text).await;
        let _ = done_tx.send(DbCompletion::BugReport { acc, status, logs });
    });
    true
}

// ------------------------------------------------------------------ RAM session helpers

fn insert_session_ram(state: &mut DbServerState, idx: SessionIdx, file: AccountFile, mac: [i32; 4]) -> bool {
    let conn = idx.server_and_user().0;
    let acc_name = read_cstr(&file.info.account_name);
    if state.sessions.get(idx).is_some() {
        state.log_msg("err,addAccountlist - already added", &acc_name, 0);
        return false;
    }
    state.record_channel_login(conn, 1);
    state.sessions.insert(AccountSession {
        idx,
        account_key: AccountSession::normalize_name(&file.info.account_name),
        slot: None,
        secure_pass: false,
        mac,
        file,
    });
    true
}

fn remove_session_ram(state: &mut DbServerState, idx: SessionIdx) {
    if state.sessions.get(idx).is_none() {
        return;
    }
    let conn = idx.server_and_user().0;
    state.sessions.remove(idx);
    state.record_channel_login(conn, -1);
}

fn swap_character_names_in_ram(file: &mut AccountFile) -> Option<(String, String)> {
    let (mut left, mut right) = (None, None);
    for (q, ch) in file.chars.iter().enumerate() {
        if ch.mob_name[0] != 0 {
            if ch.equip[13].index == 774 {
                left = Some(q);
            } else if ch.equip[13].index == 775 {
                right = Some(q);
            }
        }
    }
    if let (Some(l), Some(r)) = (left, right) {
        let tmp = file.chars[l].mob_name;
        file.chars[l].mob_name = file.chars[r].mob_name;
        file.chars[r].mob_name = tmp;
        file.chars[l].equip[13].index = 0;
        file.chars[r].equip[13].index = 0;
        return Some((read_cstr(&file.chars[l].mob_name), read_cstr(&file.chars[r].mob_name)));
    }
    None
}

fn collect_pending_disables(state: &mut DbServerState, idx: SessionIdx) -> Vec<(usize, i32, i32)> {
    let mut pending = Vec::new();
    for (ai, adm) in state.admins.iter_mut().enumerate() {
        if adm.level > 2 && adm.disable_id == Some(idx) {
            adm.disable_id = None;
            pending.push((ai, adm.year, adm.year_day));
        }
    }
    pending
}

async fn trigger_pending_disable(
    state: &mut DbServerState,
    idx: SessionIdx,
    acc_name: &str,
    executor: Option<&mut AccountExecutor>,
    shutdown_pg: Option<&PgStore>,
) {
    let pending = collect_pending_disables(state, idx);
    if pending.is_empty() {
        return;
    }
    if let Some(exec) = executor {
        for (ai, year, yday) in pending {
            exec.enqueue_disable_account(ai, acc_name.to_string(), year, yday);
        }
    } else if let Some(pg) = shutdown_pg {
        for (ai, year, yday) in pending {
            let (st, loaded, logs) = pg.load(acc_name, false).await;
            state.push_store_logs(logs);
            if let Some(mut file) = (st == StoreStatus::Ok).then_some(loaded).flatten() {
                file.info.year = year;
                file.info.year_day = yday;
                let (_, _, slogs) = pg.save(&file, false, &[]).await;
                state.push_store_logs(slogs);
                send_admin_notice(state, ai, &format!("Account [{acc_name}] updated"));
            } else {
                send_admin_notice(state, ai, "Account not found");
            }
        }
    }
}
