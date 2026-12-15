//! Portal público e Conta Mestre web (Google OAuth): usuários web, sessões de jogador,
//! criação e redefinição de senha de contas de jogo vinculadas, ranking público e contagens
//! do servidor.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::admin::{self, audit, create_account_in, token_hash};
use crate::auth;
use crate::legacy::{self, cp1252_to_string, name_key};
use crate::model::Status;
use crate::store::{self, Result, StoreError};

/// Tamanho mínimo de nome de conta criado pelo portal web.
pub const MIN_WEB_NAME_LEN: usize = 3;
/// Tamanho máximo de nome de conta (limite do protocolo WYD: 15 bytes + NUL).
pub const MAX_WEB_NAME_LEN: usize = 15;
/// Tamanho mínimo de senha criada ou redefinida pelo portal web.
pub const MIN_WEB_PASSWORD_LEN: usize = 6;
/// Tamanho máximo de senha (limite do protocolo WYD `MSG_AccountLogin`: 15 bytes + NUL).
pub const MAX_WEB_PASSWORD_LEN: usize = 15;
/// Limite padrão de contas de jogo (IDs WYD) por Conta Mestre Google.
pub const DEFAULT_MAX_GAME_ACCOUNTS: i64 = 3;
/// Nível mínimo de personagem considerado GM (excluído do ranking público).
pub const GM_MIN_LEVEL: i32 = 1000;

fn key(name: &[u8]) -> String {
    cp1252_to_string(&name_key(name))
}

/// Nome de conta criado pelo portal web: 3 a 15 letras/números ASCII, sem acento.
#[must_use]
pub fn valid_web_account_name(name: &[u8]) -> bool {
    (MIN_WEB_NAME_LEN..=MAX_WEB_NAME_LEN).contains(&name.len())
        && store::valid_name(name)
        && legacy::first_key(name).is_ok()
        && name.iter().all(u8::is_ascii_alphanumeric)
}

/// Senha criada ou redefinida pelo portal web: 6 a 15 bytes ASCII imprimíveis, sem NUL.
#[must_use]
pub fn valid_web_password(password: &[u8]) -> bool {
    (MIN_WEB_PASSWORD_LEN..=MAX_WEB_PASSWORD_LEN).contains(&password.len())
        && store::valid_secret(password)
        && password.iter().all(|&b| (0x20..=0x7E).contains(&b))
}

// ---------------------------------------------------------------- contas mestre web

#[derive(Debug, Clone)]
pub struct WebUser {
    pub id: i64,
    pub google_sub: String,
    pub email: String,
    pub display_name: String,
    pub disabled: bool,
    pub created_at: DateTime<Utc>,
    pub last_login_at: DateTime<Utc>,
}

/// Cria ou atualiza uma Conta Mestre vinculada ao `sub` do Google.
/// Retorna `Ok(None)` se a Conta Mestre estiver desativada.
pub async fn upsert_google_user(
    pool: &PgPool,
    google_sub: &str,
    email: &str,
    display_name: &str,
) -> Result<Option<WebUser>> {
    let sub = google_sub.trim();
    let email = email.trim();
    if sub.is_empty() || sub.len() > 255 || email.is_empty() || email.len() > 320 {
        return Err(StoreError::Invalid("identidade Google inválida".into()));
    }
    let name: String = {
        let trimmed = display_name.trim();
        let fallback = if trimmed.is_empty() { email } else { trimmed };
        fallback.chars().take(120).collect()
    };
    let user = sqlx::query_as!(
        WebUser,
        "INSERT INTO web_users (google_sub, email, display_name, last_login_at)
         VALUES ($1, $2, $3, now())
         ON CONFLICT (google_sub) DO UPDATE SET
           email = EXCLUDED.email,
           display_name = EXCLUDED.display_name,
           last_login_at = now()
         RETURNING id, google_sub, email, display_name, disabled, created_at, last_login_at",
        sub,
        email,
        name
    )
    .fetch_one(pool)
    .await?;
    if user.disabled {
        return Ok(None);
    }
    Ok(Some(user))
}

#[derive(Debug, Clone)]
pub struct WebSession {
    pub web_user_id: i64,
    pub email: String,
    pub display_name: String,
    pub csrf: String,
}

pub async fn web_session_create(pool: &PgPool, web_user_id: i64, token: &str, csrf: &str, hours: i32) -> Result<()> {
    sqlx::query!(
        "INSERT INTO web_sessions (token_hash, web_user_id, csrf, expires_at)
         VALUES ($1, $2, $3, now() + make_interval(hours => $4))",
        token_hash(token),
        web_user_id,
        csrf,
        hours
    )
    .execute(pool)
    .await?;
    sqlx::query!("DELETE FROM web_sessions WHERE expires_at < now()")
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn web_session_get(pool: &PgPool, token: &str) -> Result<Option<WebSession>> {
    Ok(sqlx::query_as!(
        WebSession,
        "SELECT s.web_user_id, u.email, u.display_name, s.csrf
         FROM web_sessions s JOIN web_users u ON u.id = s.web_user_id
         WHERE s.token_hash = $1 AND s.expires_at > now() AND NOT u.disabled",
        token_hash(token)
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn web_session_delete(pool: &PgPool, token: &str) -> Result<()> {
    sqlx::query!("DELETE FROM web_sessions WHERE token_hash = $1", token_hash(token))
        .execute(pool)
        .await?;
    Ok(())
}

// ---------------------------------------------------------------- contas de jogo vinculadas

#[derive(Debug, Clone)]
pub struct GameAccountChar {
    pub slot: i16,
    pub name: String,
    pub class: i16,
    pub class_master: i16,
    pub level: i32,
}

#[derive(Debug, Clone)]
pub struct GameAccountSummary {
    pub id: i64,
    pub name: String,
    pub created_at: DateTime<Utc>,
    pub last_login_at: Option<DateTime<Utc>>,
    pub online_since: Option<DateTime<Utc>>,
    pub banned_until: Option<DateTime<Utc>>,
    pub ban_reason: Option<String>,
    pub has_numeric: bool,
    pub characters: Vec<GameAccountChar>,
}

pub async fn list_user_game_accounts(pool: &PgPool, web_user_id: i64) -> Result<Vec<GameAccountSummary>> {
    let rows = sqlx::query!(
        r#"SELECT id, name, created_at, last_login_at, online_since, banned_until, ban_reason,
                  numeric_hash IS NOT NULL AS "has_numeric!"
           FROM accounts
           WHERE web_user_id = $1
           ORDER BY created_at ASC, id ASC"#,
        web_user_id
    )
    .fetch_all(pool)
    .await?;

    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<i64> = rows.iter().map(|r| r.id).collect();
    let char_rows = sqlx::query!(
        "SELECT account_id, slot, name, class, class_master, level
         FROM characters
         WHERE account_id = ANY($1)
         ORDER BY account_id, slot",
        &ids
    )
    .fetch_all(pool)
    .await?;

    let mut by_acc: HashMap<i64, Vec<GameAccountChar>> = HashMap::new();
    for c in char_rows {
        by_acc.entry(c.account_id).or_default().push(GameAccountChar {
            slot: c.slot,
            name: c.name,
            class: c.class,
            class_master: c.class_master,
            level: c.level,
        });
    }

    Ok(rows
        .into_iter()
        .map(|r| GameAccountSummary {
            characters: by_acc.remove(&r.id).unwrap_or_default(),
            id: r.id,
            name: r.name,
            created_at: r.created_at,
            last_login_at: r.last_login_at,
            online_since: r.online_since,
            banned_until: r.banned_until,
            ban_reason: r.ban_reason,
            has_numeric: r.has_numeric,
        })
        .collect())
}

#[derive(Debug, PartialEq, Eq)]
pub enum CreateGameAccountOutcome {
    Created { id: i64 },
    InvalidName,
    InvalidPassword,
    NameTaken,
    LimitReached { max: i64 },
    UserDisabled,
}

/// Cria uma nova conta de jogo WYD vinculada à Conta Mestre `web_user_id`, respeitando o teto
/// `max_accounts` com trava na linha `web_users` contra corrida concorrente.
pub async fn create_game_account(
    pool: &PgPool,
    web_user_id: i64,
    email: &str,
    name: &[u8],
    password: &[u8],
    max_accounts: i64,
) -> Result<CreateGameAccountOutcome> {
    if !valid_web_account_name(name) {
        return Ok(CreateGameAccountOutcome::InvalidName);
    }
    if !valid_web_password(password) {
        return Ok(CreateGameAccountOutcome::InvalidPassword);
    }

    let max_accounts = max_accounts.max(1);

    // Pré-checagem leve antes de gastar CPU no argon2id.
    let disabled = sqlx::query_scalar!("SELECT disabled FROM web_users WHERE id = $1", web_user_id)
        .fetch_optional(pool)
        .await?;
    match disabled {
        None | Some(true) => return Ok(CreateGameAccountOutcome::UserDisabled),
        Some(false) => {}
    }
    let current = sqlx::query_scalar!("SELECT count(*) FROM accounts WHERE web_user_id = $1", web_user_id)
        .fetch_one(pool)
        .await?
        .unwrap_or(0);
    if current >= max_accounts {
        return Ok(CreateGameAccountOutcome::LimitReached { max: max_accounts });
    }
    if store::account_id(pool, name).await?.is_some() {
        return Ok(CreateGameAccountOutcome::NameTaken);
    }

    let hash = auth::hash_async(password.to_vec())
        .await
        .map_err(|e| StoreError::Invalid(e.to_string()))?;

    let mut tx = pool.begin().await?;
    // Serializa criações simultâneas da mesma Conta Mestre.
    let locked_disabled = sqlx::query_scalar!("SELECT disabled FROM web_users WHERE id = $1 FOR UPDATE", web_user_id)
        .fetch_optional(&mut *tx)
        .await?;
    match locked_disabled {
        None | Some(true) => return Ok(CreateGameAccountOutcome::UserDisabled),
        Some(false) => {}
    }
    let current = sqlx::query_scalar!("SELECT count(*) FROM accounts WHERE web_user_id = $1", web_user_id)
        .fetch_one(&mut *tx)
        .await?
        .unwrap_or(0);
    if current >= max_accounts {
        return Ok(CreateGameAccountOutcome::LimitReached { max: max_accounts });
    }

    match create_account_in(&mut tx, name, &hash, false, None).await? {
        Status::Ok => {}
        Status::AccountExists => return Ok(CreateGameAccountOutcome::NameTaken),
        _ => return Ok(CreateGameAccountOutcome::InvalidName),
    }

    let account_id = sqlx::query_scalar!(
        "UPDATE accounts SET web_user_id = $1 WHERE name_key = $2 RETURNING id",
        web_user_id,
        key(name)
    )
    .fetch_one(&mut *tx)
    .await?;

    let acc_name = cp1252_to_string(name);
    audit(
        &mut *tx,
        &format!("web:{web_user_id}"),
        "web_register",
        Some(&acc_name),
        serde_json::json!({ "email": email, "account_id": account_id }),
    )
    .await?;

    tx.commit().await?;
    Ok(CreateGameAccountOutcome::Created { id: account_id })
}

#[derive(Debug, PartialEq, Eq)]
pub enum ResetPasswordOutcome {
    Updated { online: bool },
    InvalidPassword,
    NotFound,
}

/// Redefine a senha de uma conta de jogo pertencente à Conta Mestre `web_user_id` e limpa
/// eventuais travas por tentativas erradas.
pub async fn reset_game_password(
    pool: &PgPool,
    web_user_id: i64,
    email: &str,
    account_id: i64,
    new_password: &[u8],
) -> Result<ResetPasswordOutcome> {
    if !valid_web_password(new_password) {
        return Ok(ResetPasswordOutcome::InvalidPassword);
    }

    let exists = sqlx::query_scalar!(
        "SELECT id FROM accounts WHERE id = $1 AND web_user_id = $2",
        account_id,
        web_user_id
    )
    .fetch_optional(pool)
    .await?;
    if exists.is_none() {
        return Ok(ResetPasswordOutcome::NotFound);
    }

    let hash = auth::hash_async(new_password.to_vec())
        .await
        .map_err(|e| StoreError::Invalid(e.to_string()))?;

    let mut tx = pool.begin().await?;
    let Some(row) = sqlx::query!(
        r#"UPDATE accounts
           SET password_hash = $3, failed_logins = 0, locked_until = NULL, updated_at = now()
           WHERE id = $1 AND web_user_id = $2
           RETURNING name, online_since IS NOT NULL AS "online!""#,
        account_id,
        web_user_id,
        hash
    )
    .fetch_optional(&mut *tx)
    .await?
    else {
        return Ok(ResetPasswordOutcome::NotFound);
    };

    audit(
        &mut *tx,
        &format!("web:{web_user_id}"),
        "web_password_reset",
        Some(&row.name),
        serde_json::json!({ "email": email, "account_id": account_id }),
    )
    .await?;

    tx.commit().await?;
    Ok(ResetPasswordOutcome::Updated { online: row.online })
}

// ---------------------------------------------------------------- ranking público e status

#[derive(Debug, Clone)]
pub struct PublicRankingRow {
    pub name: String,
    pub class: i16,
    pub class_master: i16,
    pub level: i32,
    pub exp: i64,
    pub guild: i32,
}

/// Top personagens públicos, normalizando `MORTAL (2) -> 1` e `ARCH (1) -> 2` como o `DBSrv`
/// (`dbsrv_core::ranking::normalize_class_master`) e excluindo personagens GM (`level >= 1000`).
pub async fn public_ranking(
    pool: &PgPool,
    class_filter: Option<i16>,
    master_filter: Option<i16>,
    limit: i64,
) -> Result<Vec<PublicRankingRow>> {
    let limit = limit.clamp(1, 100);
    let rows = sqlx::query_as!(
        PublicRankingRow,
        "SELECT name, class, class_master, level, exp, guild
         FROM characters
         WHERE level < $1
           AND ($2::smallint IS NULL OR class = $2)
           AND ($3::smallint IS NULL OR class_master = $3)
         ORDER BY CASE class_master WHEN 2 THEN 1 WHEN 1 THEN 2 ELSE class_master END DESC,
                  level DESC, exp DESC, name_key ASC
         LIMIT $4",
        GM_MIN_LEVEL,
        class_filter,
        master_filter,
        limit
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ServerCounts {
    pub online_accounts: i64,
    pub total_accounts: i64,
    pub total_characters: i64,
}

/// Contagens ao vivo do banco (contas conectadas agora, contas totais e personagens).
pub async fn server_counts(pool: &PgPool) -> Result<ServerCounts> {
    let row = sqlx::query!(
        r#"SELECT
             (SELECT count(*) FROM accounts WHERE online_since IS NOT NULL) AS "online_accounts!",
             (SELECT count(*) FROM accounts) AS "total_accounts!",
             (SELECT count(*) FROM characters WHERE level < $1) AS "total_characters!""#,
        GM_MIN_LEVEL
    )
    .fetch_one(pool)
    .await?;
    Ok(ServerCounts {
        online_accounts: row.online_accounts,
        total_accounts: row.total_accounts,
        total_characters: row.total_characters,
    })
}

/// Exposição de `admin::ban_left` no portal para checar status de bloqueio de contas do usuário.
#[must_use]
pub fn ban_left(banned_until: Option<DateTime<Utc>>) -> Option<u32> {
    admin::ban_left(banned_until)
}
