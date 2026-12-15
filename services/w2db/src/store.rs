//! Acesso ao Postgres: conta inteira com diff incremental de itens/personagens, estado de mundo
//! (guildas, sapphire, ranking), autenticação, manutenção periódica e recuperação de `w2db_pending`.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use dbsrv_core::guild::{DbConfig, GuildInfo};
use dbsrv_core::protocol::types::{Affect, Item, ItemEffect};
use serde::{Deserialize, Serialize};
use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, Transaction};

use crate::legacy::{self, cp1252_to_string, name_key};
use crate::metrics::{METRICS, Metrics};
use crate::model::{
    self, Account, AssignedSerial, Container, GuildRecord, MobData, MobExtraData, PendingAccountFile, RankingSeedRow,
    ReportBugInput, SaveAccountReply, Status, StoredItem,
};
use crate::{admin, auth};

/// Versões guardadas por conta em `account_versions`.
pub const KEEP_VERSIONS: i64 = 20;

/// TTL padrão (em dias) antes de purgar itens órfãos (`container = 0`) da tabela `items`.
pub const DEFAULT_ORPHAN_TTL_DAYS: i64 = 7;

/// Máximo de tentativas em caso de deadlock PostgreSQL (`40P01`).
const MAX_DEADLOCK_RETRIES: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Db(#[from] sqlx::Error),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl From<legacy::LegacyError> for StoreError {
    fn from(e: legacy::LegacyError) -> Self {
        StoreError::Invalid(e.to_string())
    }
}

impl From<model::ModelError> for StoreError {
    fn from(e: model::ModelError) -> Self {
        StoreError::Invalid(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Conecta ao Postgres com timeouts defensivos alinhados ao ciclo do `DBSrv`.
pub async fn connect_pool(url: &str, max_connections: u32) -> std::result::Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(3))
        .idle_timeout(Some(Duration::from_secs(300)))
        .max_lifetime(Some(Duration::from_secs(1800)))
        .connect(url)
        .await
}

/// Aplica as migrações embutidas no banco.
pub async fn migrate(pool: &PgPool) -> std::result::Result<(), sqlx::migrate::MigrateError> {
    sqlx::migrate!().run(pool).await
}

/// Retorna `true` se o erro for um deadlock PostgreSQL (`SQLSTATE 40P01`).
pub fn is_deadlock(err: &StoreError) -> bool {
    matches!(
        err,
        StoreError::Db(sqlx::Error::Database(db)) if db.code().as_deref() == Some("40P01")
    )
}

/// O que vai em `characters.data`.
#[derive(Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(default)]
struct CharData {
    mob: MobData,
    extra: MobExtraData,
    affects: Vec<Affect>,
    short_skill: Vec<u8>,
}

/// Campos de autenticação da conta.
pub struct AccountAuth {
    pub id: i64,
    pub password_hash: String,
    pub numeric_hash: Option<String>,
    pub failed_logins: i32,
    pub locked_until: Option<chrono::DateTime<chrono::Utc>>,
    pub banned_until: Option<chrono::DateTime<chrono::Utc>>,
}

/// Resultado de [`authenticate_account`].
pub enum AuthOutcome {
    Ok(AccountAuth),
    Fail(Status, u32),
}

fn text(name: &[u8]) -> String {
    cp1252_to_string(name)
}

fn key(name: &[u8]) -> String {
    cp1252_to_string(&name_key(name))
}

/// Nome de conta ou personagem aceito pelo banco: 1..15 bytes, sem zero.
pub fn valid_name(name: &[u8]) -> bool {
    !name.is_empty() && name.len() < legacy::NAME_LENGTH && !name.contains(&0)
}

/// Senha de conta e senha numérica: 1..15 bytes sem zero.
pub fn valid_secret(s: &[u8]) -> bool {
    !s.is_empty() && s.len() < legacy::ACCOUNTPASS_LENGTH && !s.contains(&0)
}

// ---------------------------------------------------------------- contas e autenticação

pub async fn account_auth(pool: &PgPool, name: &[u8]) -> Result<Option<AccountAuth>> {
    let row = sqlx::query!(
        "SELECT id, password_hash, numeric_hash, failed_logins, locked_until, banned_until
         FROM accounts WHERE name_key = $1",
        key(name)
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| AccountAuth {
        id: r.id,
        password_hash: r.password_hash,
        numeric_hash: r.numeric_hash,
        failed_logins: r.failed_logins,
        locked_until: r.locked_until,
        banned_until: r.banned_until,
    }))
}

/// Confere bloqueio, senha (ou senha numérica) em Argon2id fora do Tokio e atualiza contadores.
pub async fn authenticate_account(pool: &PgPool, name: &[u8], secret: &[u8], numeric: bool) -> Result<AuthOutcome> {
    let Some(a) = account_auth(pool, name).await? else {
        auth::verify_async(secret.to_vec(), auth::dummy_hash().to_string()).await;
        Metrics::inc(&METRICS.login_no_account);
        return Ok(AuthOutcome::Fail(Status::NoAccount, 0));
    };
    if let Some(until) = a.locked_until {
        let left = (until - chrono::Utc::now()).num_seconds();
        if left > 0 {
            Metrics::inc(&METRICS.login_locked);
            return Ok(AuthOutcome::Fail(Status::Locked, left as u32));
        }
    }
    let hash = if numeric {
        match &a.numeric_hash {
            Some(h) => h.clone(),
            None => return Ok(AuthOutcome::Fail(Status::NumericNotSet, 0)),
        }
    } else {
        a.password_hash.clone()
    };
    if !auth::verify_async(secret.to_vec(), hash).await {
        Metrics::inc(if numeric {
            &METRICS.numeric_wrong
        } else {
            &METRICS.login_wrong_password
        });
        record_login_failure(pool, a.id, auth::MAX_FAILURES, auth::LOCK_SECONDS).await?;
        return Ok(AuthOutcome::Fail(Status::WrongPassword, 0));
    }
    record_login_success(pool, a.id).await?;
    if !numeric && let Some(left) = admin::ban_left(a.banned_until) {
        return Ok(AuthOutcome::Fail(Status::Banned, left));
    }
    Ok(AuthOutcome::Ok(a))
}

/// Login completo: autentica a senha e carrega a conta inteira.
pub async fn login_account(pool: &PgPool, name: &[u8], password: &[u8]) -> Result<(Status, Option<Account>, u32)> {
    match authenticate_account(pool, name, password, false).await? {
        AuthOutcome::Fail(s, lock) => Ok((s, None, lock)),
        AuthOutcome::Ok(a) => {
            let acc = load_account_pool(pool, a.id).await?;
            Ok((Status::Ok, Some(acc), 0))
        }
    }
}

/// Cria a conta vazia. `None` se o nome já existe.
pub async fn create_account(
    tx: &mut Transaction<'_, Postgres>,
    name: &[u8],
    password_hash: &str,
    numeric_hash: Option<&str>,
    discord_id: Option<&str>,
) -> Result<Option<i64>> {
    let id = sqlx::query_scalar!(
        "INSERT INTO accounts (name, name_key, password_hash, numeric_hash, discord_id)
         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (name_key) DO NOTHING RETURNING id",
        text(name),
        key(name),
        password_hash,
        numeric_hash,
        discord_id
    )
    .fetch_optional(&mut **tx)
    .await?;
    Ok(id)
}

/// Cria conta diretamente (usado pelo `DBSrv` em `ImportUser` / `_MSG_DBNewAccount`).
pub async fn create_account_direct(
    pool: &PgPool,
    name: &[u8],
    password: &[u8],
    bonus: bool,
    invite_code: Option<&str>,
    require_invite: bool,
) -> Result<Status> {
    if !valid_name(name) || !valid_secret(password) || legacy::first_key(name).is_err() {
        return Ok(Status::Invalid);
    }
    if require_invite && invite_code.is_none() {
        return Ok(Status::InviteRequired);
    }
    let hash = auth::hash_async(password.to_vec())
        .await
        .map_err(|e| StoreError::Invalid(e.to_string()))?;
    let mut tx = pool.begin().await?;
    let s = admin::create_account_in(&mut tx, name, &hash, bonus, invite_code).await?;
    if s == Status::Ok {
        tx.commit().await?;
    }
    Ok(s)
}

pub async fn record_login_failure(pool: &PgPool, id: i64, max_failures: i32, lock_secs: i64) -> Result<()> {
    sqlx::query!(
        "UPDATE accounts SET
           failed_logins = CASE WHEN failed_logins + 1 >= $2 THEN 0 ELSE failed_logins + 1 END,
           locked_until = CASE WHEN failed_logins + 1 >= $2 THEN now() + make_interval(secs => $3) ELSE locked_until END
         WHERE id = $1",
        id,
        max_failures,
        lock_secs as f64
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn record_login_success(pool: &PgPool, id: i64) -> Result<()> {
    sqlx::query!(
        "UPDATE accounts SET failed_logins = 0, locked_until = NULL, last_login_at = now() WHERE id = $1",
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_password(pool: &PgPool, id: i64, hash: &str) -> Result<()> {
    sqlx::query!(
        "UPDATE accounts SET password_hash = $2, updated_at = now() WHERE id = $1",
        id,
        hash
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_password_by_name(pool: &PgPool, name: &[u8], password: &[u8]) -> Result<Status> {
    if !valid_secret(password) {
        return Ok(Status::Invalid);
    }
    let Some(id) = account_id(pool, name).await? else {
        return Ok(Status::NoAccount);
    };
    let hash = auth::hash_async(password.to_vec())
        .await
        .map_err(|e| StoreError::Invalid(e.to_string()))?;
    set_password(pool, id, &hash).await?;
    Ok(Status::Ok)
}

pub async fn set_numeric(pool: &PgPool, id: i64, hash: &str) -> Result<()> {
    sqlx::query!(
        "UPDATE accounts SET numeric_hash = $2, updated_at = now() WHERE id = $1",
        id,
        hash
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_numeric_by_name(pool: &PgPool, name: &[u8], numeric: &[u8]) -> Result<Status> {
    if numeric.is_empty() || numeric.len() > 6 || numeric.contains(&0) {
        return Ok(Status::Invalid);
    }
    let Some(id) = account_id(pool, name).await? else {
        return Ok(Status::NoAccount);
    };
    let hash = auth::hash_async(numeric.to_vec())
        .await
        .map_err(|e| StoreError::Invalid(e.to_string()))?;
    set_numeric(pool, id, &hash).await?;
    Ok(Status::Ok)
}

pub async fn account_id(pool: &PgPool, name: &[u8]) -> Result<Option<i64>> {
    Ok(
        sqlx::query_scalar!("SELECT id FROM accounts WHERE name_key = $1", key(name))
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn all_account_names(pool: &PgPool) -> Result<Vec<String>> {
    Ok(sqlx::query_scalar!("SELECT name FROM accounts ORDER BY name_key")
        .fetch_all(pool)
        .await?)
}

// ---------------------------------------------------------------- leitura da conta

fn item_from_row(index: i16, e: [i16; 6]) -> Item {
    Item::new(
        index,
        [
            ItemEffect {
                effect: e[0] as u8,
                value: e[1] as u8,
            },
            ItemEffect {
                effect: e[2] as u8,
                value: e[3] as u8,
            },
            ItemEffect {
                effect: e[4] as u8,
                value: e[5] as u8,
            },
        ],
    )
}

fn effects_array(item: &Item) -> [i16; 6] {
    [
        i16::from(item.effects[0].effect),
        i16::from(item.effects[0].value),
        i16::from(item.effects[1].effect),
        i16::from(item.effects[1].value),
        i16::from(item.effects[2].effect),
        i16::from(item.effects[2].value),
    ]
}

/// Carrega a conta inteira com itens ativos e seriais.
pub async fn load_account(conn: &mut sqlx::PgConnection, id: i64) -> Result<Account> {
    let a = sqlx::query!(
        "SELECT name, version, cargo_coin, donate, year, year_day, temp_key, empty_slots,
                numeric_hash IS NOT NULL AS \"numeric_set!\"
         FROM accounts WHERE id = $1",
        id
    )
    .fetch_one(&mut *conn)
    .await?;
    let chars = sqlx::query!(
        "SELECT id, slot, name, data FROM characters WHERE account_id = $1 ORDER BY slot",
        id
    )
    .fetch_all(&mut *conn)
    .await?;
    let items = sqlx::query!(
        "SELECT serial, character_id, container, slot AS \"slot!\", item_index, ef1, ev1, ef2, ev2, ef3, ev3
         FROM items WHERE account_id = $1 AND container <> 0 ORDER BY container, character_id, slot",
        id
    )
    .fetch_all(&mut *conn)
    .await?;

    let mut by_char: HashMap<i64, model::Character> = HashMap::new();
    let mut order = Vec::new();
    for c in chars {
        let data: CharData = serde_json::from_value(c.data)?;
        order.push(c.id);
        by_char.insert(
            c.id,
            model::Character {
                slot: c.slot as u32,
                name: legacy::string_to_cp1252(&c.name)?,
                mob: data.mob,
                equip: Vec::new(),
                carry: Vec::new(),
                affects: data.affects,
                short_skill: data.short_skill,
                extra: data.extra,
            },
        );
    }
    let mut cargo = Vec::new();
    for it in items {
        let stored = StoredItem {
            serial: it.serial as u64,
            slot: it.slot as u32,
            item: item_from_row(it.item_index, [it.ef1, it.ev1, it.ef2, it.ev2, it.ef3, it.ev3]),
        };
        match (it.container, it.character_id.and_then(|c| by_char.get_mut(&c))) {
            (1, Some(c)) => c.equip.push(stored),
            (2, Some(c)) => c.carry.push(stored),
            (3, _) => cargo.push(stored),
            _ => return Err(StoreError::Invalid(format!("item {} em lugar inválido", it.serial))),
        }
    }
    Ok(Account {
        name: legacy::string_to_cp1252(&a.name)?,
        version: a.version as u64,
        cargo_coin: a.cargo_coin,
        donate: a.donate,
        year: a.year,
        year_day: a.year_day,
        temp_key: a.temp_key,
        cargo,
        characters: order.into_iter().filter_map(|id| by_char.remove(&id)).collect(),
        empty_slots: serde_json::from_value(a.empty_slots)?,
        numeric_set: a.numeric_set,
    })
}

pub async fn load_account_pool(pool: &PgPool, id: i64) -> Result<Account> {
    let mut conn = pool.acquire().await?;
    load_account(&mut conn, id).await
}

pub async fn load_account_by_name(pool: &PgPool, name: &[u8]) -> Result<Option<Account>> {
    let Some(id) = account_id(pool, name).await? else {
        return Ok(None);
    };
    Ok(Some(load_account_pool(pool, id).await?))
}

// ---------------------------------------------------------------- gravação incremental

/// Como a gravação trata itens e personagens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SaveMode {
    /// Gravação do jogo: personagem que sumiu da conta é erro (apagar é com delete_character).
    Game,
    /// Importação de arquivo: todos os itens são novos (evento `import`).
    Import,
    /// Criação/exclusão de personagem ou recuperação: o conjunto de personagens pode mudar.
    Characters,
}

#[derive(Debug)]
pub enum SaveOutcome {
    Saved(SaveAccountReply),
    VersionConflict(u64),
    NameTaken,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
struct Loc {
    container: i16,
    char_slot: i16,
    slot: i16,
}

struct Placement<'a> {
    loc: Loc,
    serial: u64,
    item: &'a Item,
}

fn push_placements<'a>(
    out: &mut Vec<Placement<'a>>,
    container: i16,
    char_slot: i16,
    max: usize,
    items: &'a [StoredItem],
    what: &str,
) -> Result<()> {
    for it in items {
        if it.slot as usize >= max {
            return Err(StoreError::Invalid(format!(
                "{what}: vaga {} fora de 0..{max}",
                it.slot
            )));
        }
        out.push(Placement {
            loc: Loc {
                container,
                char_slot,
                slot: it.slot as i16,
            },
            serial: it.serial,
            item: &it.item,
        });
    }
    Ok(())
}

fn placements(acc: &Account) -> Result<Vec<Placement<'_>>> {
    let mut out = Vec::new();
    for c in &acc.characters {
        push_placements(&mut out, 1, c.slot as i16, legacy::MAX_EQUIP, &c.equip, "equip")?;
        push_placements(&mut out, 2, c.slot as i16, legacy::MAX_CARRY, &c.carry, "carry")?;
    }
    push_placements(&mut out, 3, -1, legacy::MAX_CARGO, &acc.cargo, "cargo")?;
    let mut seen = HashSet::new();
    for p in &out {
        if !seen.insert(p.loc) {
            return Err(StoreError::Invalid(format!("vaga repetida {:?}", p.loc)));
        }
    }
    Ok(out)
}

struct Event {
    serial: i64,
    kind: &'static str,
    from_account: Option<i64>,
    item_index: i16,
    detail: serde_json::Value,
}

struct ActiveItem {
    loc: Loc,
    item_bits: u64,
    item_index: i16,
}

struct MoveRow<'a> {
    p: &'a Placement<'a>,
    serial: i64,
    loc_changed: bool,
    set_contested: bool,
    contested_from: Option<i64>,
}

/// Grava a conta com retry automático em caso de deadlock PostgreSQL (`40P01`).
pub async fn save_account_with_retry(
    pool: &PgPool,
    name: &[u8],
    acc: &Account,
    destroyed: &[u64],
    reason: &str,
    logout: bool,
    mode: SaveMode,
) -> Result<Option<SaveOutcome>> {
    let Some(id) = account_id(pool, name).await? else {
        return Ok(None);
    };
    for attempt in 0..=MAX_DEADLOCK_RETRIES {
        let mut tx = pool.begin().await?;
        match save_account(&mut tx, id, acc, destroyed, reason, logout, mode).await {
            Ok(out) => {
                if matches!(out, SaveOutcome::Saved(_)) {
                    tx.commit().await?;
                }
                if let SaveOutcome::Saved(ref rep) = out {
                    Metrics::add(&METRICS.dupe_suspects, rep.dupe_suspects.len() as u64);
                } else if matches!(out, SaveOutcome::VersionConflict(_)) {
                    Metrics::inc(&METRICS.version_conflicts);
                }
                return Ok(Some(out));
            }
            Err(e) if is_deadlock(&e) && attempt < MAX_DEADLOCK_RETRIES => {
                drop(tx);
                Metrics::inc(&METRICS.deadlock_retries);
                let backoff_ms = 10u64 << attempt;
                tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
            }
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

/// Grava a conta `id` dentro de uma transação já aberta.
///
/// Diferente da versão v1, aplica diff incremental em `characters` e `items` (evitando dead
/// tuples e amplificação de WAL quando nada mudou) e constrói o snapshot de `account_versions`
/// diretamente em memória sem re-ler a conta do banco.
pub async fn save_account(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    acc: &Account,
    destroyed: &[u64],
    reason: &str,
    logout: bool,
    mode: SaveMode,
) -> Result<SaveOutcome> {
    let acct_row = sqlx::query!(
        "SELECT name, version, numeric_hash IS NOT NULL AS \"numeric_set!\"
         FROM accounts WHERE id = $1 FOR UPDATE",
        id
    )
    .fetch_one(&mut **tx)
    .await?;
    if mode != SaveMode::Import && acc.version as i64 != acct_row.version {
        return Ok(SaveOutcome::VersionConflict(acct_row.version as u64));
    }

    // Validação dos personagens.
    let mut slots = HashSet::new();
    for c in &acc.characters {
        if c.slot as usize >= legacy::MOB_PER_ACCOUNT || !slots.insert(c.slot) {
            return Err(StoreError::Invalid(format!(
                "vaga de personagem {} inválida ou repetida",
                c.slot
            )));
        }
        if !valid_name(&c.name) {
            return Err(StoreError::Invalid("nome de personagem inválido".into()));
        }
    }

    let existing = sqlx::query!(
        "SELECT id, slot, name, class, class_master, level, exp, coin, guild, guild_level, pos_x, pos_y, data
         FROM characters WHERE account_id = $1",
        id
    )
    .fetch_all(&mut **tx)
    .await?;

    let mut existing_by_slot = HashMap::with_capacity(existing.len());
    for e in existing {
        if !slots.contains(&(e.slot as u32)) {
            if mode == SaveMode::Game {
                return Err(StoreError::Invalid(format!(
                    "o personagem da vaga {} sumiu da conta",
                    e.slot
                )));
            }
            sqlx::query!("DELETE FROM characters WHERE id = $1", e.id)
                .execute(&mut **tx)
                .await?;
        } else {
            existing_by_slot.insert(e.slot, e);
        }
    }

    let mut char_ids: HashMap<i16, i64> = HashMap::new();
    for c in &acc.characters {
        let slot_i16 = c.slot as i16;
        let name_str = text(&c.name);
        let name_k = key(&c.name);
        let class = i16::from(c.mob.class);
        let class_master = c.extra.class_master;
        let level = i32::from(c.mob.base_score.level);
        let exp = c.mob.exp;
        let coin = c.mob.coin;
        let guild = i32::from(c.mob.guild);
        let guild_level = i16::from(c.mob.guild_level);
        let x = i32::from(c.mob.home_town_x);
        let y = i32::from(c.mob.home_town_y);
        let data_struct = CharData {
            mob: c.mob.clone(),
            extra: c.extra.clone(),
            affects: c.affects.clone(),
            short_skill: c.short_skill.clone(),
        };
        let data = serde_json::to_value(&data_struct)?;

        if let Some(prev) = existing_by_slot.get(&slot_i16) {
            let same_cols = prev.name == name_str
                && prev.class == class
                && prev.class_master == class_master
                && prev.level == level
                && prev.exp == exp
                && prev.coin == coin
                && prev.guild == guild
                && prev.guild_level == guild_level
                && prev.pos_x == x
                && prev.pos_y == y;
            if same_cols && prev.data == data {
                char_ids.insert(slot_i16, prev.id);
                continue;
            }
        }

        let row = sqlx::query_scalar!(
            "INSERT INTO characters (account_id, slot, name, name_key, class, class_master, level, exp, coin,
                                     guild, guild_level, pos_x, pos_y, data)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
             ON CONFLICT (account_id, slot) DO UPDATE SET
               name = EXCLUDED.name, name_key = EXCLUDED.name_key, class = EXCLUDED.class,
               class_master = EXCLUDED.class_master, level = EXCLUDED.level, exp = EXCLUDED.exp,
               coin = EXCLUDED.coin, guild = EXCLUDED.guild, guild_level = EXCLUDED.guild_level,
               pos_x = EXCLUDED.pos_x, pos_y = EXCLUDED.pos_y, data = EXCLUDED.data, updated_at = now()
             RETURNING id",
            id,
            slot_i16,
            name_str,
            name_k,
            class,
            class_master,
            level,
            exp,
            coin,
            guild,
            guild_level,
            x,
            y,
            data
        )
        .fetch_one(&mut **tx)
        .await;
        match row {
            Ok(cid) => {
                char_ids.insert(slot_i16, cid);
            }
            Err(sqlx::Error::Database(e)) if e.constraint() == Some("characters_name_key_key") => {
                return Ok(SaveOutcome::NameTaken);
            }
            Err(e) => return Err(e.into()),
        }
    }

    let (assigned, dupes) = place_items(tx, id, acc, destroyed, reason, mode, &char_ids).await?;

    let empty_slots = serde_json::to_value(&acc.empty_slots)?;
    let version = sqlx::query_scalar!(
        "UPDATE accounts SET cargo_coin = $2, donate = $3, year = $4, year_day = $5, temp_key = $6,
                empty_slots = $7, version = version + 1, updated_at = now(),
                last_logout_at = CASE WHEN $8 THEN now() ELSE last_logout_at END
         WHERE id = $1 RETURNING version",
        id,
        acc.cargo_coin,
        acc.donate,
        acc.year,
        acc.year_day,
        &acc.temp_key,
        empty_slots,
        logout
    )
    .fetch_one(&mut **tx)
    .await?;

    // Monta o snapshot de account_versions diretamente em memória (zero re-leitura do banco).
    let mut snapshot = acc.clone();
    snapshot.name = legacy::string_to_cp1252(&acct_row.name)?;
    snapshot.apply_saved_state(version as u64, acct_row.numeric_set, &assigned);
    snapshot.characters.sort_by_key(|c| c.slot);
    for c in &mut snapshot.characters {
        c.equip.sort_by_key(|i| i.slot);
        c.carry.sort_by_key(|i| i.slot);
    }
    snapshot.cargo.sort_by_key(|i| i.slot);

    sqlx::query!(
        "INSERT INTO account_versions (account_id, version, snapshot) VALUES ($1, $2, $3)",
        id,
        version,
        serde_json::to_value(&snapshot)?
    )
    .execute(&mut **tx)
    .await?;
    sqlx::query!(
        "DELETE FROM account_versions WHERE account_id = $1 AND version <= $2",
        id,
        version - KEEP_VERSIONS
    )
    .execute(&mut **tx)
    .await?;

    Ok(SaveOutcome::Saved(SaveAccountReply {
        status: Status::Ok,
        version: version as u64,
        assigned,
        dupe_suspects: dupes,
    }))
}

/// Diff incremental de itens:
/// - lê apenas itens ativos da conta (`container <> 0`);
/// - busca seriais estrangeiros/órfãos requisitados com `ORDER BY serial FOR UPDATE`;
/// - estaciona (`container = 0`) apenas os itens removidos ou que mudaram de vaga;
/// - atualiza apenas os itens cuja vaga ou atributos efetivamente mudaram;
/// - atualiza `contested_from` atomicamente no mesmo `UPDATE`.
async fn place_items(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    acc: &Account,
    destroyed: &[u64],
    reason: &str,
    mode: SaveMode,
    char_ids: &HashMap<i16, i64>,
) -> Result<(Vec<AssignedSerial>, Vec<u64>)> {
    let wanted = placements(acc)?;
    let mut events: Vec<Event> = Vec::new();

    // 1. Apenas itens ativos desta conta (ignora órfãos históricos container = 0).
    let before = sqlx::query!(
        "SELECT i.serial, i.container, i.slot, i.item_index, i.ef1, i.ev1, i.ef2, i.ev2, i.ef3, i.ev3,
                c.slot AS \"char_slot?\"
         FROM items i LEFT JOIN characters c ON c.id = i.character_id
         WHERE i.account_id = $1 AND i.container <> 0",
        id
    )
    .fetch_all(&mut **tx)
    .await?;

    let mut own_active: HashMap<i64, ActiveItem> = before
        .into_iter()
        .map(|r| {
            let item = item_from_row(r.item_index, [r.ef1, r.ev1, r.ef2, r.ev2, r.ef3, r.ev3]);
            let loc = Loc {
                container: r.container,
                char_slot: if r.container == 3 {
                    -1
                } else {
                    r.char_slot.unwrap_or(-1)
                },
                slot: r.slot.unwrap_or(0),
            };
            (
                r.serial,
                ActiveItem {
                    loc,
                    item_bits: item.to_bits(),
                    item_index: r.item_index,
                },
            )
        })
        .collect();

    // 2. Itens destruídos explicitamente.
    if !destroyed.is_empty() {
        let destroyed_ids: Vec<i64> = destroyed.iter().map(|&s| s as i64).collect();
        let deleted = sqlx::query!(
            "DELETE FROM items WHERE account_id = $1 AND serial = ANY($2) RETURNING serial, item_index",
            id,
            &destroyed_ids
        )
        .fetch_all(&mut **tx)
        .await?;
        for r in deleted {
            own_active.remove(&r.serial);
            events.push(Event {
                serial: r.serial,
                kind: "destroy",
                from_account: None,
                item_index: r.item_index,
                detail: serde_json::json!({ "reason": reason }),
            });
        }
    }

    // 3. Seriais pedidos que não estão entre os ativos desta conta (estrangeiros ou órfãos próprios).
    let mut lookup: Vec<i64> = wanted
        .iter()
        .map(|p| p.serial as i64)
        .filter(|s| *s != 0 && mode != SaveMode::Import && !own_active.contains_key(s))
        .collect();
    lookup.sort_unstable();
    lookup.dedup();

    let others: HashMap<i64, (i64, i16, Option<i64>, i16)> = if lookup.is_empty() {
        HashMap::new()
    } else {
        sqlx::query!(
            "SELECT serial, account_id, container, contested_from, item_index
             FROM items WHERE serial = ANY($1) ORDER BY serial FOR UPDATE",
            &lookup
        )
        .fetch_all(&mut **tx)
        .await?
        .into_iter()
        .map(|r| (r.serial, (r.account_id, r.container, r.contested_from, r.item_index)))
        .collect()
    };

    let mut used: HashSet<i64> = HashSet::new();
    let mut moves: Vec<MoveRow<'_>> = Vec::new();
    let mut inserts: Vec<(&Placement<'_>, Option<(i64, &'static str)>)> = Vec::new();

    for p in &wanted {
        let s = p.serial as i64;
        if s == 0 || mode == SaveMode::Import {
            inserts.push((p, None));
        } else if used.contains(&s) {
            inserts.push((p, Some((s, "repetido na gravação"))));
        } else if let Some(prev) = own_active.get(&s) {
            used.insert(s);
            let loc_changed = prev.loc != p.loc;
            let bits_changed = prev.item_bits != p.item.to_bits();
            if loc_changed {
                events.push(Event {
                    serial: s,
                    kind: "move",
                    from_account: None,
                    item_index: prev.item_index,
                    detail: serde_json::json!({
                        "from": [prev.loc.container, prev.loc.char_slot, prev.loc.slot],
                        "to": [p.loc.container, p.loc.char_slot, p.loc.slot]
                    }),
                });
            }
            if loc_changed || bits_changed {
                moves.push(MoveRow {
                    p,
                    serial: s,
                    loc_changed,
                    set_contested: false,
                    contested_from: None,
                });
            }
        } else if let Some(&(owner, container, contested, old_idx)) = others.get(&s) {
            if owner == id && container == 0 {
                // Item órfão da própria conta retornando para uma vaga ativa.
                used.insert(s);
                events.push(Event {
                    serial: s,
                    kind: "move",
                    from_account: None,
                    item_index: old_idx,
                    detail: serde_json::json!({
                        "from": null,
                        "to": [p.loc.container, p.loc.char_slot, p.loc.slot]
                    }),
                });
                moves.push(MoveRow {
                    p,
                    serial: s,
                    loc_changed: true,
                    set_contested: true,
                    contested_from: None,
                });
            } else if container == 0 {
                used.insert(s);
                events.push(Event {
                    serial: s,
                    kind: "transfer",
                    from_account: Some(owner),
                    item_index: p.item.index,
                    detail: serde_json::json!({ "reason": reason }),
                });
                moves.push(MoveRow {
                    p,
                    serial: s,
                    loc_changed: true,
                    set_contested: true,
                    contested_from: None,
                });
            } else if contested.is_none() {
                used.insert(s);
                events.push(Event {
                    serial: s,
                    kind: "contest",
                    from_account: Some(owner),
                    item_index: p.item.index,
                    detail: serde_json::json!({ "reason": reason }),
                });
                moves.push(MoveRow {
                    p,
                    serial: s,
                    loc_changed: true,
                    set_contested: true,
                    contested_from: Some(owner),
                });
            } else if contested == Some(id) {
                inserts.push((p, Some((s, "a conta grava de novo um item que passou para outra"))));
            } else {
                inserts.push((p, Some((s, "item já disputado por outra conta"))));
            }
        } else {
            inserts.push((p, Some((s, "serial inexistente"))));
        }
    }

    // 4. Estacionar SOMENTE itens removidos + itens ativos desta conta que mudaram de vaga.
    let mut to_park: Vec<i64> = Vec::new();
    for (&s, prev) in &own_active {
        if !used.contains(&s) {
            to_park.push(s);
            events.push(Event {
                serial: s,
                kind: "remove",
                from_account: None,
                item_index: prev.item_index,
                detail: serde_json::json!({ "reason": reason }),
            });
        }
    }
    for m in &moves {
        if m.loc_changed && own_active.contains_key(&m.serial) {
            to_park.push(m.serial);
        }
    }
    if !to_park.is_empty() {
        sqlx::query!(
            "UPDATE items SET container = 0, slot = NULL, character_id = NULL, updated_at = now()
             WHERE serial = ANY($1)",
            &to_park
        )
        .execute(&mut **tx)
        .await?;
    }

    // 5. Aplicar apenas os itens alterados/movidos/transferidos (com contested_from atômico).
    if !moves.is_empty() {
        let mut serial = Vec::with_capacity(moves.len());
        let mut character = Vec::with_capacity(moves.len());
        let mut container = Vec::with_capacity(moves.len());
        let mut slot = Vec::with_capacity(moves.len());
        let mut index = Vec::with_capacity(moves.len());
        let mut ef: [Vec<i16>; 6] = Default::default();
        let mut set_contested = Vec::with_capacity(moves.len());
        let mut contested_from = Vec::with_capacity(moves.len());

        for m in &moves {
            serial.push(m.serial);
            character.push(if m.p.loc.container == 3 {
                None
            } else {
                char_ids.get(&m.p.loc.char_slot).copied()
            });
            container.push(m.p.loc.container);
            slot.push(m.p.loc.slot);
            index.push(m.p.item.index);
            for (i, v) in effects_array(m.p.item).into_iter().enumerate() {
                ef[i].push(v);
            }
            set_contested.push(m.set_contested);
            contested_from.push(m.contested_from);
        }
        sqlx::query!(
            "UPDATE items SET
                    account_id = $1,
                    character_id = u.character_id,
                    container = u.container,
                    slot = u.slot,
                    item_index = u.item_index,
                    ef1 = u.ef1, ev1 = u.ev1, ef2 = u.ef2, ev2 = u.ev2, ef3 = u.ef3, ev3 = u.ev3,
                    contested_from = CASE WHEN u.set_contested THEN u.contested_from ELSE items.contested_from END,
                    updated_at = now()
             FROM UNNEST($2::bigint[], $3::bigint[], $4::smallint[], $5::smallint[], $6::smallint[],
                         $7::smallint[], $8::smallint[], $9::smallint[], $10::smallint[], $11::smallint[],
                         $12::smallint[], $13::bool[], $14::bigint[])
                  AS u(serial, character_id, container, slot, item_index,
                       ef1, ev1, ef2, ev2, ef3, ev3, set_contested, contested_from)
             WHERE items.serial = u.serial",
            id,
            &serial,
            &character as &[Option<i64>],
            &container,
            &slot,
            &index,
            &ef[0],
            &ef[1],
            &ef[2],
            &ef[3],
            &ef[4],
            &ef[5],
            &set_contested,
            &contested_from as &[Option<i64>]
        )
        .execute(&mut **tx)
        .await?;
    }

    // 6. Esta conta gravou sem itens que havia perdido numa disputa: confirma a perda (usa índice parcial).
    let kept: Vec<i64> = wanted.iter().map(|p| p.serial as i64).filter(|s| *s != 0).collect();
    sqlx::query!(
        "UPDATE items SET contested_from = NULL WHERE contested_from = $1 AND NOT (serial = ANY($2))",
        id,
        &kept
    )
    .execute(&mut **tx)
    .await?;

    // 7. Itens novos / suspeitos de duplicação.
    let mut assigned = Vec::new();
    let mut dupes = Vec::new();
    if !inserts.is_empty() {
        let mut character = Vec::with_capacity(inserts.len());
        let mut container = Vec::with_capacity(inserts.len());
        let mut slot = Vec::with_capacity(inserts.len());
        let mut index = Vec::with_capacity(inserts.len());
        let mut ef: [Vec<i16>; 6] = Default::default();
        for (p, _) in &inserts {
            character.push(if p.loc.container == 3 {
                None
            } else {
                char_ids.get(&p.loc.char_slot).copied()
            });
            container.push(p.loc.container);
            slot.push(p.loc.slot);
            index.push(p.item.index);
            for (i, v) in effects_array(p.item).into_iter().enumerate() {
                ef[i].push(v);
            }
        }
        let rows = sqlx::query!(
            "INSERT INTO items (account_id, character_id, container, slot, item_index, ef1, ev1, ef2, ev2, ef3, ev3)
             SELECT $1, * FROM UNNEST($2::bigint[], $3::smallint[], $4::smallint[], $5::smallint[], $6::smallint[],
                                      $7::smallint[], $8::smallint[], $9::smallint[], $10::smallint[], $11::smallint[])
             RETURNING serial, character_id, container, slot AS \"slot!\"",
            id,
            &character as &[Option<i64>],
            &container,
            &slot,
            &index,
            &ef[0],
            &ef[1],
            &ef[2],
            &ef[3],
            &ef[4],
            &ef[5]
        )
        .fetch_all(&mut **tx)
        .await?;
        let char_slot: HashMap<i64, i16> = char_ids.iter().map(|(s, c)| (*c, *s)).collect();
        let by_loc: HashMap<Loc, i64> = rows
            .iter()
            .map(|r| {
                let cs = if r.container == 3 {
                    -1
                } else {
                    r.character_id.and_then(|c| char_slot.get(&c).copied()).unwrap_or(-1)
                };
                (
                    Loc {
                        container: r.container,
                        char_slot: cs,
                        slot: r.slot,
                    },
                    r.serial,
                )
            })
            .collect();
        for (p, why) in &inserts {
            let serial = by_loc[&p.loc];
            assigned.push(AssignedSerial {
                container: Container::from_i16(p.loc.container),
                character_slot: p.loc.char_slot.max(0) as u32,
                slot: p.loc.slot as u32,
                serial: serial as u64,
            });
            match why {
                None => events.push(Event {
                    serial,
                    kind: if mode == SaveMode::Import { "import" } else { "create" },
                    from_account: None,
                    item_index: p.item.index,
                    detail: serde_json::json!({ "reason": reason }),
                }),
                Some((original, what)) => {
                    dupes.push(serial as u64);
                    let other = others.get(original).map(|o| o.0);
                    events.push(Event {
                        serial,
                        kind: "dupe_suspect",
                        from_account: other,
                        item_index: p.item.index,
                        detail: serde_json::json!({
                            "original_serial": original.to_string(),
                            "why": what,
                            "reason": reason
                        }),
                    });
                }
            }
        }
    }

    // 8. Eventos de auditoria.
    if !events.is_empty() {
        let serial: Vec<i64> = events.iter().map(|e| e.serial).collect();
        let kind: Vec<String> = events.iter().map(|e| e.kind.to_string()).collect();
        let from: Vec<Option<i64>> = events.iter().map(|e| e.from_account).collect();
        let index: Vec<i16> = events.iter().map(|e| e.item_index).collect();
        let detail: Vec<serde_json::Value> = events.into_iter().map(|e| e.detail).collect();
        sqlx::query!(
            "INSERT INTO item_events (serial, kind, account_id, from_account_id, item_index, detail)
             SELECT u.serial, u.kind, $1, u.from_account, u.item_index, u.detail
             FROM UNNEST($2::bigint[], $3::text[], $4::bigint[], $5::smallint[], $6::jsonb[])
                  AS u(serial, kind, from_account, item_index, detail)",
            id,
            &serial,
            &kind,
            &from as &[Option<i64>],
            &index,
            &detail
        )
        .execute(&mut **tx)
        .await?;
    }

    Ok((assigned, dupes))
}

// ---------------------------------------------------------------- personagens

pub async fn find_character(pool: &PgPool, name: &[u8]) -> Result<Option<(String, i16)>> {
    let r = sqlx::query!(
        "SELECT a.name, c.slot FROM characters c JOIN accounts a ON a.id = c.account_id WHERE c.name_key = $1",
        key(name)
    )
    .fetch_optional(pool)
    .await?;
    Ok(r.map(|r| (r.name, r.slot)))
}

/// Apaga os itens do personagem (evento `delete_character`) antes de remover o personagem.
pub async fn destroy_character_items(tx: &mut Transaction<'_, Postgres>, id: i64, slot: u32) -> Result<()> {
    sqlx::query!(
        "WITH gone AS (
           DELETE FROM items i USING characters c
           WHERE c.account_id = $1 AND c.slot = $2 AND i.character_id = c.id
           RETURNING i.serial, i.item_index)
         INSERT INTO item_events (serial, kind, account_id, item_index)
         SELECT serial, 'delete_character', $1, item_index FROM gone",
        id,
        slot as i16
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Cria personagem numa vaga vazia com verificação de versão otimista.
pub async fn create_character(
    pool: &PgPool,
    account_name: &[u8],
    expected_version: u64,
    ch: model::Character,
) -> Result<SaveAccountReply> {
    let Some(id) = account_id(pool, account_name).await? else {
        return Ok(SaveAccountReply {
            status: Status::NoAccount,
            ..Default::default()
        });
    };
    let mut tx = pool.begin().await?;
    let current = sqlx::query_scalar!("SELECT version FROM accounts WHERE id = $1 FOR UPDATE", id)
        .fetch_one(&mut *tx)
        .await?;
    if current as u64 != expected_version {
        Metrics::inc(&METRICS.version_conflicts);
        return Ok(SaveAccountReply {
            status: Status::VersionConflict,
            version: current as u64,
            ..Default::default()
        });
    }
    let mut acc = load_account(&mut tx, id).await?;
    if ch.slot as usize >= legacy::MOB_PER_ACCOUNT {
        return Ok(SaveAccountReply {
            status: Status::Invalid,
            ..Default::default()
        });
    }
    if acc.characters.iter().any(|c| c.slot == ch.slot) {
        return Ok(SaveAccountReply {
            status: Status::SlotTaken,
            ..Default::default()
        });
    }
    acc.empty_slots.retain(|e| e.slot != ch.slot);
    acc.characters.push(ch);
    acc.characters.sort_by_key(|c| c.slot);
    let out = save_account(&mut tx, id, &acc, &[], "novo personagem", false, SaveMode::Characters).await?;
    match out {
        SaveOutcome::Saved(rep) => {
            tx.commit().await?;
            Metrics::add(&METRICS.dupe_suspects, rep.dupe_suspects.len() as u64);
            Ok(rep)
        }
        SaveOutcome::VersionConflict(v) => {
            Metrics::inc(&METRICS.version_conflicts);
            Ok(SaveAccountReply {
                status: Status::VersionConflict,
                version: v,
                ..Default::default()
            })
        }
        SaveOutcome::NameTaken => Ok(SaveAccountReply {
            status: Status::NameTaken,
            ..Default::default()
        }),
    }
}

/// Remove personagem e seus itens atomicamente, retornando a nova versão da conta.
pub async fn delete_character(
    pool: &PgPool,
    account_name: &[u8],
    expected_version: u64,
    slot: u32,
    residue: Option<model::EmptySlot>,
) -> Result<SaveAccountReply> {
    let Some(id) = account_id(pool, account_name).await? else {
        return Ok(SaveAccountReply {
            status: Status::NoAccount,
            ..Default::default()
        });
    };
    let mut tx = pool.begin().await?;
    let current = sqlx::query_scalar!("SELECT version FROM accounts WHERE id = $1 FOR UPDATE", id)
        .fetch_one(&mut *tx)
        .await?;
    if current as u64 != expected_version {
        Metrics::inc(&METRICS.version_conflicts);
        return Ok(SaveAccountReply {
            status: Status::VersionConflict,
            version: current as u64,
            ..Default::default()
        });
    }
    let mut acc = load_account(&mut tx, id).await?;
    if !acc.characters.iter().any(|c| c.slot == slot) {
        return Ok(SaveAccountReply {
            status: Status::SlotEmpty,
            ..Default::default()
        });
    }
    destroy_character_items(&mut tx, id, slot).await?;
    acc.characters.retain(|c| c.slot != slot);
    if let Some(mut res) = residue {
        res.slot = slot;
        if !(res.mob.is_empty() && res.short_skill.is_empty() && res.affects.is_empty() && res.extra.is_empty()) {
            acc.empty_slots.retain(|e| e.slot != slot);
            acc.empty_slots.push(res);
        }
    }
    let out = save_account(
        &mut tx,
        id,
        &acc,
        &[],
        "personagem apagado",
        false,
        SaveMode::Characters,
    )
    .await?;
    match out {
        SaveOutcome::Saved(rep) => {
            tx.commit().await?;
            Ok(rep)
        }
        SaveOutcome::VersionConflict(v) => Ok(SaveAccountReply {
            status: Status::VersionConflict,
            version: v,
            ..Default::default()
        }),
        SaveOutcome::NameTaken => Ok(SaveAccountReply {
            status: Status::NameTaken,
            ..Default::default()
        }),
    }
}

// ---------------------------------------------------------------- estado de mundo (guildas, config, ranking)

/// Carrega todas as guildas persistidas na tabela `guilds`.
pub async fn load_guilds(pool: &PgPool) -> Result<Vec<GuildRecord>> {
    let rows = sqlx::query!(
        "SELECT guild_id, fame, clan, citizen, sub1, sub2, sub3, ally_guild, war_guild
         FROM guilds ORDER BY guild_id"
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| GuildRecord {
            guild_id: r.guild_id as u16,
            info: GuildInfo {
                fame: r.fame,
                clan: r.clan as i8,
                citizen: r.citizen as i8,
                sub1: r.sub1 as i8,
                sub2: r.sub2 as i8,
                sub3: r.sub3 as i8,
            },
            ally_guild: r.ally_guild as u16,
            war_guild: r.war_guild as u16,
        })
        .collect())
}

/// Persiste metadados de uma guilda (`MSG_GuildInfo`) em write-through.
pub async fn upsert_guild_info(pool: &PgPool, guild_id: u16, info: GuildInfo) -> Result<()> {
    sqlx::query!(
        "INSERT INTO guilds (guild_id, fame, clan, citizen, sub1, sub2, sub3, updated_at)
         VALUES ($1, $2, $3, $4, $5, $6, $7, now())
         ON CONFLICT (guild_id) DO UPDATE SET
           fame = EXCLUDED.fame, clan = EXCLUDED.clan, citizen = EXCLUDED.citizen,
           sub1 = EXCLUDED.sub1, sub2 = EXCLUDED.sub2, sub3 = EXCLUDED.sub3, updated_at = now()",
        i32::from(guild_id),
        info.fame,
        i16::from(info.clan),
        i16::from(info.citizen),
        i16::from(info.sub1),
        i16::from(info.sub2),
        i16::from(info.sub3),
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Persiste aliança de uma guilda (`MSG_GuildAlly`).
pub async fn set_guild_ally(pool: &PgPool, guild_id: u16, ally_guild: u16) -> Result<()> {
    sqlx::query!(
        "INSERT INTO guilds (guild_id, ally_guild, updated_at) VALUES ($1, $2, now())
         ON CONFLICT (guild_id) DO UPDATE SET ally_guild = EXCLUDED.ally_guild, updated_at = now()",
        i32::from(guild_id),
        i32::from(ally_guild),
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Persiste guerra de uma guilda (`MSG_War`).
pub async fn set_guild_war(pool: &PgPool, guild_id: u16, war_guild: u16) -> Result<()> {
    sqlx::query!(
        "INSERT INTO guilds (guild_id, war_guild, updated_at) VALUES ($1, $2, now())
         ON CONFLICT (guild_id) DO UPDATE SET war_guild = EXCLUDED.war_guild, updated_at = now()",
        i32::from(guild_id),
        i32::from(war_guild),
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Carrega a configuração global (`Sapphire`, `LastCapsule`) de um grupo de servidor.
pub async fn load_world_config(pool: &PgPool, server_index: i16) -> Result<Option<DbConfig>> {
    let row = sqlx::query!(
        "SELECT sapphire, last_capsule FROM world_config WHERE server_index = $1",
        server_index
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| DbConfig {
        sapphire: r.sapphire,
        last_capsule: r.last_capsule as u16,
    }))
}

/// Persiste `Sapphire` e `LastCapsule` em write-through.
pub async fn save_world_config(pool: &PgPool, server_index: i16, cfg: DbConfig) -> Result<()> {
    sqlx::query!(
        "INSERT INTO world_config (server_index, sapphire, last_capsule, updated_at)
         VALUES ($1, $2, $3, now())
         ON CONFLICT (server_index) DO UPDATE SET
           sapphire = EXCLUDED.sapphire, last_capsule = EXCLUDED.last_capsule, updated_at = now()",
        server_index,
        cfg.sapphire,
        i32::from(cfg.last_capsule),
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Carrega os top `limit` personagens para popular o `GrindRanking` no boot do `DBSrv`.
pub async fn load_top_ranking(pool: &PgPool, limit: i64) -> Result<Vec<RankingSeedRow>> {
    let rows = sqlx::query!(
        "SELECT name, exp, class_master, level, class
         FROM characters
         ORDER BY class_master DESC, level DESC, exp DESC
         LIMIT $1",
        limit
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| RankingSeedRow {
            name: r.name,
            exp: r.exp,
            class_master: r.class_master,
            level: r.level,
            class: r.class,
        })
        .collect())
}

// ---------------------------------------------------------------- manutenção e recuperação

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PruneReport {
    pub deleted_orphans: u64,
    pub deleted_registrations: u64,
}

/// Expurga itens órfãos (`container = 0`) mais antigos que `orphan_ttl_days` (sem tocar
/// `item_events`) e links de registro expirados não utilizados.
pub async fn prune_maintenance(pool: &PgPool, orphan_ttl_days: i64) -> Result<PruneReport> {
    let days = orphan_ttl_days.max(0) as i32;
    let deleted_orphans = sqlx::query!(
        "DELETE FROM items
         WHERE container = 0 AND updated_at < now() - make_interval(days => $1)",
        days
    )
    .execute(pool)
    .await?
    .rows_affected();
    let deleted_registrations = sqlx::query!("DELETE FROM registrations WHERE used_at IS NULL AND expires_at < now()")
        .execute(pool)
        .await?
        .rows_affected();
    let _ = sqlx::query!("DELETE FROM web_sessions WHERE expires_at < now()")
        .execute(pool)
        .await?;
    if deleted_orphans > 0 {
        Metrics::add(&METRICS.pruned_orphans, deleted_orphans);
    }
    Ok(PruneReport {
        deleted_orphans,
        deleted_registrations,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoverOutcome {
    NoAccount,
    Online,
    VersionMismatch {
        current: u64,
        expected: u64,
    },
    NameTaken,
    WouldApply {
        current_version: u64,
        characters: usize,
        items: usize,
    },
    Applied {
        new_version: u64,
        assigned: usize,
        dupe_suspects: usize,
    },
}

/// Reconcilia um arquivo `w2db_pending/<CONTA>.json` contra uma conta existente no banco,
/// preservando `password_hash`, `numeric_hash`, `discord_id`, `banned_until` e trilha de seriais.
pub async fn recover_pending_account(
    pool: &PgPool,
    pending: &PendingAccountFile,
    dry_run: bool,
    force_version: bool,
) -> Result<RecoverOutcome> {
    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        "SELECT id, version, online_since FROM accounts WHERE name_key = $1 FOR UPDATE",
        key(&pending.account.name)
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(RecoverOutcome::NoAccount);
    };
    if row.online_since.is_some() {
        return Ok(RecoverOutcome::Online);
    }
    let current = row.version as u64;
    if !force_version && current != pending.base_version {
        return Ok(RecoverOutcome::VersionMismatch {
            current,
            expected: pending.base_version,
        });
    }
    let item_count = pending.account.cargo.len()
        + pending
            .account
            .characters
            .iter()
            .map(|c| c.equip.len() + c.carry.len())
            .sum::<usize>();
    if dry_run {
        return Ok(RecoverOutcome::WouldApply {
            current_version: current,
            characters: pending.account.characters.len(),
            items: item_count,
        });
    }

    let mut acc = pending.account.clone();
    acc.version = current;
    match save_account(
        &mut tx,
        row.id,
        &acc,
        &[],
        "recover-pending",
        pending.logout,
        SaveMode::Characters,
    )
    .await?
    {
        SaveOutcome::Saved(rep) => {
            tx.commit().await?;
            Ok(RecoverOutcome::Applied {
                new_version: rep.version,
                assigned: rep.assigned.len(),
                dupe_suspects: rep.dupe_suspects.len(),
            })
        }
        SaveOutcome::NameTaken => Ok(RecoverOutcome::NameTaken),
        SaveOutcome::VersionConflict(v) => Ok(RecoverOutcome::VersionMismatch {
            current: v,
            expected: current,
        }),
    }
}

// ---------------------------------------------------------------- comunidade

pub async fn create_invite(pool: &PgPool, code: &str, discord_id: &str) -> Result<()> {
    sqlx::query!(
        "INSERT INTO invites (code, discord_id) VALUES ($1, $2)",
        code,
        discord_id
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Marca o convite como usado. Rejeita convites já usados ou revogados atomicamente.
pub async fn take_invite(tx: &mut Transaction<'_, Postgres>, code: &str) -> Result<Option<String>> {
    Ok(sqlx::query_scalar!(
        "UPDATE invites SET used_at = now()
         WHERE code = $1 AND used_at IS NULL AND revoked_at IS NULL
         RETURNING discord_id",
        code
    )
    .fetch_optional(&mut **tx)
    .await?)
}

pub async fn bind_invite(tx: &mut Transaction<'_, Postgres>, code: &str, account: i64) -> Result<()> {
    sqlx::query!("UPDATE invites SET account_id = $2 WHERE code = $1", code, account)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Relatos de bug por personagem na última hora.
pub const BUG_LIMIT_PER_HOUR: i64 = 5;

/// Grava o relato do `/bug`. `None` se o personagem atingiu [`BUG_LIMIT_PER_HOUR`] na última hora.
pub async fn report_bug(pool: &PgPool, r: &ReportBugInput) -> Result<Option<i64>> {
    if r.text.iter().all(|c| c.is_ascii_whitespace()) || r.text.len() > 2000 || !valid_name(&r.character_name) {
        return Err(StoreError::Invalid("relato /bug inválido".into()));
    }
    let account = account_id(pool, &r.account_name).await?;
    let name = text(&r.character_name);
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('bug_reports'), hashtext($1))")
        .bind(&name)
        .execute(&mut *tx)
        .await?;
    let recent = sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM bug_reports
           WHERE character_name = $1 AND created_at > now() - interval '1 hour'"#,
        name
    )
    .fetch_one(&mut *tx)
    .await?;
    if recent >= BUG_LIMIT_PER_HOUR {
        Metrics::inc(&METRICS.bug_reports_limited);
        return Ok(None);
    }
    let id = sqlx::query_scalar!(
        "INSERT INTO bug_reports (account_id, character_name, server, pos_x, pos_y, text)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        account,
        name,
        r.server,
        r.pos_x,
        r.pos_y,
        cp1252_to_string(&r.text)
    )
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Metrics::inc(&METRICS.bug_reports);
    Ok(Some(id))
}

/// Um relato de bug na fila do Discord.
#[derive(Debug, Clone)]
pub struct BugPost {
    pub id: i64,
    pub account: Option<String>,
    pub character: String,
    pub server: i32,
    pub x: i32,
    pub y: i32,
    pub text: String,
}

/// Tentativas de postar um relato antes de desistir dele (fica no banco, fora da fila).
pub const BUG_POST_ATTEMPTS: i32 = 10;

/// Os relatos ainda não postados, do mais antigo.
pub async fn pending_bug_posts(pool: &PgPool, limit: i64) -> Result<Vec<BugPost>> {
    let rows = sqlx::query!(
        "SELECT b.id, a.name AS \"account?\", b.character_name, b.server, b.pos_x, b.pos_y, b.text
         FROM bug_reports b LEFT JOIN accounts a ON a.id = b.account_id
         WHERE b.posted_at IS NULL AND b.post_attempts < $1
         ORDER BY b.id LIMIT $2",
        BUG_POST_ATTEMPTS,
        limit
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| BugPost {
            id: r.id,
            account: r.account,
            character: r.character_name,
            server: r.server,
            x: r.pos_x,
            y: r.pos_y,
            text: r.text,
        })
        .collect())
}

/// Relatos na fila do Discord.
pub async fn bug_queue_len(pool: &PgPool) -> Result<i64> {
    Ok(sqlx::query_scalar!(
        r#"SELECT count(*) AS "n!" FROM bug_reports WHERE posted_at IS NULL AND post_attempts < $1"#,
        BUG_POST_ATTEMPTS
    )
    .fetch_one(pool)
    .await?)
}

pub async fn mark_bug_posted(pool: &PgPool, id: i64) -> Result<()> {
    sqlx::query!("UPDATE bug_reports SET posted_at = now() WHERE id = $1", id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn mark_bug_post_failed(pool: &PgPool, id: i64) -> Result<()> {
    sqlx::query!(
        "UPDATE bug_reports SET post_attempts = post_attempts + 1 WHERE id = $1",
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}
