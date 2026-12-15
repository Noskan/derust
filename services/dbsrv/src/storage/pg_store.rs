//! Direct PostgreSQL persistence store backed by the embedded `w2db` crate (`PgPool`),
//! thread-safe `SerialCoordinator` for anti-dupe trade handoffs, transient retry with backoff,
//! and atomic password-free `w2db_pending/<CONTA>.json` fallback.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::{Item, ItemHandoff};
use dbsrv_core::protocol::{MAX_CARRY, MAX_EQUIP, MOB_PER_ACCOUNT, TOTAL_ITEM_SLOTS};
use dbsrv_core::serials::{
    AccountSerialState, DepartedItem, IncomingHandoff, MAX_DEPARTED_ITEMS, SerialSlots, SerialWorkspace,
    infer_serials_with_workspace, normalize_account_key,
};
use sqlx::PgPool;
use w2db::metrics::METRICS;
use w2db::model::{Account, Container, GuildRecord, RankingSeedRow, ReportBugInput, SaveAccountReply, Status};
use w2db::store::{self, AuthOutcome, PruneReport, SaveMode, SaveOutcome, StoreError};

use super::w2db_helpers::{build_serial_state, map_status, pack_items, slot_meta, write_pending};
use super::{StorageError, StoreStatus};
use crate::wire::{read_cstr, write_cstr, write_numeric_token};

const TRANSIENT_RETRIES: usize = 2;

/// Metrics and dupe alerts yielded by `PgStore::save`.
#[derive(Debug, Clone, Default)]
pub struct SaveReplyMeta {
    pub w2db_failures: u64,
    pub w2db_pending: u64,
    pub dupe_suspects: u64,
    pub alerts: Vec<String>,
}

/// Shared in-memory serial/handoff/numeric tracker protected by a short-lived synchronous `Mutex`
/// (never held across `.await`).
#[derive(Debug, Default)]
struct SerialCoordinator {
    states: HashMap<[u8; 16], AccountSerialState>,
    claimed: HashSet<u64>,
    ws: SerialWorkspace,
    numerics: HashMap<[u8; 16], [u8; 6]>,
}

/// Cloneable direct PostgreSQL store embedded in `DBSrv`.
#[derive(Debug, Clone)]
pub struct PgStore {
    pool: PgPool,
    run_dir: Arc<PathBuf>,
    coord: Arc<Mutex<SerialCoordinator>>,
    require_invite: bool,
}

fn is_transient_db_err(err: &StoreError) -> bool {
    matches!(
        err,
        StoreError::Db(
            sqlx::Error::PoolTimedOut | sqlx::Error::Io(_) | sqlx::Error::Protocol(_) | sqlx::Error::PoolClosed
        )
    )
}

fn db_err_log(what: &str, err: &StoreError) -> String {
    format!("err,w2db {what}: {err}")
}

impl PgStore {
    /// Connects to PostgreSQL, applies embedded `w2db` migrations, and optionally binds
    /// `W2DB_METRICS_ADDR` for local Prometheus scraping.
    pub async fn connect(database_url: &str, run_dir: &Path) -> Result<(Self, String), StorageError> {
        let pool = store::connect_pool(database_url, 16).await.map_err(|e| {
            let msg = format!("postgres indisponível: {e}");
            eprintln!("[w2db] {msg}");
            StorageError::W2DbUnavailable(msg)
        })?;
        store::migrate(&pool).await.map_err(|e| {
            let msg = format!("migração w2db falhou: {e}");
            eprintln!("[w2db] {msg}");
            StorageError::W2DbUnavailable(msg)
        })?;
        sqlx::query_scalar::<_, i32>("SELECT 1")
            .fetch_one(&pool)
            .await
            .map_err(|e| {
                let msg = format!("postgres health check falhou: {e}");
                eprintln!("[w2db] {msg}");
                StorageError::W2DbUnavailable(msg)
            })?;

        METRICS.started();
        if let Ok(addr_str) = std::env::var("W2DB_METRICS_ADDR") {
            let trimmed = addr_str.trim();
            if !trimmed.is_empty() {
                let addr: SocketAddr = trimmed.parse().map_err(|e| {
                    StorageError::W2DbUnavailable(format!("W2DB_METRICS_ADDR inválido '{trimmed}': {e}"))
                })?;
                let listener = w2db::metrics::bind(addr)
                    .await
                    .map_err(|e| StorageError::W2DbUnavailable(format!("falha ao abrir métricas em {addr}: {e}")))?;
                tokio::spawn(w2db::metrics::serve(listener, pool.clone()));
            }
        }

        let require_invite = std::env::var("W2DB_REQUIRE_INVITE")
            .map(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
            .unwrap_or(false);

        Ok((
            Self {
                pool,
                run_dir: Arc::new(run_dir.to_path_buf()),
                coord: Arc::new(Mutex::new(SerialCoordinator::default())),
                require_invite,
            },
            format!("w2db-embedded {}", env!("CARGO_PKG_VERSION")),
        ))
    }

    /// Constructs a `PgStore` directly from an existing `PgPool` (used in tests).
    #[must_use]
    pub fn from_pool(pool: PgPool, run_dir: &Path) -> Self {
        Self {
            pool,
            run_dir: Arc::new(run_dir.to_path_buf()),
            coord: Arc::new(Mutex::new(SerialCoordinator::default())),
            require_invite: false,
        }
    }

    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    pub async fn reset_sessions(&self) -> Vec<(String, String)> {
        let t0 = Instant::now();
        match w2db::admin::reset_sessions(&self.pool).await {
            Ok(_) => {
                METRICS.observe_op("ResetSessions", t0.elapsed(), true);
                Vec::new()
            }
            Err(e) => {
                METRICS.observe_op("ResetSessions", t0.elapsed(), false);
                vec![(db_err_log("reset sessions", &e), "-system".to_string())]
            }
        }
    }

    pub async fn set_session(&self, account: &str, online: bool) -> Vec<(String, String)> {
        let t0 = Instant::now();
        match w2db::admin::set_session(&self.pool, account.as_bytes(), online).await {
            Ok(_) => {
                METRICS.observe_op("SetSession", t0.elapsed(), true);
                Vec::new()
            }
            Err(e) => {
                METRICS.observe_op("SetSession", t0.elapsed(), false);
                let label = if online { "session on" } else { "session off" };
                vec![(db_err_log(label, &e), account.to_string())]
            }
        }
    }

    pub async fn login(
        &self,
        name: &str,
        password: &str,
    ) -> (StoreStatus, Option<AccountFile>, i32, Vec<(String, String)>) {
        let t0 = Instant::now();
        let res = store::login_account(&self.pool, name.as_bytes(), password.as_bytes()).await;
        match res {
            Err(e) => {
                METRICS.observe_op("AccountLogin", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    None,
                    0,
                    vec![(db_err_log("login", &e), name.to_string())],
                )
            }
            Ok((status, acc_opt, lock)) => {
                METRICS.observe_op("AccountLogin", t0.elapsed(), true);
                let st = map_status(status);
                if st != StoreStatus::Ok {
                    return (st, None, lock as i32, Vec::new());
                }
                let Some(acc) = acc_opt else {
                    return (StoreStatus::Invalid, None, lock as i32, Vec::new());
                };
                let Ok((mut file, serials)) = acc.to_account_file() else {
                    return (StoreStatus::Invalid, None, lock as i32, Vec::new());
                };
                file.info.account_pass = write_cstr(password.as_bytes());
                self.record_state(name, acc.version, &file, &serials, true);
                (StoreStatus::Ok, Some(file), lock as i32, Vec::new())
            }
        }
    }

    pub async fn load(&self, name: &str, keep: bool) -> (StoreStatus, Option<AccountFile>, Vec<(String, String)>) {
        let t0 = Instant::now();
        match store::load_account_by_name(&self.pool, name.as_bytes()).await {
            Err(e) => {
                METRICS.observe_op("LoadAccount", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    None,
                    vec![(db_err_log("load", &e), name.to_string())],
                )
            }
            Ok(None) => {
                METRICS.observe_op("LoadAccount", t0.elapsed(), true);
                (StoreStatus::NoAccount, None, Vec::new())
            }
            Ok(Some(acc)) => {
                METRICS.observe_op("LoadAccount", t0.elapsed(), true);
                let Ok((file, serials)) = acc.to_account_file() else {
                    return (StoreStatus::Invalid, None, Vec::new());
                };
                if keep {
                    self.record_state(name, acc.version, &file, &serials, false);
                }
                (StoreStatus::Ok, Some(file), Vec::new())
            }
        }
    }

    async fn load_ephemeral(
        &self,
        name: &str,
    ) -> (
        StoreStatus,
        Option<(u64, AccountFile, SerialSlots)>,
        Vec<(String, String)>,
    ) {
        let t0 = Instant::now();
        match store::load_account_by_name(&self.pool, name.as_bytes()).await {
            Err(e) => {
                METRICS.observe_op("LoadAccount", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    None,
                    vec![(db_err_log("load", &e), name.to_string())],
                )
            }
            Ok(None) => {
                METRICS.observe_op("LoadAccount", t0.elapsed(), true);
                (StoreStatus::NoAccount, None, Vec::new())
            }
            Ok(Some(acc)) => {
                METRICS.observe_op("LoadAccount", t0.elapsed(), true);
                match acc.to_account_file() {
                    Ok((file, serials)) => (StoreStatus::Ok, Some((acc.version, file, serials)), Vec::new()),
                    Err(_) => (StoreStatus::Invalid, None, Vec::new()),
                }
            }
        }
    }

    pub async fn save(
        &self,
        file: &AccountFile,
        logout: bool,
        handoffs: &[ItemHandoff],
    ) -> (StoreStatus, SaveReplyMeta, Vec<(String, String)>) {
        let name = read_cstr(&file.info.account_name);
        let key = normalize_account_key(name.as_bytes());
        let mut logs = Vec::new();
        let mut meta = SaveReplyMeta::default();
        let reason = if logout { "saída" } else { "gravação" };

        let incoming = self.collect_incoming_handoffs(handoffs, &key, &name, &mut logs);
        let now_items = pack_items(file);

        let mut last_account: Option<Account> = None;

        for attempt in 0..2 {
            let have_cached = attempt == 0 && self.has_state(&key);
            if !have_cached {
                let (st, loaded_opt, mut load_logs) = self.load_ephemeral(&name).await;
                logs.append(&mut load_logs);
                let Some((v, loaded_file, loaded_ser)) = loaded_opt else {
                    if st == StoreStatus::Fail {
                        meta.w2db_failures += 1;
                        let fallback_acc = Account::from_account_file(file, &SerialSlots::default(), 0);
                        write_pending(
                            &self.run_dir,
                            &fallback_acc,
                            logout,
                            reason,
                            &name,
                            &mut meta,
                            &mut logs,
                        );
                    }
                    return (st, meta, logs);
                };
                self.record_state(&name, v, &loaded_file, &loaded_ser, false);
            }

            let Some((version, mut inferred, taken_mask)) = self.infer_serials_for(&key, &now_items, &incoming) else {
                meta.w2db_failures += 1;
                let fallback_acc = Account::from_account_file(file, &SerialSlots::default(), 0);
                write_pending(
                    &self.run_dir,
                    &fallback_acc,
                    logout,
                    reason,
                    &name,
                    &mut meta,
                    &mut logs,
                );
                return (StoreStatus::Fail, meta, logs);
            };
            let account = Account::from_account_file(file, &inferred, version);
            last_account = Some(account.clone());

            let t0 = Instant::now();
            let mut db_res = Err(StoreError::Invalid("uninitialized".into()));
            for retry in 0..=TRANSIENT_RETRIES {
                db_res = store::save_account_with_retry(
                    &self.pool,
                    name.as_bytes(),
                    &account,
                    &[],
                    reason,
                    logout,
                    SaveMode::Game,
                )
                .await;
                match &db_res {
                    Err(e) if is_transient_db_err(e) && retry < TRANSIENT_RETRIES => {
                        tokio::time::sleep(Duration::from_millis(50u64 * (retry as u64 + 1))).await;
                    }
                    _ => break,
                }
            }

            match db_res {
                Err(e) => {
                    METRICS.observe_op("SaveAccount", t0.elapsed(), false);
                    logs.push((db_err_log("save", &e), name.clone()));
                    meta.w2db_failures += 1;
                    write_pending(&self.run_dir, &account, logout, reason, &name, &mut meta, &mut logs);
                    return (StoreStatus::Fail, meta, logs);
                }
                Ok(None) => {
                    METRICS.observe_op("SaveAccount", t0.elapsed(), true);
                    logs.push(("err,w2db save account not found".to_string(), name.clone()));
                    meta.w2db_failures += 1;
                    return (StoreStatus::NoAccount, meta, logs);
                }
                Ok(Some(SaveOutcome::VersionConflict(_))) => {
                    METRICS.observe_op("SaveAccount", t0.elapsed(), true);
                    logs.push(("err,w2db version conflict, reloading".to_string(), name.clone()));
                    continue;
                }
                Ok(Some(SaveOutcome::NameTaken)) => {
                    METRICS.observe_op("SaveAccount", t0.elapsed(), true);
                    logs.push(("err,w2db save character name taken".to_string(), name.clone()));
                    meta.w2db_failures += 1;
                    return (StoreStatus::NameTaken, meta, logs);
                }
                Ok(Some(SaveOutcome::Saved(rep))) => {
                    METRICS.observe_op("SaveAccount", t0.elapsed(), true);
                    self.commit_saved_state(&key, &rep, now_items, &mut inferred, &taken_mask);
                    if !rep.dupe_suspects.is_empty() {
                        let alert = format!(
                            "err,w2db {} dupe suspect(s) in {}, new serial {}",
                            rep.dupe_suspects.len(),
                            name,
                            rep.dupe_suspects[0]
                        );
                        logs.push((alert.clone(), name.clone()));
                        eprintln!("[w2db] {alert}");
                        meta.alerts.push(alert);
                        meta.dupe_suspects += rep.dupe_suspects.len() as u64;
                    }
                    if let Some(st) = self
                        .sync_numeric_after_save(&key, &name, file, &mut meta, &mut logs)
                        .await
                    {
                        return (st, meta, logs);
                    }
                    return (StoreStatus::Ok, meta, logs);
                }
            }
        }

        logs.push(("err,w2db version conflict twice".to_string(), name.clone()));
        meta.w2db_failures += 1;
        let acc = last_account.unwrap_or_else(|| Account::from_account_file(file, &SerialSlots::default(), 0));
        write_pending(&self.run_dir, &acc, logout, reason, &name, &mut meta, &mut logs);
        (StoreStatus::Fail, meta, logs)
    }

    async fn sync_numeric_after_save(
        &self,
        key: &[u8; 16],
        name: &str,
        file: &AccountFile,
        meta: &mut SaveReplyMeta,
        logs: &mut Vec<(String, String)>,
    ) -> Option<StoreStatus> {
        let tok_raw = file.info.numeric_token;
        if tok_raw[0] as i8 == -1 || tok_raw[0] == 0 {
            return None;
        }
        let clean_str = read_cstr(&tok_raw);
        if clean_str.is_empty() {
            return None;
        }
        let clean_tok = write_numeric_token(clean_str.as_bytes());
        {
            let guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
            if guard.numerics.get(key) == Some(&clean_tok) {
                return None;
            }
        }
        let t0 = Instant::now();
        match store::set_numeric_by_name(&self.pool, name.as_bytes(), clean_str.as_bytes()).await {
            Ok(Status::Ok) => {
                METRICS.observe_op("SetNumericPassword", t0.elapsed(), true);
                let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
                guard.numerics.insert(*key, clean_tok);
                None
            }
            Ok(st) => {
                METRICS.observe_op("SetNumericPassword", t0.elapsed(), true);
                meta.w2db_failures += 1;
                logs.push((format!("err,w2db numeric status {st:?}"), name.to_string()));
                Some(StoreStatus::Fail)
            }
            Err(e) => {
                METRICS.observe_op("SetNumericPassword", t0.elapsed(), false);
                meta.w2db_failures += 1;
                logs.push((db_err_log("numeric", &e), name.to_string()));
                Some(StoreStatus::Fail)
            }
        }
    }

    pub async fn create_account(
        &self,
        name: &str,
        password: &str,
        bonus: bool,
    ) -> (StoreStatus, Vec<(String, String)>) {
        let t0 = Instant::now();
        match store::create_account_direct(
            &self.pool,
            name.as_bytes(),
            password.as_bytes(),
            bonus,
            None,
            self.require_invite,
        )
        .await
        {
            Ok(st) => {
                METRICS.observe_op("CreateAccount", t0.elapsed(), true);
                (map_status(st), Vec::new())
            }
            Err(e) => {
                METRICS.observe_op("CreateAccount", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    vec![(db_err_log("create account", &e), name.to_string())],
                )
            }
        }
    }

    pub async fn set_password(&self, name: &str, password: &str) -> (StoreStatus, Vec<(String, String)>) {
        let t0 = Instant::now();
        match store::set_password_by_name(&self.pool, name.as_bytes(), password.as_bytes()).await {
            Ok(st) => {
                METRICS.observe_op("SetPassword", t0.elapsed(), true);
                (map_status(st), Vec::new())
            }
            Err(e) => {
                METRICS.observe_op("SetPassword", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    vec![(db_err_log("set password", &e), name.to_string())],
                )
            }
        }
    }

    pub async fn verify_password(&self, name: &str, password: &str) -> (StoreStatus, Vec<(String, String)>) {
        let t0 = Instant::now();
        match store::authenticate_account(&self.pool, name.as_bytes(), password.as_bytes(), false).await {
            Ok(AuthOutcome::Ok(_)) => {
                METRICS.observe_op("VerifyPassword", t0.elapsed(), true);
                (StoreStatus::Ok, Vec::new())
            }
            Ok(AuthOutcome::Fail(st, _)) => {
                METRICS.observe_op("VerifyPassword", t0.elapsed(), true);
                (map_status(st), Vec::new())
            }
            Err(e) => {
                METRICS.observe_op("VerifyPassword", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    vec![(db_err_log("verify password", &e), name.to_string())],
                )
            }
        }
    }

    pub async fn check_numeric(&self, name: &str, numeric: &str) -> (StoreStatus, Vec<(String, String)>) {
        let key = normalize_account_key(name.as_bytes());
        {
            let guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = guard.numerics.get(&key)
                && cached[0] != 0
            {
                return if read_cstr(cached) == numeric {
                    (StoreStatus::Ok, Vec::new())
                } else {
                    (StoreStatus::WrongPassword, Vec::new())
                };
            }
        }
        let t0 = Instant::now();
        match store::authenticate_account(&self.pool, name.as_bytes(), numeric.as_bytes(), true).await {
            Ok(AuthOutcome::Ok(_)) => {
                METRICS.observe_op("CheckNumericPassword", t0.elapsed(), true);
                let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
                guard.numerics.insert(key, write_numeric_token(numeric.as_bytes()));
                (StoreStatus::Ok, Vec::new())
            }
            Ok(AuthOutcome::Fail(st, _)) => {
                METRICS.observe_op("CheckNumericPassword", t0.elapsed(), true);
                (map_status(st), Vec::new())
            }
            Err(e) => {
                METRICS.observe_op("CheckNumericPassword", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    vec![(db_err_log("numeric check", &e), name.to_string())],
                )
            }
        }
    }

    pub async fn find_character(&self, name: &str) -> (StoreStatus, String, i32, Vec<(String, String)>) {
        let t0 = Instant::now();
        match store::find_character(&self.pool, name.as_bytes()).await {
            Ok(Some((acc, slot))) => {
                METRICS.observe_op("FindCharacter", t0.elapsed(), true);
                (StoreStatus::Ok, acc, i32::from(slot), Vec::new())
            }
            Ok(None) => {
                METRICS.observe_op("FindCharacter", t0.elapsed(), true);
                (StoreStatus::NoAccount, String::new(), -1, Vec::new())
            }
            Err(e) => {
                METRICS.observe_op("FindCharacter", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    String::new(),
                    -1,
                    vec![(db_err_log("find character", &e), name.to_string())],
                )
            }
        }
    }

    pub async fn delete_character(&self, account: &str, slot: u32) -> (StoreStatus, Vec<(String, String)>) {
        let key = normalize_account_key(account.as_bytes());
        let mut logs = Vec::new();
        let mut expected_version = {
            let guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
            guard.states.get(&key).map(|s| s.version)
        };
        if expected_version.is_none() {
            let (st, loaded, mut llogs) = self.load_ephemeral(account).await;
            logs.append(&mut llogs);
            let Some((v, _, _)) = loaded else {
                return (st, logs);
            };
            expected_version = Some(v);
        }
        let mut ver = expected_version.unwrap_or(0);
        for _ in 0..2 {
            let t0 = Instant::now();
            match store::delete_character(&self.pool, account.as_bytes(), ver, slot, None).await {
                Ok(rep) => {
                    METRICS.observe_op("DeleteCharacter", t0.elapsed(), true);
                    if rep.status == Status::VersionConflict {
                        ver = rep.version;
                        continue;
                    }
                    let st = map_status(rep.status);
                    if st == StoreStatus::Ok {
                        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(state) = guard.states.get_mut(&key) {
                            state.version = rep.version;
                            let eq_s = SerialSlots::equip_offset(slot as usize, 0);
                            let ca_s = SerialSlots::carry_offset(slot as usize, 0);
                            state.serials[eq_s..eq_s + MAX_EQUIP].fill(0);
                            state.serials[ca_s..ca_s + MAX_CARRY].fill(0);
                            state.items[eq_s..eq_s + MAX_EQUIP].fill(0);
                            state.items[ca_s..ca_s + MAX_CARRY].fill(0);
                        }
                    }
                    return (st, logs);
                }
                Err(e) => {
                    METRICS.observe_op("DeleteCharacter", t0.elapsed(), false);
                    logs.push((db_err_log("delete character", &e), account.to_string()));
                    return (StoreStatus::Fail, logs);
                }
            }
        }
        (StoreStatus::Fail, logs)
    }

    pub async fn report_bug(
        &self,
        account: &str,
        character: &str,
        server: i32,
        pos_x: i32,
        pos_y: i32,
        text: &str,
    ) -> (StoreStatus, Vec<(String, String)>) {
        let t0 = Instant::now();
        let input = ReportBugInput {
            account_name: account.as_bytes().to_vec(),
            character_name: character.as_bytes().to_vec(),
            server,
            pos_x,
            pos_y,
            text: text.as_bytes().to_vec(),
        };
        match store::report_bug(&self.pool, &input).await {
            Ok(Some(_)) => {
                METRICS.observe_op("ReportBug", t0.elapsed(), true);
                (StoreStatus::Ok, Vec::new())
            }
            Ok(None) => {
                METRICS.observe_op("ReportBug", t0.elapsed(), true);
                (StoreStatus::RateLimited, Vec::new())
            }
            Err(StoreError::Invalid(_)) => {
                METRICS.observe_op("ReportBug", t0.elapsed(), true);
                (StoreStatus::Invalid, Vec::new())
            }
            Err(e) => {
                METRICS.observe_op("ReportBug", t0.elapsed(), false);
                (
                    StoreStatus::Fail,
                    vec![(db_err_log("bug report", &e), account.to_string())],
                )
            }
        }
    }

    // ---------------------------------------------------------------- estado de mundo e manutenção

    pub async fn load_world_state(
        &self,
        server_index: i16,
    ) -> Result<(Option<DbConfig>, Vec<GuildRecord>, Vec<RankingSeedRow>), StoreError> {
        let cfg = store::load_world_config(&self.pool, server_index).await?;
        let guilds = store::load_guilds(&self.pool).await?;
        let ranking = store::load_top_ranking(&self.pool, 500).await?;
        Ok((cfg, guilds, ranking))
    }

    pub fn spawn_upsert_guild_info(&self, guild_id: u16, info: GuildInfo) {
        let pool = self.pool.clone();
        tokio::spawn(async move {
            let t0 = Instant::now();
            match store::upsert_guild_info(&pool, guild_id, info).await {
                Ok(()) => METRICS.observe_op("UpsertGuild", t0.elapsed(), true),
                Err(e) => {
                    METRICS.observe_op("UpsertGuild", t0.elapsed(), false);
                    eprintln!("[w2db] err,upsert guild {guild_id}: {e}");
                }
            }
        });
    }

    pub fn spawn_set_guild_ally(&self, guild_id: u16, ally: u16) {
        let pool = self.pool.clone();
        tokio::spawn(async move {
            let t0 = Instant::now();
            match store::set_guild_ally(&pool, guild_id, ally).await {
                Ok(()) => METRICS.observe_op("SetGuildAlly", t0.elapsed(), true),
                Err(e) => {
                    METRICS.observe_op("SetGuildAlly", t0.elapsed(), false);
                    eprintln!("[w2db] err,set guild ally {guild_id}: {e}");
                }
            }
        });
    }

    pub fn spawn_set_guild_war(&self, guild_id: u16, war: u16) {
        let pool = self.pool.clone();
        tokio::spawn(async move {
            let t0 = Instant::now();
            match store::set_guild_war(&pool, guild_id, war).await {
                Ok(()) => METRICS.observe_op("SetGuildWar", t0.elapsed(), true),
                Err(e) => {
                    METRICS.observe_op("SetGuildWar", t0.elapsed(), false);
                    eprintln!("[w2db] err,set guild war {guild_id}: {e}");
                }
            }
        });
    }

    pub fn spawn_save_world_config(&self, server_index: i16, cfg: DbConfig) {
        let pool = self.pool.clone();
        tokio::spawn(async move {
            let t0 = Instant::now();
            match store::save_world_config(&pool, server_index, cfg).await {
                Ok(()) => METRICS.observe_op("SaveWorldConfig", t0.elapsed(), true),
                Err(e) => {
                    METRICS.observe_op("SaveWorldConfig", t0.elapsed(), false);
                    eprintln!("[w2db] err,save world_config {server_index}: {e}");
                }
            }
        });
    }

    pub async fn prune_maintenance(&self, orphan_days: i64) -> Result<PruneReport, StoreError> {
        let t0 = Instant::now();
        let res = store::prune_maintenance(&self.pool, orphan_days).await;
        METRICS.observe_op("PruneMaintenance", t0.elapsed(), res.is_ok());
        res
    }

    // ---------------------------------------------------------------- coordenador de seriais

    fn has_state(&self, key: &[u8; 16]) -> bool {
        self.coord
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .states
            .contains_key(key)
    }

    fn infer_serials_for(
        &self,
        key: &[u8; 16],
        now_items: &[u64; TOTAL_ITEM_SLOTS],
        incoming: &[IncomingHandoff],
    ) -> Option<(u64, SerialSlots, [bool; TOTAL_ITEM_SLOTS])> {
        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
        let SerialCoordinator { states, ws, .. } = &mut *guard;
        let st_ref = states.get(key)?;
        let mut inferred = SerialSlots::default();
        infer_serials_with_workspace(now_items, st_ref, incoming, &mut inferred, ws);
        let mut taken = [false; TOTAL_ITEM_SLOTS];
        for (i, slot) in taken.iter_mut().enumerate() {
            *slot = ws.is_taken(i);
        }
        Some((st_ref.version, inferred, taken))
    }

    fn commit_saved_state(
        &self,
        key: &[u8; 16],
        rep: &SaveAccountReply,
        now_items: [u64; TOTAL_ITEM_SLOTS],
        inferred: &mut SerialSlots,
        taken_mask: &[bool; TOTAL_ITEM_SLOTS],
    ) {
        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
        let SerialCoordinator { states, claimed, .. } = &mut *guard;
        let Some(st) = states.get_mut(key) else {
            return;
        };
        for (i, &prev_ser) in st.serials.iter().enumerate() {
            if prev_ser == 0 {
                continue;
            }
            let was_claimed = claimed.remove(&prev_ser);
            if taken_mask[i] || was_claimed {
                continue;
            }
            let (ch, carry) = slot_meta(i);
            st.gone.push(DepartedItem {
                item: Item::from_bits(st.items[i]),
                serial: prev_ser,
                char_slot: ch,
                carry_slot: carry,
            });
        }
        if st.gone.len() > MAX_DEPARTED_ITEMS {
            let excess = st.gone.len() - MAX_DEPARTED_ITEMS;
            st.gone.drain(..excess);
        }
        for a in &rep.assigned {
            let (c, s) = (a.character_slot as usize, a.slot as usize);
            match a.container {
                Container::Equip if c < MOB_PER_ACCOUNT && s < MAX_EQUIP => {
                    inferred.serials[SerialSlots::equip_offset(c, s)] = a.serial;
                }
                Container::Carry if c < MOB_PER_ACCOUNT && s < MAX_CARRY => {
                    inferred.serials[SerialSlots::carry_offset(c, s)] = a.serial;
                }
                Container::Cargo if s < dbsrv_core::protocol::MAX_CARGO => {
                    inferred.serials[SerialSlots::cargo_offset(s)] = a.serial;
                }
                _ => {}
            }
        }
        st.version = rep.version;
        st.items = now_items;
        st.serials = inferred.serials;
    }

    fn record_state(&self, name: &str, version: u64, file: &AccountFile, serials: &SerialSlots, clear_numeric: bool) {
        let key = normalize_account_key(name.as_bytes());
        let mut next = build_serial_state(file, serials, version);
        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(prev) = guard.states.get(&key) {
            next.gone = prev.gone.clone();
        }
        guard.states.insert(key, next);
        if clear_numeric {
            guard.numerics.remove(&key);
        }
    }

    fn collect_incoming_handoffs(
        &self,
        handoffs: &[ItemHandoff],
        self_key: &[u8; 16],
        name: &str,
        logs: &mut Vec<(String, String)>,
    ) -> Vec<IncomingHandoff> {
        let mut incoming = Vec::with_capacity(handoffs.len());
        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
        let SerialCoordinator { states, claimed, .. } = &mut *guard;
        for h in handoffs {
            let from_key = normalize_account_key(&h.from_account);
            let serial = if &from_key == self_key {
                0
            } else if let Some(giver) = states.get_mut(&from_key) {
                let target_bits = h.item.to_bits();
                let mut found = 0u64;
                if (0..MOB_PER_ACCOUNT as i32).contains(&h.from_char) && (0..MAX_CARRY as i32).contains(&h.from_carry) {
                    let idx = SerialSlots::carry_offset(h.from_char as usize, h.from_carry as usize);
                    let ser = giver.serials[idx];
                    if ser != 0 && giver.items[idx] == target_bits && !claimed.contains(&ser) {
                        claimed.insert(ser);
                        found = ser;
                    }
                }
                if found == 0 {
                    let mut best: Option<usize> = None;
                    for (i, d) in giver.gone.iter().enumerate() {
                        if d.item.to_bits() != target_bits {
                            continue;
                        }
                        best = Some(i);
                        if d.char_slot == h.from_char && d.carry_slot == h.from_carry {
                            break;
                        }
                    }
                    if let Some(pos) = best {
                        found = giver.gone.remove(pos).serial;
                    }
                }
                found
            } else {
                0
            };
            if serial != 0 {
                incoming.push(IncomingHandoff { item: h.item, serial });
            } else {
                logs.push((
                    format!(
                        "err,w2db handoff not resolved: item {} from {} carry {}",
                        h.item.index,
                        read_cstr(&h.from_account),
                        h.from_carry
                    ),
                    name.to_string(),
                ));
            }
        }
        incoming
    }

    pub fn forget(&self, account: &str) {
        let key = normalize_account_key(account.as_bytes());
        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
        guard.states.remove(&key);
        guard.numerics.remove(&key);
    }

    /// Claims the most recent departed item serial matching `item` for `account` (after a preceding
    /// `DB_SAVE_MOB` removed the item from inventory/cargo for market listing or buy-order fill).
    #[must_use]
    pub fn take_departed_serial(&self, account: &str, item: Item) -> Option<i64> {
        let key = normalize_account_key(account.as_bytes());
        let target_bits = item.to_bits();
        let mut guard = self.coord.lock().unwrap_or_else(|e| e.into_inner());
        let st = guard.states.get_mut(&key)?;
        let pos = st.gone.iter().rposition(|d| d.item.to_bits() == target_bits)?;
        let ser = st.gone.remove(pos).serial;
        (ser > 0).then_some(ser as i64)
    }
}
