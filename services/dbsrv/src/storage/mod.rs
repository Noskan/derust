//! Persistence abstraction over direct PostgreSQL (`w2db` crate), legacy flat files, and
//! in-memory test stores.

pub mod flatfile;
pub mod memory;
pub mod pg_store;
pub mod w2db_helpers;

use std::path::Path;

use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::account_types::AccountFile;
use dbsrv_core::protocol::types::ItemHandoff;
use dbsrv_core::protocol::{ACCOUNTNAME_LENGTH, ACCOUNTPASS_LENGTH};
use thiserror::Error;
use w2db::model::{GuildRecord, RankingSeedRow};

pub use flatfile::FlatFileStore;
pub use memory::MemoryStore;
pub use pg_store::{PgStore, SaveReplyMeta};

use crate::wire::{read_cstr, write_cstr, write_upper_cstr};

/// Result status codes returned by storage operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreStatus {
    Ok,
    NoAccount,
    WrongPassword,
    Locked,
    Exists,
    NameTaken,
    NumericNotSet,
    Invalid,
    RateLimited,
    Banned,
    Fail,
}

/// Errors raised during storage initialization or I/O.
#[derive(Debug, Error)]
pub enum StorageError {
    #[error("w2db/postgres connection or health check failed: {0}")]
    W2DbUnavailable(String),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

/// Unified storage backend enum (`Pg` / `FlatFile` / `Memory`).
#[derive(Debug)]
pub enum StorageBackend {
    Pg(PgStore),
    FlatFile(FlatFileStore),
    Memory(MemoryStore),
}

impl StorageBackend {
    /// Returns `true` when backed by PostgreSQL (`w2db` embedded crate).
    #[must_use]
    pub const fn is_w2db(&self) -> bool {
        matches!(self, Self::Pg(_))
    }

    /// Returns a cloneable [`PgStore`] handle when backed by PostgreSQL.
    #[must_use]
    pub fn pg(&self) -> Option<&PgStore> {
        match self {
            Self::Pg(pg) => Some(pg),
            _ => None,
        }
    }

    /// Initializes either [`PgStore`] (from `DATABASE_URL` or `w2db.txt`) or legacy `FlatFileStore`.
    pub async fn connect_from_dir(run_dir: &Path) -> Result<(Self, Option<String>), StorageError> {
        if let Some(url) = resolve_database_url(run_dir) {
            let (pg, ver) = PgStore::connect(&url, run_dir).await?;
            return Ok((Self::Pg(pg), Some(format!("sys,w2db {ver} (PostgreSQL direto)"))));
        }
        Ok((Self::FlatFile(FlatFileStore::new(run_dir)), None))
    }

    pub async fn reset_sessions(&mut self) -> Vec<(String, String)> {
        if let Self::Pg(pg) = self {
            return pg.reset_sessions().await;
        }
        Vec::new()
    }

    pub async fn load_world_state(
        &self,
        server_index: i16,
    ) -> Result<Option<(Option<DbConfig>, Vec<GuildRecord>, Vec<RankingSeedRow>)>, String> {
        if let Self::Pg(pg) = self {
            let res = pg.load_world_state(server_index).await.map_err(|e| e.to_string())?;
            return Ok(Some(res));
        }
        Ok(None)
    }

    pub fn persist_guild_info(&self, guild_id: u16, info: GuildInfo) {
        if let Self::Pg(pg) = self {
            pg.spawn_upsert_guild_info(guild_id, info);
        }
    }

    pub fn persist_guild_ally(&self, guild_id: u16, ally: u16) {
        if let Self::Pg(pg) = self {
            pg.spawn_set_guild_ally(guild_id, ally);
        }
    }

    pub fn persist_guild_war(&self, guild_id: u16, war: u16) {
        if let Self::Pg(pg) = self {
            pg.spawn_set_guild_war(guild_id, war);
        }
    }

    pub fn persist_world_config(&self, server_index: i16, cfg: DbConfig) {
        if let Self::Pg(pg) = self {
            pg.spawn_save_world_config(server_index, cfg);
        }
    }

    pub async fn login(
        &mut self,
        account: &str,
        password: &str,
    ) -> (StoreStatus, Option<AccountFile>, i32, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => pg.login(account, password).await,
            Self::FlatFile(fs) => match fs.read_account(account) {
                Ok(Some(file)) if read_cstr(&file.info.account_pass) == password => {
                    (StoreStatus::Ok, Some(file), 0, Vec::new())
                }
                Ok(Some(_)) => (StoreStatus::WrongPassword, None, 0, Vec::new()),
                Ok(None) | Err(_) => (StoreStatus::NoAccount, None, 0, Vec::new()),
            },
            Self::Memory(mem) => mem.login(account, password),
        }
    }

    pub async fn load(
        &mut self,
        account: &str,
        keep: bool,
    ) -> (StoreStatus, Option<AccountFile>, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => pg.load(account, keep).await,
            Self::FlatFile(fs) => match fs.read_account(account) {
                Ok(Some(file)) => (StoreStatus::Ok, Some(file), Vec::new()),
                _ => (StoreStatus::NoAccount, None, Vec::new()),
            },
            Self::Memory(mem) => match mem.accounts.get(&account.to_ascii_uppercase()) {
                Some(file) => (StoreStatus::Ok, Some(file.clone()), Vec::new()),
                None => (StoreStatus::NoAccount, None, Vec::new()),
            },
        }
    }

    pub async fn save(
        &mut self,
        file: &AccountFile,
        logout: bool,
        handoffs: &[ItemHandoff],
    ) -> (StoreStatus, SaveReplyMeta, Vec<(String, String)>) {
        let name = read_cstr(&file.info.account_name);
        match self {
            Self::Pg(pg) => pg.save(file, logout, handoffs).await,
            Self::FlatFile(fs) => {
                let st = if fs.write_account(file).is_ok() {
                    StoreStatus::Ok
                } else {
                    StoreStatus::Fail
                };
                (st, SaveReplyMeta::default(), Vec::new())
            }
            Self::Memory(mem) => {
                mem.accounts.insert(name.to_ascii_uppercase(), file.clone());
                (StoreStatus::Ok, SaveReplyMeta::default(), Vec::new())
            }
        }
    }

    pub async fn create_account(
        &mut self,
        account: &str,
        password: &str,
        info: Option<&AccountFile>,
        bonus: bool,
    ) -> (StoreStatus, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => pg.create_account(account, password, bonus).await,
            Self::FlatFile(fs) => {
                if fs.read_account(account).ok().flatten().is_some() {
                    return (StoreStatus::Exists, Vec::new());
                }
                let mut acc = info.cloned().unwrap_or_default();
                acc.info.account_name = write_upper_cstr::<ACCOUNTNAME_LENGTH>(account.as_bytes());
                acc.info.account_pass = write_cstr::<ACCOUNTPASS_LENGTH>(password.as_bytes());
                acc.info.numeric_token[0] = (-1i8) as u8;
                let st = if fs.write_account(&acc).is_ok() {
                    StoreStatus::Ok
                } else {
                    StoreStatus::Fail
                };
                (st, Vec::new())
            }
            Self::Memory(mem) => mem.create_account(account, password, info),
        }
    }

    pub async fn set_password(&mut self, account: &str, password: &str) -> (StoreStatus, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => pg.set_password(account, password).await,
            Self::FlatFile(fs) => match fs.read_account(account) {
                Ok(Some(mut acc)) => {
                    acc.info.account_pass = write_cstr::<ACCOUNTPASS_LENGTH>(password.as_bytes());
                    let st = if fs.write_account(&acc).is_ok() {
                        StoreStatus::Ok
                    } else {
                        StoreStatus::Fail
                    };
                    (st, Vec::new())
                }
                _ => (StoreStatus::NoAccount, Vec::new()),
            },
            Self::Memory(mem) => mem.set_password(account, password),
        }
    }

    pub async fn check_numeric(&mut self, account: &str, numeric: &str) -> (StoreStatus, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => pg.check_numeric(account, numeric).await,
            Self::FlatFile(_) | Self::Memory(_) => (StoreStatus::Ok, Vec::new()),
        }
    }

    pub async fn create_character(&mut self, account: &str, char_name: &str) -> (bool, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => {
                let (st, _, _, logs) = pg.find_character(char_name).await;
                (st == StoreStatus::NoAccount, logs)
            }
            Self::FlatFile(fs) => (fs.create_character(account, char_name), Vec::new()),
            Self::Memory(mem) => (mem.create_character(account, char_name), Vec::new()),
        }
    }

    pub async fn delete_character(&mut self, account: &str, char_name: &str) -> (bool, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => {
                let (st, owner, slot, mut logs) = pg.find_character(char_name).await;
                if st != StoreStatus::Ok || !owner.eq_ignore_ascii_case(account) || slot < 0 {
                    logs.push(("err deletechar w2db not found".to_string(), char_name.to_string()));
                    return (false, logs);
                }
                let (del_st, mut del_logs) = pg.delete_character(account, slot as u32).await;
                logs.append(&mut del_logs);
                (del_st == StoreStatus::Ok, logs)
            }
            Self::FlatFile(fs) => (fs.delete_character(char_name), Vec::new()),
            Self::Memory(mem) => (mem.chars.remove(&char_name.to_ascii_uppercase()).is_some(), Vec::new()),
        }
    }

    pub async fn find_character(&mut self, char_name: &str) -> Option<(String, i32)> {
        match self {
            Self::Pg(pg) => {
                let (st, acc, slot, _) = pg.find_character(char_name).await;
                (st == StoreStatus::Ok).then_some((acc, slot))
            }
            Self::FlatFile(fs) => fs.find_account_by_char(char_name).map(|acc| (acc, -1)),
            Self::Memory(mem) => mem
                .chars
                .get(&char_name.to_ascii_uppercase())
                .map(|acc| (acc.clone(), -1)),
        }
    }

    pub async fn report_bug(
        &mut self,
        account: &str,
        character: &str,
        server: i32,
        x: i32,
        y: i32,
        text: &str,
    ) -> (StoreStatus, Vec<(String, String)>) {
        match self {
            Self::Pg(pg) => pg.report_bug(account, character, server, x, y, text).await,
            Self::FlatFile(_) => (StoreStatus::Ok, Vec::new()),
            Self::Memory(mem) => {
                mem.bug_reports.push((
                    account.to_string(),
                    character.to_string(),
                    server,
                    x,
                    y,
                    text.to_string(),
                ));
                (StoreStatus::Ok, Vec::new())
            }
        }
    }

    pub async fn set_session(&mut self, account: &str, online: bool) -> Vec<(String, String)> {
        if let Self::Pg(pg) = self {
            return pg.set_session(account, online).await;
        }
        Vec::new()
    }

    pub fn forget(&mut self, account: &str) {
        if let Self::Pg(pg) = self {
            pg.forget(account);
        }
    }
}

/// Resolves PostgreSQL connection URL from `DATABASE_URL` env var or `<run_dir>/w2db.txt`.
#[must_use]
pub fn resolve_database_url(run_dir: &Path) -> Option<String> {
    if let Ok(env) = std::env::var("DATABASE_URL") {
        let trimmed = env.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }
    let raw = std::fs::read_to_string(run_dir.join("w2db.txt")).ok()?;
    let line = raw.lines().next()?.trim();
    (!line.is_empty()).then(|| line.to_string())
}
