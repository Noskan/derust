//! Portal público do derust.noskan.org: landing (/), ranking público (/ranking), Conta Mestre
//! Google (/auth/google, /conta), criação/redefinição de senha de contas WYD e endpoints públicos
//! de status e sessão (/api/public/status, /api/public/me).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use axum::extract::{Form, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{DateTime, Utc};
use maud::{DOCTYPE, Markup, PreEscaped, html};
use serde::{Deserialize, Serialize};
use w2db::admin;
use w2db::portal::{
    self, CreateGameAccountOutcome, DEFAULT_MAX_GAME_ACCOUNTS, GameAccountSummary, PublicRankingRow,
    ResetPasswordOutcome,
};

use crate::gmauth;
use crate::market_web::{ItemCatalog, format_gold_dots, format_gold_short};
use crate::oauth::{GoogleOAuthConfig, OAuthFlowStore, percent_encode, sanitize_next};
use crate::turnstile::TurnstileConfig;
use crate::web::{AppState, ClientIp, cookie};

pub const USER_COOKIE_PROD: &str = "__Host-derust-user";
pub const USER_COOKIE_DEV: &str = "derust-user";
pub const OAUTH_COOKIE_PROD: &str = "__Host-derust-oauth";
pub const OAUTH_COOKIE_DEV: &str = "derust-oauth";
pub const USER_SESSION_HOURS: i32 = 24 * 7;
pub const TURNSTILE_ACTION_CREATE: &str = "create_account";

const STATUS_CACHE_TTL: Duration = Duration::from_secs(15);
const RANKING_CACHE_TTL: Duration = Duration::from_secs(60);
const STATUS_FILE_MAX_AGE: Duration = Duration::from_secs(90);

const CREATE_TRIES_15M: u32 = 10;
const CREATE_SUCCESS_24H_PER_IP: u32 = 3;
const RESET_TRIES_15M: u32 = 10;
const OAUTH_TRIES_15M: u32 = 20;

#[derive(Debug, Clone)]
pub struct PortalConfig {
    pub public_url: String,
    pub google: Option<GoogleOAuthConfig>,
    pub turnstile: Option<TurnstileConfig>,
    pub max_game_accounts: i64,
    pub status_file: Option<PathBuf>,
    pub discord_invite_url: Option<String>,
    pub itemlist_file: Option<PathBuf>,
    /// Apenas para desenvolvimento local em `http://127.0.0.1` ou `http://localhost`.
    pub allow_insecure_cookies: bool,
}

impl Default for PortalConfig {
    fn default() -> Self {
        Self {
            public_url: "https://derust.noskan.org".to_string(),
            google: None,
            turnstile: None,
            max_game_accounts: DEFAULT_MAX_GAME_ACCOUNTS,
            status_file: None,
            discord_invite_url: None,
            itemlist_file: None,
            allow_insecure_cookies: false,
        }
    }
}

impl PortalConfig {
    pub fn user_cookie_name(&self) -> &'static str {
        if self.allow_insecure_cookies {
            USER_COOKIE_DEV
        } else {
            USER_COOKIE_PROD
        }
    }

    pub fn oauth_cookie_name(&self) -> &'static str {
        if self.allow_insecure_cookies {
            OAUTH_COOKIE_DEV
        } else {
            OAUTH_COOKIE_PROD
        }
    }

    pub fn format_cookie(&self, name: &str, value: &str, max_age_secs: i64) -> String {
        if self.allow_insecure_cookies {
            format!("{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}")
        } else {
            format!("{name}={value}; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age={max_age_secs}")
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatus {
    pub online: bool,
    pub online_players: i64,
    pub total_accounts: i64,
    pub total_characters: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscordInviteStats {
    pub server_name: String,
    pub online_count: u32,
    pub member_count: u32,
}

#[derive(Deserialize)]
struct DiscordInviteResponse {
    guild: Option<DiscordInviteGuild>,
    approximate_presence_count: Option<u32>,
    approximate_member_count: Option<u32>,
}

#[derive(Deserialize)]
struct DiscordInviteGuild {
    name: Option<String>,
}

/// Extrai o código do convite de URLs `discord.gg/<código>` ou `discord.com/invite/<código>`.
pub fn extract_discord_invite_code(url: &str) -> Option<String> {
    let trimmed = url.trim().split(['?', '#']).next()?.trim_end_matches('/');
    let code = trimmed
        .strip_prefix("https://discord.gg/")
        .or_else(|| trimmed.strip_prefix("https://www.discord.gg/"))
        .or_else(|| trimmed.strip_prefix("https://discord.com/invite/"))
        .or_else(|| trimmed.strip_prefix("https://www.discord.com/invite/"))
        .or_else(|| trimmed.strip_prefix("https://discordapp.com/invite/"))?;
    let code = code.split('/').next()?.trim();
    if code.is_empty()
        || code.len() > 64
        || !code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return None;
    }
    Some(code.to_string())
}

const DISCORD_WIDGET_REFRESH: Duration = Duration::from_secs(180);

pub struct PortalRuntime {
    pub config: PortalConfig,
    pub http: reqwest::Client,
    pub oauth_flows: OAuthFlowStore,
    pub item_catalog: Arc<ItemCatalog>,
    status_cache: Mutex<Option<(Instant, ServerStatus)>>,
    ranking_cache: Mutex<HashMap<(Option<i16>, Option<i16>, i64), (Instant, Vec<PublicRankingRow>)>>,
    discord_stats: Arc<Mutex<Option<DiscordInviteStats>>>,
}

impl PortalRuntime {
    pub fn new(config: PortalConfig) -> Self {
        let item_catalog = Arc::new(ItemCatalog::load_optional(config.itemlist_file.as_deref()));
        Self {
            config,
            http: reqwest::Client::new(),
            oauth_flows: OAuthFlowStore::default(),
            item_catalog,
            status_cache: Mutex::new(None),
            ranking_cache: Mutex::new(HashMap::new()),
            discord_stats: Arc::new(Mutex::new(None)),
        }
    }

    pub fn discord_invite_stats(&self) -> Option<DiscordInviteStats> {
        self.discord_stats.lock().ok().and_then(|g| g.clone())
    }

    pub fn set_discord_invite_stats(&self, stats: DiscordInviteStats) {
        if let Ok(mut g) = self.discord_stats.lock() {
            *g = Some(stats);
        }
    }

    /// Atualiza em background as contagens (online / membros) do convite Discord sem bloquear o `/`.
    pub fn spawn_discord_invite_refresher(&self) {
        let Some(code) = self
            .config
            .discord_invite_url
            .as_deref()
            .and_then(extract_discord_invite_code)
        else {
            return;
        };
        let http = self.http.clone();
        let cache = Arc::clone(&self.discord_stats);
        let endpoint = format!("https://discord.com/api/v10/invites/{code}?with_counts=true");
        tokio::spawn(async move {
            loop {
                match http
                    .get(&endpoint)
                    .timeout(Duration::from_secs(5))
                    .header(header::USER_AGENT, "DerustPortal/1.0 (+https://derust.noskan.org)")
                    .send()
                    .await
                {
                    Ok(resp) if resp.status().is_success() => {
                        if let Ok(body) = resp.json::<DiscordInviteResponse>().await {
                            let server_name = body
                                .guild
                                .and_then(|g| g.name)
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "Derust".to_string());
                            let stats = DiscordInviteStats {
                                server_name,
                                online_count: body.approximate_presence_count.unwrap_or(0),
                                member_count: body.approximate_member_count.unwrap_or(0),
                            };
                            if let Ok(mut g) = cache.lock() {
                                *g = Some(stats);
                            }
                        }
                    }
                    Ok(resp) => {
                        tracing::debug!(status = %resp.status(), "falha ao consultar convite Discord");
                    }
                    Err(e) => {
                        tracing::debug!("erro ao consultar convite Discord: {e}");
                    }
                }
                tokio::time::sleep(DISCORD_WIDGET_REFRESH).await;
            }
        });
    }

    pub fn invalidate_caches(&self) {
        if let Ok(mut s) = self.status_cache.lock() {
            *s = None;
        }
        if let Ok(mut r) = self.ranking_cache.lock() {
            r.clear();
        }
    }
}

type St = Arc<AppState>;

// ---------------------------------------------------------------- assets estáticos do portal

pub async fn portal_css() -> Response {
    (
        [
            (header::CONTENT_TYPE, "text/css; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        include_str!("portal.css"),
    )
        .into_response()
}

pub async fn portal_js() -> Response {
    (
        [
            (header::CONTENT_TYPE, "application/javascript; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=3600"),
        ],
        include_str!("portal.js"),
    )
        .into_response()
}

// ---------------------------------------------------------------- sessão de jogador & status

#[derive(Clone)]
pub(crate) struct Player {
    pub(crate) web_user_id: i64,
    pub(crate) email: String,
    pub(crate) display_name: String,
    pub(crate) csrf: String,
    pub(crate) token: String,
}

impl Player {
    fn csrf_ok(&self, csrf: &str) -> bool {
        gmauth::same(&self.csrf, csrf)
    }
}

pub(crate) async fn current_player(
    st: &AppState,
    headers: &HeaderMap,
) -> Result<Option<Player>, w2db::store::StoreError> {
    let cookie_name = st.portal.config.user_cookie_name();
    let Some(token) = cookie(headers, cookie_name) else {
        return Ok(None);
    };
    let Some(sess) = portal::web_session_get(&st.pool, &token).await? else {
        return Ok(None);
    };
    Ok(Some(Player {
        web_user_id: sess.web_user_id,
        email: sess.email,
        display_name: sess.display_name,
        csrf: sess.csrf,
        token,
    }))
}

fn check_status_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let fresh = meta
        .modified()
        .ok()
        .and_then(|m| SystemTime::now().duration_since(m).ok())
        .is_some_and(|age| age <= STATUS_FILE_MAX_AGE);
    if !fresh {
        return false;
    }
    let Ok(body) = std::fs::read_to_string(path) else {
        return false;
    };
    body.lines()
        .filter_map(|line| line.trim().parse::<i32>().ok())
        .any(|n| n >= 0)
}

async fn get_server_status(st: &AppState) -> ServerStatus {
    let now = Instant::now();
    if let Ok(guard) = st.portal.status_cache.lock()
        && let Some((at, ref cached)) = *guard
        && now.duration_since(at) < STATUS_CACHE_TTL
    {
        return cached.clone();
    }

    let counts = portal::server_counts(&st.pool).await;
    let (db_ok, counts) = match counts {
        Ok(c) => (true, c),
        Err(e) => {
            tracing::warn!("falha ao consultar contagens do servidor: {e}");
            (false, portal::ServerCounts::default())
        }
    };
    let online = match &st.portal.config.status_file {
        Some(path) => db_ok && check_status_file(path),
        None => db_ok,
    };
    let status = ServerStatus {
        online,
        online_players: counts.online_accounts,
        total_accounts: counts.total_accounts,
        total_characters: counts.total_characters,
    };
    if let Ok(mut guard) = st.portal.status_cache.lock() {
        *guard = Some((now, status.clone()));
    }
    status
}

async fn get_cached_ranking(
    st: &AppState,
    class_filter: Option<i16>,
    master_filter: Option<i16>,
    limit: i64,
) -> Result<Vec<PublicRankingRow>, w2db::store::StoreError> {
    let key = (class_filter, master_filter, limit);
    let now = Instant::now();
    if let Ok(guard) = st.portal.ranking_cache.lock()
        && let Some((at, rows)) = guard.get(&key)
        && now.duration_since(*at) < RANKING_CACHE_TTL
    {
        return Ok(rows.clone());
    }
    let rows = portal::public_ranking(&st.pool, class_filter, master_filter, limit).await?;
    if let Ok(mut guard) = st.portal.ranking_cache.lock() {
        if guard.len() > 64 {
            guard.clear();
        }
        guard.insert(key, (now, rows.clone()));
    }
    Ok(rows)
}

// ---------------------------------------------------------------- helpers visuais

fn class_meta(class: i16) -> (&'static str, &'static str) {
    match class {
        0 => ("TK", "cls-tk"),
        1 => ("FM", "cls-fm"),
        2 => ("BM", "cls-bm"),
        3 => ("HT", "cls-ht"),
        _ => ("?", ""),
    }
}

fn evolution_name(master: i16) -> &'static str {
    match master {
        1 => "Arch",
        2 => "Mortal",
        3 => "Celestial",
        4 => "Sub-Celestial",
        5 => "Celestial CS",
        _ => "Mortal",
    }
}

fn display_level(raw: i32) -> i32 {
    raw.saturating_add(1).max(1)
}

fn fmt_date(t: &DateTime<Utc>) -> String {
    t.format("%d/%m/%Y %H:%M UTC").to_string()
}

fn fmt_date_opt(t: &Option<DateTime<Utc>>) -> String {
    t.as_ref().map_or_else(|| "Ainda não entrou".to_string(), fmt_date)
}

fn google_g_svg() -> Markup {
    html! {
        (PreEscaped(
            r##"<svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true"><path fill="#4285F4" d="M23.5 12.3c0-.8-.1-1.6-.2-2.3H12v4.4h6.5c-.3 1.5-1.1 2.7-2.4 3.6v3h3.9c2.3-2.1 3.5-5.2 3.5-8.7z"/><path fill="#34A853" d="M12 24c3.2 0 6-1.1 8-3l-3.9-3c-1.1.7-2.5 1.2-4.1 1.2-3.2 0-5.8-2.1-6.8-5H1.2v3.1C3.2 21.3 7.3 24 12 24z"/><path fill="#FBBC05" d="M5.2 14.2c-.2-.7-.4-1.5-.4-2.2s.1-1.5.4-2.2V6.7H1.2C.4 8.3 0 10.1 0 12s.4 3.7 1.2 5.3l4-3.1z"/><path fill="#EA4335" d="M12 4.8c1.8 0 3.4.6 4.6 1.8l3.5-3.5C18 1.1 15.2 0 12 0 7.3 0 3.2 2.7 1.2 6.7l4 3.1c1-2.9 3.6-5 6.8-5z"/></svg>"##
        ))
    }
}

fn discord_clyde_svg() -> Markup {
    html! {
        (PreEscaped(
            r##"<svg width="18" height="14" viewBox="0 0 127.14 96.36" aria-hidden="true"><path fill="#5865F2" d="M107.7 8.07A105.15 105.15 0 0 0 81.47 0a72.06 72.06 0 0 0-3.36 6.83 97.68 97.68 0 0 0-29.11 0A72.37 72.37 0 0 0 45.64 0a105.89 105.89 0 0 0-26.25 8.09C2.79 32.65-1.71 56.6.54 80.21a105.73 105.73 0 0 0 32.17 16.15 77.7 77.7 0 0 0 6.89-11.11 68.42 68.42 0 0 1-10.85-5.18c.91-.66 1.8-1.34 2.66-2a75.57 75.57 0 0 0 64.32 0c.87.71 1.76 1.39 2.66 2a68.68 68.68 0 0 1-10.87 5.19 77 77 0 0 0 6.89 11.1 105.25 105.25 0 0 0 32.19-16.14c2.64-27.38-4.51-51.11-18.9-72.15ZM42.45 65.69C36.18 65.69 31 60 31 53s5-12.74 11.43-12.74S54 46 53.89 53s-5.05 12.69-11.44 12.69Zm42.24 0C78.41 65.69 73.25 60 73.25 53s5-12.74 11.44-12.74S96.23 46 96.12 53s-5.04 12.69-11.43 12.69Z"/></svg>"##
        ))
    }
}

fn discord_invite_widget(url: &str, stats: Option<&DiscordInviteStats>) -> Markup {
    let server_name = stats.map_or("Derust", |s| s.server_name.as_str());
    html! {
        aside.discord-widget aria-label="Convite do Discord oficial" {
            div.dw-kicker {
                span { "Você foi convidado para um servidor" }
                (discord_clyde_svg())
            }
            div.dw-body {
                div.dw-icon aria-hidden="true" {
                    span.dw-icon-glyph { "W" }
                }
                div.dw-info {
                    div.dw-name { (server_name) }
                    div.dw-counts {
                        @if let Some(s) = stats {
                            span.dw-stat {
                                i.dw-dot.dw-online {}
                                (s.online_count) " Online"
                            }
                            span.dw-stat {
                                i.dw-dot.dw-total {}
                                (s.member_count)
                                @if s.member_count == 1 { " Membro" } @else { " Membros" }
                            }
                        } @else {
                            span.dw-stat {
                                i.dw-dot.dw-online {}
                                "Comunidade Oficial · Bugs & Avisos"
                            }
                        }
                    }
                }
                a.dw-join href=(url) target="_blank" rel="noopener noreferrer" { "Entrar" }
            }
        }
    }
}

pub(crate) fn portal_layout(
    title: &str,
    active: &str,
    player: Option<&Player>,
    discord_url: Option<&str>,
    load_turnstile: bool,
    body: Markup,
) -> Markup {
    html! {
        (DOCTYPE)
        html lang="pt-BR" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                meta name="description" content="Derust WYD — With Your Destiny direto no navegador via WebGPU, sem download de instalador.";
                link rel="icon" type="image/svg+xml" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 64 64'%3E%3Crect width='64' height='64' rx='12' fill='%23131722'/%3E%3Cpath d='M32 8l20 8v16c0 12.5-8.5 21.5-20 25C20.5 53.5 12 44.5 12 32V16l20-8z' fill='%23d8a648'/%3E%3Cpath d='M32 14l14 5.5v12.5c0 9.2-6 16-14 18.8-8-2.8-14-9.6-14-18.8V19.5L32 14z' fill='%23131722'/%3E%3Ctext x='32' y='40' text-anchor='middle' font-family='sans-serif' font-weight='800' font-size='20' fill='%23f0c975'%3EW%3C/text%3E%3C/svg%3E";
                title { (title) " · Derust WYD" }
                link rel="stylesheet" href="/static/portal.css";
                @if load_turnstile {
                    link rel="preconnect" href="https://challenges.cloudflare.com" crossorigin="";
                    script src="https://challenges.cloudflare.com/turnstile/v0/api.js" defer {}
                }
            }
            body {
                header.topbar {
                    div.wrap.topbar-inner {
                        a.brand href="/" {
                            span.brand-shield { "W" }
                            span { "DERUST " strong { "WYD" } }
                            span.beta-tag { "OPEN BETA" }
                        }
                        nav.nav-links aria-label="Navegação principal" {
                            a class=(if active == "home" { "nav-link active" } else { "nav-link" }) href="/" { "Início" }
                            a class=(if active == "mercado" { "nav-link active" } else { "nav-link" }) href="/mercado" { "Mercado" }
                            a class=(if active == "ranking" { "nav-link active" } else { "nav-link" }) href="/ranking" { "Ranking" }
                            a class=(if active == "conta" { "nav-link active" } else { "nav-link" }) href="/conta" {
                                @if player.is_some() { "Minha Conta" } @else { "Criar Conta" }
                            }
                        }
                        div.nav-actions {
                            @if let Some(p) = player {
                                a.btn.btn-sm href="/conta" { (p.display_name) }
                            } @else {
                                a.btn.btn-sm href="/auth/google" { "Entrar com Google" }
                            }
                            a.btn.btn-primary.btn-sm href="/jogar" { "Jogar Agora" }
                        }
                    }
                }

                main.wrap {
                    (body)
                }

                footer.foot {
                    div.wrap.foot-inner {
                        div { "Derust WYD · Cliente WebGPU no navegador & servidor em Safe Rust" }
                        div.foot-links {
                            a href="/jogar" { "Jogar" }
                            a href="/mercado" { "Mercado" }
                            a href="/conta" { "Minha Conta" }
                            a href="/ranking" { "Ranking" }
                            a href="/privacidade" { "Privacidade" }
                            a href="/termos" { "Termos" }
                            @if let Some(url) = discord_url {
                                a href=(url) target="_blank" rel="noopener noreferrer" { "Discord" }
                            }
                        }
                    }
                }
                script src="/static/portal.js" defer {}
            }
        }
    }
}

fn ranking_table(rows: &[PublicRankingRow], empty_msg: &str) -> Markup {
    if rows.is_empty() {
        return html! {
            div.card {
                p { (empty_msg) }
            }
        };
    }
    html! {
        div.table-wrap {
            table.rank-table {
                thead {
                    tr {
                        th { "#" }
                        th { "Personagem" }
                        th { "Classe" }
                        th { "Evolução" }
                        th { "Nível" }
                    }
                }
                tbody {
                    @for (idx, row) in rows.iter().enumerate() {
                        @let pos = idx + 1;
                        @let pos_cls = match pos {
                            1 => "pos-badge pos-1",
                            2 => "pos-badge pos-2",
                            3 => "pos-badge pos-3",
                            _ => "pos-badge",
                        };
                        @let (cls_label, cls_style) = class_meta(row.class);
                        tr {
                            td { span class=(pos_cls) { (pos) } }
                            td { strong { (row.name) } }
                            td { span class={ "pill " (cls_style) } { (cls_label) } }
                            td { span.pill.evo-tag { (evolution_name(row.class_master)) } }
                            td { "Nv. " (display_level(row.level)) }
                        }
                    }
                }
            }
        }
    }
}

pub(crate) fn portal_error(
    st: &AppState,
    code: StatusCode,
    player: Option<&Player>,
    title: &str,
    msg: &str,
) -> Response {
    (
        code,
        portal_layout(
            title,
            "",
            player,
            st.portal.config.discord_invite_url.as_deref(),
            false,
            html! {
                div.card.center-card {
                    h1 { (title) }
                    p { (msg) }
                    a.btn.btn-primary href="/" { "Voltar ao Início" }
                }
            },
        ),
    )
        .into_response()
}

// ---------------------------------------------------------------- Landing (/)

pub async fn landing(State(st): State<St>, headers: HeaderMap) -> Response {
    let player = current_player(&st, &headers).await.ok().flatten();
    let status = get_server_status(&st).await;
    let top10 = get_cached_ranking(&st, None, None, 10).await.unwrap_or_default();

    let status_text = if status.online {
        if status.online_players == 1 {
            "SERVIDOR ONLINE · 1 jogador online".to_string()
        } else {
            format!("SERVIDOR ONLINE · {} jogadores online", status.online_players)
        }
    } else {
        "SERVIDOR OFFLINE / MANUTENÇÃO".to_string()
    };

    portal_layout(
        "Jogue WYD no Navegador",
        "home",
        player.as_ref(),
        st.portal.config.discord_invite_url.as_deref(),
        false,
        html! {
            section.hero {
                div class=(if status.online { "status-pill online" } else { "status-pill offline" }) {
                    span.dot {}
                    span { (status_text) }
                }

                h1 {
                    "With Your Destiny "
                    span { "direto no navegador" }
                }
                p.hero-sub {
                    "Cliente oficial em WebAssembly + WebGPU nativo em 1024×768, cache local instantâneo, Mercado Global offline e servidor reescrito em Safe Rust. Sem instalador, sem .exe, sem complicação."
                }

                div.hero-cta {
                    @if player.is_some() {
                        a.btn.btn-primary.btn-lg href="/jogar" { "Jogar no Navegador" }
                        a.btn.btn-lg href="/conta" { "Gerenciar Minha Conta" }
                    } @else {
                        a.btn.btn-google.btn-lg href="/auth/google" {
                            (google_g_svg())
                            "Criar Conta com Google"
                        }
                        a.btn.btn-primary.btn-lg href="/jogar" { "Jogar Agora" }
                    }
                }

                div.hero-meta {
                    span { strong { (status.total_accounts) } " contas criadas" }
                    span { strong { (status.total_characters) } " personagens" }
                    span { "Até " strong { (st.portal.config.max_game_accounts) " contas de jogo" } " por Conta Mestre" }
                }

                div id="compatBanner" class="compat-banner" role="status" {}
            }

            section.block.beta-block {
                div.card.accent.beta-card {
                    div.beta-head {
                        div.beta-title {
                            div.beta-kicker {
                                span.beta-pill { "OPEN BETA" }
                                span.beta-rates { "2× EXP · 200% Drop · Horário de Brasília (BRT)" }
                            }
                            h2 { "Informações e Regras do Open Beta" }
                            p.beta-sub { "Acompanhe avisos de manutenção, reporte bugs e combine guerras com a comunidade." }
                        }
                        @if let Some(url) = st.portal.config.discord_invite_url.as_deref() {
                            @let stats = st.portal.discord_invite_stats();
                            (discord_invite_widget(url, stats.as_ref()))
                        }
                    }

                    div.beta-grid {
                        div.beta-item {
                            h3 { "Wipe Planejado (2–4 semanas)" }
                            p { "Sua Conta Google e seus logins WYD ficam preservados para o lançamento oficial. Personagens, itens e economia serão zerados na virada — com recompensa especial para participantes do Beta." }
                        }
                        div.beta-item {
                            h3 { "Rates & Horários (BRT)" }
                            p { "2× EXP e 200% Drop para testar toda a progressão e endgame. Eventos no fuso de Brasília: Battle Royale 19h · RvR 20h · Guerra de Torre 21h · Guerra 22h." }
                        }
                        div.beta-item {
                            h3 { "Mercado Global Offline" }
                            p { "Anuncie itens e crie pedidos de compra pelo botão Mercado (F6) em qualquer safe zone. Sem taxa de listagem — apenas imposto na venda revertido à guild dona da cidade." }
                        }
                        div.beta-item {
                            h3 { "WebGPU & Multi-conta" }
                            p { "100% no navegador desktop (Chrome, Edge ou Brave atualizado com aceleração de hardware). Até 3 contas WYD por Conta Google e até 4 conexões simultâneas por IP." }
                        }
                    }
                }
            }

            section.block {
                div.section-head {
                    h2 { "Comece a jogar em 3 passos" }
                    p { "Tudo pelo navegador — não precisa de Discord nem convite." }
                }
                div.grid-3 {
                    div.card {
                        div.step-num { "1" }
                        h3 { "Entre com sua Conta Google" }
                        p { "Sua Conta Mestre Google protege seu cadastro e permite redefinir a senha do jogo quando precisar." }
                    }
                    div.card {
                        div.step-num { "2" }
                        h3 { "Crie seu ID e senha do WYD" }
                        p { "Escolha um ID de 3 a 15 letras/números e uma senha de 6 a 15 caracteres para digitar na tela de login." }
                    }
                    div.card {
                        div.step-num { "3" }
                        h3 { "Abra /jogar e entre no mundo" }
                        p { "Os arquivos ficam salvos no cache local do navegador. No primeiro login dentro do jogo você define sua senha numérica." }
                    }
                }
            }

            section.block {
                div.section-head {
                    div {
                        h2 { "Top 10 Personagens" }
                        p { "Atualizado automaticamente a partir do mundo vivo." }
                    }
                    a.btn.btn-sm href="/ranking" { "Ver Ranking Completo →" }
                }
                (ranking_table(&top10, "Nenhum personagem no ranking ainda — seja o primeiro a entrar em /jogar!"))
            }

            section.block {
                div.section-head {
                    h2 { "Construído para durar" }
                    p { "Infraestrutura moderna preservando a essência clássica do WYD." }
                }
                div.grid-3 {
                    div.card {
                        h3 { "WebGPU + Cache Local" }
                        p { "Roda em Chrome, Edge, Brave, Firefox e Safari no desktop com áudio nativo e recarregamento instantâneo via OPFS." }
                    }
                    div.card {
                        h3 { "Servidor em Safe Rust" }
                        p { "DBSrv, TMSrv e ponte WebSocket escritos em Rust seguro com persistência transacional no PostgreSQL." }
                    }
                    div.card {
                        h3 { "Economia Protegida" }
                        p { "Rastreamento completo de seriais de itens, proteção anti-dupe, backups contínuos e histórico para rollbacks cirúrgicos." }
                    }
                }
            }
        },
    )
    .into_response()
}

// ---------------------------------------------------------------- Ranking (/ranking)

#[derive(Deserialize)]
pub struct RankingQuery {
    #[serde(default)]
    classe: String,
    #[serde(default)]
    evolucao: String,
}

fn parse_class_filter(raw: &str) -> Option<i16> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "0" | "tk" => Some(0),
        "1" | "fm" => Some(1),
        "2" | "bm" => Some(2),
        "3" | "ht" => Some(3),
        _ => None,
    }
}

fn parse_master_filter(raw: &str) -> Option<i16> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "2" | "mortal" => Some(2),
        "1" | "arch" => Some(1),
        "3" | "celestial" => Some(3),
        "4" | "subcelestial" => Some(4),
        _ => None,
    }
}

fn ranking_url(classe: Option<&str>, evolucao: Option<&str>) -> String {
    let mut parts = Vec::new();
    if let Some(c) = classe {
        parts.push(format!("classe={c}"));
    }
    if let Some(e) = evolucao {
        parts.push(format!("evolucao={e}"));
    }
    if parts.is_empty() {
        "/ranking".to_string()
    } else {
        format!("/ranking?{}", parts.join("&"))
    }
}

pub async fn ranking_page(State(st): State<St>, headers: HeaderMap, Query(q): Query<RankingQuery>) -> Response {
    let player = current_player(&st, &headers).await.ok().flatten();
    let cls = parse_class_filter(&q.classe);
    let evo = parse_master_filter(&q.evolucao);
    let cls_slug = cls.map(|c| match c {
        0 => "tk",
        1 => "fm",
        2 => "bm",
        _ => "ht",
    });
    let evo_slug = evo.map(|e| match e {
        2 => "mortal",
        1 => "arch",
        3 => "celestial",
        _ => "subcelestial",
    });

    let rows = match get_cached_ranking(&st, cls, evo, 50).await {
        Ok(r) => r,
        Err(e) => {
            tracing::error!("erro ao carregar ranking: {e}");
            return portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                player.as_ref(),
                "Ranking indisponível",
                "Não foi possível consultar o ranking agora. Tente novamente em instantes.",
            );
        }
    };

    portal_layout(
        "Ranking de Personagens",
        "ranking",
        player.as_ref(),
        st.portal.config.discord_invite_url.as_deref(),
        false,
        html! {
            div.page-head {
                div {
                    h1 { "Ranking de Personagens" }
                    p { "Top 50 jogadores ordenados por evolução, nível e experiência (personagens GM não entram no ranking)." }
                }
                a.btn.btn-primary.btn-sm href="/jogar" { "Jogar Agora" }
            }

            div.filters {
                div.filter-group {
                    span.filter-label { "Classe:" }
                    @for (slug, label) in [(None, "Todas"), (Some("tk"), "TK"), (Some("fm"), "FM"), (Some("bm"), "BM"), (Some("ht"), "HT")] {
                        a class=(if cls_slug == slug { "chip active" } else { "chip" }) href=(ranking_url(slug, evo_slug)) { (label) }
                    }
                }
                div.filter-group {
                    span.filter-label { "Evolução:" }
                    @for (slug, label) in [(None, "Todas"), (Some("mortal"), "Mortal"), (Some("arch"), "Arch"), (Some("celestial"), "Celestial"), (Some("subcelestial"), "Sub-Celestial")] {
                        a class=(if evo_slug == slug { "chip active" } else { "chip" }) href=(ranking_url(cls_slug, slug)) { (label) }
                    }
                }
            }

            (ranking_table(&rows, "Nenhum personagem encontrado com esses filtros."))
        },
    )
    .into_response()
}

// ---------------------------------------------------------------- Google OAuth (/auth/google*)

#[derive(Deserialize)]
pub struct AuthStartQuery {
    #[serde(default)]
    next: Option<String>,
}

pub async fn auth_google_start(
    State(st): State<St>,
    ClientIp(ip): ClientIp,
    Query(q): Query<AuthStartQuery>,
) -> Response {
    if !st.allow_custom(format!("oauth {ip}"), OAUTH_TRIES_15M, Duration::from_secs(15 * 60)) {
        return portal_error(
            &st,
            StatusCode::TOO_MANY_REQUESTS,
            None,
            "Muitas tentativas",
            "Aguarde alguns minutos antes de tentar entrar novamente.",
        );
    }
    let Some(google) = &st.portal.config.google else {
        return portal_error(
            &st,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
            "Login com Google em configuração",
            "O login com Google ainda não está habilitado neste ambiente. Tente novamente em breve.",
        );
    };
    let next = sanitize_next(q.next.as_deref());
    let Ok((state, challenge)) = st.portal.oauth_flows.start(next) else {
        return portal_error(
            &st,
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
            "Erro interno",
            "Não foi possível iniciar a autenticação. Tente novamente.",
        );
    };
    let redirect_url = google.authorize_url(&state, &challenge);
    let state_cookie = st
        .portal
        .config
        .format_cookie(st.portal.config.oauth_cookie_name(), &state, 600);
    ([(header::SET_COOKIE, state_cookie)], Redirect::to(&redirect_url)).into_response()
}

#[derive(Deserialize)]
pub struct AuthCallbackQuery {
    #[serde(default)]
    code: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    error: String,
}

pub async fn auth_google_callback(
    State(st): State<St>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Query(q): Query<AuthCallbackQuery>,
) -> Response {
    if !st.allow_custom(format!("oauth {ip}"), OAUTH_TRIES_15M, Duration::from_secs(15 * 60)) {
        return portal_error(
            &st,
            StatusCode::TOO_MANY_REQUESTS,
            None,
            "Muitas tentativas",
            "Aguarde alguns minutos antes de tentar entrar novamente.",
        );
    }
    let clear_oauth = st
        .portal
        .config
        .format_cookie(st.portal.config.oauth_cookie_name(), "", 0);

    if !q.error.is_empty() {
        return (
            [(header::SET_COOKIE, clear_oauth)],
            portal_error(
                &st,
                StatusCode::BAD_REQUEST,
                None,
                "Login cancelado",
                "A autorização com o Google não foi concluída. Você pode tentar novamente quando quiser.",
            ),
        )
            .into_response();
    }

    let Some(google) = &st.portal.config.google else {
        return portal_error(
            &st,
            StatusCode::SERVICE_UNAVAILABLE,
            None,
            "Login com Google indisponível",
            "A autenticação com Google não está configurada neste ambiente.",
        );
    };

    let state_cookie_val = cookie(&headers, st.portal.config.oauth_cookie_name()).unwrap_or_default();
    if q.state.is_empty() || q.code.is_empty() || !gmauth::same(&q.state, &state_cookie_val) {
        return (
            [(header::SET_COOKIE, clear_oauth)],
            portal_error(
                &st,
                StatusCode::BAD_REQUEST,
                None,
                "Sessão de login expirada",
                "O pedido de entrada com Google expirou ou é inválido. Clique em \"Entrar com Google\" novamente.",
            ),
        )
            .into_response();
    }

    let Some((verifier, next)) = st.portal.oauth_flows.consume(&q.state) else {
        return (
            [(header::SET_COOKIE, clear_oauth)],
            portal_error(
                &st,
                StatusCode::BAD_REQUEST,
                None,
                "Sessão de login expirada",
                "Este retorno do Google já foi usado ou venceu. Tente entrar novamente.",
            ),
        )
            .into_response();
    };

    let identity = match google.exchange_code(&st.portal.http, &q.code, &verifier).await {
        Ok(id) => id,
        Err(e) => {
            tracing::warn!(%ip, "falha no callback OAuth Google: {e}");
            return (
                [(header::SET_COOKIE, clear_oauth)],
                portal_error(
                    &st,
                    StatusCode::BAD_GATEWAY,
                    None,
                    "Falha na autenticação Google",
                    "Não foi possível confirmar sua conta Google (verifique se o e-mail está verificado e tente novamente).",
                ),
            )
                .into_response();
        }
    };

    let user = match portal::upsert_google_user(&st.pool, &identity.sub, &identity.email, &identity.display_name).await
    {
        Ok(Some(u)) => u,
        Ok(None) => {
            return (
                [(header::SET_COOKIE, clear_oauth)],
                portal_error(
                    &st,
                    StatusCode::FORBIDDEN,
                    None,
                    "Conta desativada",
                    "Esta Conta Mestre foi desativada pela moderação.",
                ),
            )
                .into_response();
        }
        Err(e) => {
            tracing::error!("erro ao salvar usuário Google: {e}");
            return (
                [(header::SET_COOKIE, clear_oauth)],
                portal_error(
                    &st,
                    StatusCode::INTERNAL_SERVER_ERROR,
                    None,
                    "Erro interno",
                    "Não foi possível concluir o login agora.",
                ),
            )
                .into_response();
        }
    };

    let (Ok(token), Ok(csrf)) = (admin::new_token(), admin::new_token()) else {
        return portal_error(
            &st,
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
            "Erro interno",
            "Falha ao gerar sessão.",
        );
    };
    if let Err(e) = portal::web_session_create(&st.pool, user.id, &token, &csrf, USER_SESSION_HOURS).await {
        tracing::error!("erro ao criar web_session: {e}");
        return portal_error(
            &st,
            StatusCode::INTERNAL_SERVER_ERROR,
            None,
            "Erro interno",
            "Não foi possível gravar sua sessão.",
        );
    }

    tracing::info!(%ip, web_user_id = user.id, "login na Conta Mestre Google");
    let session_cookie = st.portal.config.format_cookie(
        st.portal.config.user_cookie_name(),
        &token,
        i64::from(USER_SESSION_HOURS) * 3600,
    );
    let mut res = Redirect::to(&next).into_response();
    if let Ok(v) = clear_oauth.parse() {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
    if let Ok(v) = session_cookie.parse() {
        res.headers_mut().append(header::SET_COOKIE, v);
    }
    res
}

// ---------------------------------------------------------------- Minha Conta (/conta)

#[derive(Deserialize)]
pub struct AccountPageQuery {
    #[serde(default)]
    criada: String,
    #[serde(default)]
    senha: String,
}

struct AccountFlash {
    created_id: Option<String>,
    password_notice: Option<String>,
    error: Option<String>,
}

fn render_account_page(
    st: &AppState,
    player: &Player,
    accounts: &[GameAccountSummary],
    market: &HashMap<i64, w2db::market::AccountMarketSummary>,
    flash: AccountFlash,
) -> Markup {
    let max_accounts = st.portal.config.max_game_accounts;
    let can_create = (accounts.len() as i64) < max_accounts;
    let turnstile_sitekey = st.portal.config.turnstile.as_ref().map(|t| t.sitekey.as_str());

    portal_layout(
        "Minha Conta",
        "conta",
        Some(player),
        st.portal.config.discord_invite_url.as_deref(),
        can_create && turnstile_sitekey.is_some(),
        html! {
            div.page-head {
                div {
                    h1 { "Minha Conta" }
                    p {
                        "Conta Mestre Google: " strong { (player.email) }
                        " · " (accounts.len()) " de " (max_accounts) " contas de jogo"
                    }
                }
                div.nav-actions {
                    a.btn.btn-primary.btn-sm href="/jogar" { "Jogar Agora" }
                    form.inline-form method="post" action="/conta/sair" {
                        input type="hidden" name="csrf" value=(player.csrf);
                        button.btn.btn-ghost.btn-sm type="submit" { "Sair" }
                    }
                }
            }

            @if let Some(id) = &flash.created_id {
                div.alert.alert-ok {
                    strong { "Conta de jogo criada com sucesso!" }
                    " Use o ID " code { (id) } " e a senha escolhida na tela de login do jogo. No primeiro acesso, o jogo pedirá para você criar sua senha numérica."
                    div.alert-actions {
                        button.btn.btn-sm type="button" data-copy=(id) { "Copiar ID (" (id) ")" }
                        a.btn.btn-primary.btn-sm href="/jogar" { "Entrar no Jogo Agora →" }
                    }
                }
            }

            @if let Some(msg) = &flash.password_notice {
                div.alert.alert-ok { (msg) }
            }

            @if let Some(err) = &flash.error {
                div.alert.alert-err { (err) }
            }

            @if !accounts.is_empty() {
                h2 { "Suas contas do WYD" }
                div.acc-list {
                    @for acc in accounts {
                        @let ban = portal::ban_left(acc.banned_until);
                        div.card {
                            div.acc-header {
                                div.acc-id {
                                    span { (acc.name) }
                                    button.btn.btn-ghost.btn-sm type="button" data-copy=(acc.name) { "Copiar ID" }
                                }
                                div.nav-actions {
                                    @if ban.is_some() {
                                        span.pill.tag-ban { "Bloqueada" }
                                    } @else if acc.online_since.is_some() {
                                        span.pill.tag-on { "Online no jogo" }
                                    } @else {
                                        span.pill.tag-off { "Offline" }
                                    }
                                    a.btn.btn-primary.btn-sm href="/jogar" { "Jogar" }
                                }
                            }

                            div.acc-meta {
                                span { "Criada: " (fmt_date(&acc.created_at)) }
                                span { "Último login: " (fmt_date_opt(&acc.last_login_at)) }
                                span {
                                    "Senha numérica: "
                                    @if acc.has_numeric { "Configurada" } @else { "Definida no 1º login" }
                                }
                            }

                            @if let Some(left) = ban {
                                div.alert.alert-err {
                                    @if left == 0 {
                                        "Esta conta está bloqueada permanentemente."
                                    } @else {
                                        "Esta conta está bloqueada até " (fmt_date_opt(&acc.banned_until)) "."
                                    }
                                    @if let Some(reason) = &acc.ban_reason {
                                        @if !reason.is_empty() {
                                            " Motivo: " (reason)
                                        }
                                    }
                                }
                            }

                            @if acc.characters.is_empty() {
                                p.hint { "Nenhum personagem criado nesta conta ainda." }
                            } @else {
                                div.char-chips {
                                    @for c in &acc.characters {
                                        @let (cls_label, cls_style) = class_meta(c.class);
                                        div.char-chip {
                                            strong { (c.name) }
                                            span class={ "pill " (cls_style) } { (cls_label) }
                                            span.pill.evo-tag { (evolution_name(c.class_master)) }
                                            span { "Nv. " (display_level(c.level)) }
                                        }
                                    }
                                }
                            }

                            @let ms = market.get(&acc.id).copied().unwrap_or_default();
                            div.market-strip {
                                span {
                                    "Cofre do Mercado: "
                                    strong.gold-text title=(format_gold_dots(ms.wallet_balance)) {
                                        (format_gold_short(ms.wallet_balance)) " Gold"
                                    }
                                }
                                span.pill.tag-off { (ms.active_listings) " anúncio(s)" }
                                span.pill.tag-off { (ms.active_buy_orders) " ordem(ns)" }
                                @if ms.pending_deliveries > 0 {
                                    span.pill.tag-on { (ms.pending_deliveries) " resgate(s) pendente(s)" }
                                } @else {
                                    span.pill.tag-off { "0 resgates" }
                                }
                                a.market-strip-link href="/mercado" { "Ver Mercado →" }
                            }

                            details.reset-box {
                                summary { "Redefinir senha do jogo" }
                                form.form-grid method="post" action={ "/conta/" (acc.id) "/senha" } data-match-passwords="1" {
                                    input type="hidden" name="csrf" value=(player.csrf);
                                    div.field {
                                        label for={ "pw1-" (acc.id) } { "Nova senha (6 a 15 caracteres)" }
                                        input id={ "pw1-" (acc.id) } type="password" name="password" required minlength="6" maxlength="15" autocomplete="new-password";
                                    }
                                    div.field {
                                        label for={ "pw2-" (acc.id) } { "Repita a nova senha" }
                                        input id={ "pw2-" (acc.id) } type="password" name="password2" required minlength="6" maxlength="15" autocomplete="new-password";
                                    }
                                    p.hint { "Se a conta estiver conectada agora, a nova senha passa a valer no próximo login." }
                                    div {
                                        button.btn.btn-sm type="submit" { "Salvar nova senha" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            div.card.accent {
                @if accounts.is_empty() {
                    h2.mt-0 { "Crie sua conta do WYD" }
                    p.mb-16 {
                        "Escolha o ID e a senha que você vai digitar dentro do jogo. Você pode vincular até " (max_accounts) " contas de jogo à sua Conta Mestre."
                    }
                } @else if can_create {
                    h2.mt-0 { "Criar nova conta de jogo" }
                    p.mb-16 {
                        "Você ainda pode criar " (max_accounts - accounts.len() as i64) " conta(s) vinculada(s) a esta Conta Mestre."
                    }
                } @else {
                    h2.mt-0 { "Limite de contas atingido" }
                    p { "Esta Conta Mestre já possui o máximo de " (max_accounts) " contas de jogo vinculadas." }
                }

                @if can_create {
                    form.form-grid method="post" action="/conta/criar" data-match-passwords="1" {
                        input type="hidden" name="csrf" value=(player.csrf);
                        div.field {
                            label for="acc-name" { "ID da conta no jogo" }
                            input id="acc-name" name="name" required minlength="3" maxlength="15" pattern="[A-Za-z0-9]{3,15}" autocomplete="username" placeholder="Ex.: Guerreiro01";
                            p.hint { "3 a 15 letras e números, sem espaços nem acentos. É o login usado dentro do WYD." }
                        }
                        div.field {
                            label for="acc-pw" { "Senha do jogo" }
                            input id="acc-pw" type="password" name="password" required minlength="6" maxlength="15" autocomplete="new-password";
                            p.hint { "6 a 15 caracteres (limite do protocolo WYD). A senha numérica é criada no primeiro login." }
                        }
                        div.field {
                            label for="acc-pw2" { "Repita a senha do jogo" }
                            input id="acc-pw2" type="password" name="password2" required minlength="6" maxlength="15" autocomplete="new-password";
                        }
                        @if let Some(sitekey) = turnstile_sitekey {
                            div.turnstile-wrap {
                                div.cf-turnstile data-sitekey=(sitekey) data-action=(TURNSTILE_ACTION_CREATE) data-theme="dark" {}
                            }
                        }
                        div {
                            button.btn.btn-primary type="submit" { "Criar Conta do Jogo" }
                        }
                    }
                }
            }
        },
    )
}

pub async fn account_page(State(st): State<St>, headers: HeaderMap, Query(q): Query<AccountPageQuery>) -> Response {
    let player = match current_player(&st, &headers).await {
        Ok(p) => p,
        Err(e) => {
            tracing::error!("erro ao ler sessão web: {e}");
            return portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                None,
                "Erro interno",
                "Não foi possível carregar sua sessão.",
            );
        }
    };

    let Some(player) = player else {
        let google_ready = st.portal.config.google.is_some();
        return portal_layout(
            "Criar Conta / Entrar",
            "conta",
            None,
            st.portal.config.discord_invite_url.as_deref(),
            false,
            html! {
                div.card.accent.center-card {
                    h1 { "Conta Mestre Derust" }
                    p {
                        "Entre com sua conta Google para criar até " (st.portal.config.max_game_accounts)
                        " contas de jogo WYD, acompanhar seus personagens e redefinir senhas quando precisar — sem convite e sem Discord obrigatório."
                    }
                    @if google_ready {
                        a.btn.btn-google.btn-lg href="/auth/google?next=/conta" {
                            (google_g_svg())
                            "Continuar com Google"
                        }
                    } @else {
                        div.alert.alert-warn {
                            "O login com Google ainda está sendo configurado neste ambiente."
                        }
                    }
                    p.hint.mt-18 {
                        "Já tem ID e senha do jogo? "
                        a href="/jogar" { "Vá direto para /jogar" }
                    }
                }
            },
        )
        .into_response();
    };

    let accounts = match portal::list_user_game_accounts(&st.pool, player.web_user_id).await {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("erro ao listar contas do jogador: {e}");
            return portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                Some(&player),
                "Erro interno",
                "Não foi possível listar suas contas de jogo.",
            );
        }
    };

    let created_id = (!q.criada.is_empty() && portal::valid_web_account_name(q.criada.as_bytes())).then_some(q.criada);
    let password_notice = match q.senha.as_str() {
        "ok" => Some("Senha do jogo atualizada com sucesso!".to_string()),
        "online" => Some(
            "Senha atualizada! Como a conta está conectada agora, a nova senha passa a valer no próximo login."
                .to_string(),
        ),
        _ => None,
    };

    let acc_ids: Vec<i64> = accounts.iter().map(|a| a.id).collect();
    let market = w2db::market::account_market_summary_batch(&st.pool, &acc_ids)
        .await
        .unwrap_or_default();

    render_account_page(
        &st,
        &player,
        &accounts,
        &market,
        AccountFlash {
            created_id,
            password_notice,
            error: None,
        },
    )
    .into_response()
}

#[derive(Deserialize)]
pub struct CreateAccountForm {
    csrf: String,
    name: String,
    password: String,
    password2: String,
    #[serde(rename = "cf-turnstile-response", default)]
    turnstile_token: String,
}

pub async fn account_create(
    State(st): State<St>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    Form(f): Form<CreateAccountForm>,
) -> Response {
    let Ok(Some(player)) = current_player(&st, &headers).await else {
        return Redirect::to("/conta").into_response();
    };
    if !player.csrf_ok(&f.csrf) {
        return portal_error(
            &st,
            StatusCode::FORBIDDEN,
            Some(&player),
            "Formulário vencido",
            "Recarregue a página Minha Conta e tente novamente.",
        );
    }

    let fail = |st: &AppState, code: StatusCode, accounts: &[GameAccountSummary], msg: &str| {
        let empty_market = HashMap::new();
        (
            code,
            render_account_page(
                st,
                &player,
                accounts,
                &empty_market,
                AccountFlash {
                    created_id: None,
                    password_notice: None,
                    error: Some(msg.to_string()),
                },
            ),
        )
            .into_response()
    };

    let accounts = match portal::list_user_game_accounts(&st.pool, player.web_user_id).await {
        Ok(a) => a,
        Err(e) => {
            tracing::error!("erro ao listar contas: {e}");
            return portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                Some(&player),
                "Erro interno",
                "Não foi possível consultar suas contas.",
            );
        }
    };

    if !st.allow_custom(
        format!("web_create {ip}"),
        CREATE_TRIES_15M,
        Duration::from_secs(15 * 60),
    ) {
        return fail(
            &st,
            StatusCode::TOO_MANY_REQUESTS,
            &accounts,
            "Muitas tentativas de criação de conta. Aguarde alguns minutos e tente novamente.",
        );
    }

    if let Some(ts) = &st.portal.config.turnstile {
        let ok = ts
            .verify(&st.portal.http, &f.turnstile_token, &ip, TURNSTILE_ACTION_CREATE)
            .await;
        if !ok {
            return fail(
                &st,
                StatusCode::FORBIDDEN,
                &accounts,
                "Verificação anti-bot (Turnstile) falhou ou expirou. Tente novamente.",
            );
        }
    }

    if f.password != f.password2 {
        return fail(
            &st,
            StatusCode::BAD_REQUEST,
            &accounts,
            "As senhas informadas não são iguais.",
        );
    }

    if !st.peek_custom(
        &format!("web_create_day {ip}"),
        CREATE_SUCCESS_24H_PER_IP,
        Duration::from_secs(24 * 3600),
    ) {
        return fail(
            &st,
            StatusCode::TOO_MANY_REQUESTS,
            &accounts,
            "Limite diário de contas criadas a partir deste IP atingido. Tente novamente amanhã.",
        );
    }

    let name = f.name.trim();
    match portal::create_game_account(
        &st.pool,
        player.web_user_id,
        &player.email,
        name.as_bytes(),
        f.password.as_bytes(),
        st.portal.config.max_game_accounts,
    )
    .await
    {
        Ok(CreateGameAccountOutcome::Created { .. }) => {
            let _ = st.allow_custom(
                format!("web_create_day {ip}"),
                CREATE_SUCCESS_24H_PER_IP,
                Duration::from_secs(24 * 3600),
            );
            st.portal.invalidate_caches();
            tracing::info!(%ip, web_user_id = player.web_user_id, account = %name, "conta de jogo criada no portal");
            Redirect::to(&format!("/conta?criada={}", percent_encode(name))).into_response()
        }
        Ok(CreateGameAccountOutcome::InvalidName) => fail(
            &st,
            StatusCode::BAD_REQUEST,
            &accounts,
            "ID inválido: use de 3 a 15 letras e números, sem espaços nem acentos.",
        ),
        Ok(CreateGameAccountOutcome::InvalidPassword) => fail(
            &st,
            StatusCode::BAD_REQUEST,
            &accounts,
            "Senha inválida: use de 6 a 15 caracteres padrão (sem acentos especiais ou quebras).",
        ),
        Ok(CreateGameAccountOutcome::NameTaken) => fail(
            &st,
            StatusCode::CONFLICT,
            &accounts,
            "Já existe uma conta com este ID. Escolha outro nome.",
        ),
        Ok(CreateGameAccountOutcome::LimitReached { max }) => fail(
            &st,
            StatusCode::CONFLICT,
            &accounts,
            &format!("Limite de {max} contas de jogo por Conta Mestre atingido."),
        ),
        Ok(CreateGameAccountOutcome::UserDisabled) => portal_error(
            &st,
            StatusCode::FORBIDDEN,
            Some(&player),
            "Conta desativada",
            "Sua Conta Mestre está desativada.",
        ),
        Err(e) => {
            tracing::error!("erro ao criar conta de jogo: {e}");
            portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                Some(&player),
                "Erro interno",
                "Não foi possível criar a conta agora. Tente novamente.",
            )
        }
    }
}

#[derive(Deserialize)]
pub struct ResetPasswordForm {
    csrf: String,
    password: String,
    password2: String,
}

pub async fn account_reset_password(
    State(st): State<St>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    AxumPath(account_id): AxumPath<i64>,
    Form(f): Form<ResetPasswordForm>,
) -> Response {
    let Ok(Some(player)) = current_player(&st, &headers).await else {
        return Redirect::to("/conta").into_response();
    };
    if !player.csrf_ok(&f.csrf) {
        return portal_error(
            &st,
            StatusCode::FORBIDDEN,
            Some(&player),
            "Formulário vencido",
            "Recarregue a página Minha Conta e tente novamente.",
        );
    }

    let accounts = portal::list_user_game_accounts(&st.pool, player.web_user_id)
        .await
        .unwrap_or_default();
    let fail = |code: StatusCode, msg: &str| {
        let empty_market = HashMap::new();
        (
            code,
            render_account_page(
                &st,
                &player,
                &accounts,
                &empty_market,
                AccountFlash {
                    created_id: None,
                    password_notice: None,
                    error: Some(msg.to_string()),
                },
            ),
        )
            .into_response()
    };

    if !st.allow_custom(format!("web_reset {ip}"), RESET_TRIES_15M, Duration::from_secs(15 * 60)) {
        return fail(
            StatusCode::TOO_MANY_REQUESTS,
            "Muitas tentativas de troca de senha. Aguarde alguns minutos.",
        );
    }
    if f.password != f.password2 {
        return fail(StatusCode::BAD_REQUEST, "As novas senhas informadas não são iguais.");
    }

    match portal::reset_game_password(
        &st.pool,
        player.web_user_id,
        &player.email,
        account_id,
        f.password.as_bytes(),
    )
    .await
    {
        Ok(ResetPasswordOutcome::Updated { online }) => {
            tracing::info!(%ip, web_user_id = player.web_user_id, account_id, "senha do jogo redefinida no portal");
            let flag = if online { "online" } else { "ok" };
            Redirect::to(&format!("/conta?senha={flag}")).into_response()
        }
        Ok(ResetPasswordOutcome::InvalidPassword) => fail(
            StatusCode::BAD_REQUEST,
            "Nova senha inválida: use de 6 a 15 caracteres padrão.",
        ),
        Ok(ResetPasswordOutcome::NotFound) => fail(
            StatusCode::NOT_FOUND,
            "Conta de jogo não encontrada na sua Conta Mestre.",
        ),
        Err(e) => {
            tracing::error!("erro ao redefinir senha: {e}");
            portal_error(
                &st,
                StatusCode::INTERNAL_SERVER_ERROR,
                Some(&player),
                "Erro interno",
                "Não foi possível atualizar a senha agora.",
            )
        }
    }
}

#[derive(Deserialize)]
pub struct LogoutForm {
    csrf: String,
}

pub async fn account_logout(State(st): State<St>, headers: HeaderMap, Form(f): Form<LogoutForm>) -> Response {
    let Ok(Some(player)) = current_player(&st, &headers).await else {
        return Redirect::to("/").into_response();
    };
    if !player.csrf_ok(&f.csrf) {
        return portal_error(
            &st,
            StatusCode::FORBIDDEN,
            Some(&player),
            "Formulário vencido",
            "Recarregue a página e tente sair novamente.",
        );
    }
    let _ = portal::web_session_delete(&st.pool, &player.token).await;
    let clear = st
        .portal
        .config
        .format_cookie(st.portal.config.user_cookie_name(), "", 0);
    ([(header::SET_COOKIE, clear)], Redirect::to("/")).into_response()
}

// ---------------------------------------------------------------- APIs públicas JSON

pub async fn api_public_status(State(st): State<St>) -> Response {
    let status = get_server_status(&st).await;
    let body = serde_json::to_string(&status).unwrap_or_else(|_| "{}".to_string());
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CACHE_CONTROL, "public, max-age=15"),
        ],
        body,
    )
        .into_response()
}

#[derive(Serialize)]
struct MeResponse {
    authenticated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    display_name: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    accounts: Vec<String>,
}

pub async fn api_public_me(State(st): State<St>, headers: HeaderMap) -> Response {
    let resp = match current_player(&st, &headers).await {
        Ok(Some(player)) => {
            let names = portal::list_user_game_accounts(&st.pool, player.web_user_id)
                .await
                .unwrap_or_default()
                .into_iter()
                .map(|a| a.name)
                .collect();
            MeResponse {
                authenticated: true,
                display_name: Some(player.display_name),
                accounts: names,
            }
        }
        _ => MeResponse {
            authenticated: false,
            display_name: None,
            accounts: Vec::new(),
        },
    };
    let body = serde_json::to_string(&resp).unwrap_or_else(|_| "{\"authenticated\":false}".to_string());
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

// ---------------------------------------------------------------- Privacidade e Termos

pub async fn privacy_page(State(st): State<St>, headers: HeaderMap) -> Response {
    let player = current_player(&st, &headers).await.ok().flatten();
    portal_layout(
        "Política de Privacidade",
        "privacidade",
        player.as_ref(),
        st.portal.config.discord_invite_url.as_deref(),
        false,
        html! {
            div.page-head {
                div {
                    h1 { "Política de Privacidade" }
                    p { "Última atualização: dezembro de 2026 · derust.noskan.org" }
                }
            }
            div.card.prose {
                h2 { "1. Quais dados coletamos" }
                p {
                    "O Derust WYD coleta apenas o mínimo estritamente necessário para autenticar sua Conta Mestre, criar e proteger suas contas de jogo e evitar abusos:"
                }
                ul {
                    li { strong { "Login com Google (OAuth 2.0): " } "identificador único da conta Google (sub), endereço de e-mail verificado e nome de exibição." }
                    li { strong { "Contas de jogo: " } "ID escolhido para o jogo, hash criptográfico (Argon2id) da senha de login e da senha numérica, além do progresso dos seus personagens e histórico de segurança de itens." }
                    li { strong { "Segurança e operação: " } "endereço IP em logs temporários de acesso/rate-limit e validação anti-bot via Cloudflare Turnstile na criação de contas." }
                }

                h2 { "2. Como usamos esses dados" }
                ul {
                    li { "Identificar o titular da Conta Mestre para criar até " (st.portal.config.max_game_accounts) " contas de jogo e permitir a redefinição de senha sem depender de terceiros." }
                    li { "Prevenir criação automatizada de contas (bots), fraudes, duplicação de itens e ataques de força bruta." }
                    li { "Exibir informações públicas do jogo, como o ranking de personagens (apenas nome do personagem, classe, evolução e nível — seu e-mail Google nunca é exibido publicamente)." }
                }

                h2 { "3. Cookies e armazenamento local" }
                p {
                    "Usamos apenas cookies estritamente essenciais de autenticação (HttpOnly, Secure e SameSite=Lax) para manter sua sessão no portal, além de armazenamento local no navegador (OPFS e Cache API) exclusivamente para salvar arquivos gráficos do cliente e preferências de áudio/interface do jogo."
                }

                h2 { "4. Compartilhamento com terceiros" }
                p {
                    "Não vendemos, alugamos nem compartilhamos seus dados pessoais para fins publicitários. Serviços externos são acionados apenas quando você interage com eles: Google (autenticação OAuth) e Cloudflare Turnstile (verificação anti-bot no cadastro)."
                }

                h2 { "5. Retenção e exclusão de dados" }
                p {
                    "Você pode encerrar sua sessão a qualquer momento em Minha Conta e solicitar a exclusão da sua Conta Mestre e dos dados associados entrando em contato com a administração pelo e-mail de suporte informado na tela de login do Google."
                }
            }
        },
    )
    .into_response()
}

pub async fn terms_page(State(st): State<St>, headers: HeaderMap) -> Response {
    let player = current_player(&st, &headers).await.ok().flatten();
    portal_layout(
        "Termos de Uso",
        "termos",
        player.as_ref(),
        st.portal.config.discord_invite_url.as_deref(),
        false,
        html! {
            div.page-head {
                div {
                    h1 { "Termos de Uso" }
                    p { "Regras gerais de uso do portal e do servidor · derust.noskan.org" }
                }
            }
            div.card.prose {
                h2 { "1. Conta Mestre e contas de jogo" }
                p {
                    "Cada Conta Mestre Google pode manter até " (st.portal.config.max_game_accounts) " contas de jogo vinculadas. Você é responsável pela guarda das credenciais do seu login Google, das senhas das contas de jogo e da senha numérica definida dentro do jogo."
                }

                h2 { "2. Conduta e jogo limpo" }
                ul {
                    li { "É proibido explorar bugs, duplicar itens, usar cheats/macros ilícitos, automatizar criação de contas ou tentar sobrecarregar o servidor." }
                    li { "Contas envolvidas em abuso ou violação de regras podem ser bloqueadas temporária ou permanentemente pela equipe de moderação (GM), com registro em auditoria." }
                }

                h2 { "3. Disponibilidade do serviço" }
                p {
                    "O Derust WYD é um servidor comunitário/experimental oferecido no estado em que se encontra, podendo passar por manutenções programadas, atualizações do cliente WebGPU e ajustes de balanceamento."
                }

                h2 { "4. Privacidade" }
                p {
                    "O tratamento de dados pessoais segue nossa "
                    a href="/privacidade" { "Política de Privacidade" }
                    "."
                }
            }
        },
    )
    .into_response()
}
