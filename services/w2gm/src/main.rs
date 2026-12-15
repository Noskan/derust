//! w2gm: o painel de GM e o bot do Discord (docs/GM.md).

use std::io::BufRead;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use poise::serenity_prelude as serenity;
use sqlx::PgPool;

use w2gm::oauth::GoogleOAuthConfig;
use w2gm::portal::PortalConfig;
use w2gm::turnstile::TurnstileConfig;
use w2gm::{bot, gmauth, web};

/// A última migração do w2db exigida pelo w2gm (`0003_market.sql`).
const NEEDS_MIGRATION: i64 = 3;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// postgres://... (ou a variável DATABASE_URL)
    #[arg(long, env = "DATABASE_URL", global = true, hide_env_values = true)]
    database_url: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Serve o painel e o cadastro (atrás do proxy HTTPS) e, com o token, roda o bot do Discord.
    Serve {
        #[arg(long, env = "W2GM_LISTEN", default_value = "127.0.0.1:8730")]
        listen: SocketAddr,
        /// Endereço público do site, para os links do /registrar (https://...).
        #[arg(long, env = "W2GM_PUBLIC_URL")]
        public_url: String,
        /// Arquivo com o token do bot (primeira linha). Sem ele, só o site.
        #[arg(long, env = "W2GM_DISCORD_TOKEN_FILE")]
        discord_token_file: Option<PathBuf>,
        /// Id do servidor do Discord onde os comandos são registrados.
        #[arg(long, env = "W2GM_DISCORD_GUILD")]
        discord_guild: Option<u64>,
        /// Id do cargo que pode usar o /convite.
        #[arg(long, env = "W2GM_DISCORD_GM_ROLE")]
        discord_gm_role: Option<u64>,
        /// Arquivo com o URL do webhook do Discord para postar relatos do /bug.
        #[arg(long, env = "W2DB_DISCORD_WEBHOOK_FILE")]
        discord_bugs_webhook_file: Option<PathBuf>,
        /// Intervalo em segundos para consultar a fila de relatos do /bug (útil em testes).
        #[arg(long, hide = true, default_value_t = w2db::discord::POLL.as_secs())]
        discord_poll_secs: u64,
        /// Client ID OAuth 2.0 do Google para a Conta Mestre web.
        #[arg(long, env = "W2GM_GOOGLE_CLIENT_ID")]
        google_client_id: Option<String>,
        /// Arquivo (modo 0600) com o Client Secret OAuth 2.0 do Google.
        #[arg(long, env = "W2GM_GOOGLE_CLIENT_SECRET_FILE")]
        google_client_secret_file: Option<PathBuf>,
        /// Sitekey pública do Cloudflare Turnstile (proteção do cadastro de contas de jogo).
        #[arg(long, env = "W2GM_TURNSTILE_SITEKEY")]
        turnstile_sitekey: Option<String>,
        /// Arquivo (modo 0600) com a chave secreta do Cloudflare Turnstile.
        #[arg(long, env = "W2GM_TURNSTILE_SECRET_FILE")]
        turnstile_secret_file: Option<PathBuf>,
        /// Hostnames permitidos no retorno do Turnstile siteverify (separados por vírgula).
        #[arg(long, env = "W2GM_TURNSTILE_HOSTNAMES")]
        turnstile_hostnames: Option<String>,
        /// Limite máximo de contas de jogo (IDs WYD) por Conta Mestre Google.
        #[arg(long, env = "W2GM_MAX_GAME_ACCOUNTS_PER_USER", default_value_t = w2db::portal::DEFAULT_MAX_GAME_ACCOUNTS)]
        max_game_accounts: i64,
        /// Caminho do arquivo de status gravado pelo DBSrv (ex.: /srv/derust/Common/status/serv00.htm).
        #[arg(long, env = "W2GM_STATUS_FILE")]
        status_file: Option<PathBuf>,
        /// Link de convite opcional do servidor Discord exibido no rodapé do portal.
        #[arg(long, env = "W2GM_DISCORD_INVITE_URL")]
        discord_invite_url: Option<String>,
        /// Caminho do ItemList.bin (ou itemlist.csv) para exibir nomes de itens no /mercado.
        #[arg(long, env = "W2GM_ITEMLIST_FILE")]
        itemlist_file: Option<PathBuf>,
    },
    /// Cria a conta de GM (ou troca senha e TOTP de uma que existe). A senha vem na primeira linha
    /// da entrada; imprime o endereço otpauth:// para o aplicativo autenticador.
    GmAdd { name: String },
    /// Desativa a conta de GM e derruba as sessões dela.
    GmDisable { name: String },
}

async fn connect(url: Option<String>) -> anyhow::Result<PgPool> {
    let url = url.context("falta DATABASE_URL (ou --database-url)")?;
    let pool = w2db::store::connect_pool(&url, 5)
        .await
        .context("conectando ao Postgres")?;
    let applied: Option<i64> = sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
        .fetch_one(&pool)
        .await
        .context("lendo as migrações (rode w2db migrate)")?;
    if applied.unwrap_or(0) < NEEDS_MIGRATION {
        bail!("o banco está sem a migração {NEEDS_MIGRATION} do w2db: rode w2db migrate");
    }
    Ok(pool)
}

fn first_line(path: &Path) -> anyhow::Result<String> {
    let text = std::fs::read_to_string(path).with_context(|| format!("lendo {}", path.display()))?;
    let line = text.lines().next().unwrap_or("").trim().to_string();
    if line.is_empty() {
        bail!("{} está vazio", path.display());
    }
    Ok(line)
}

fn extract_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host = authority.split(':').next()?.trim();
    (!host.is_empty()).then(|| host.to_string())
}

async fn shutdown() {
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM");
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,serenity=warn,tracing::span=warn".into()),
        )
        .init();
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Serve {
            listen,
            public_url,
            discord_token_file,
            discord_guild,
            discord_gm_role,
            discord_bugs_webhook_file,
            discord_poll_secs,
            google_client_id,
            google_client_secret_file,
            turnstile_sitekey,
            turnstile_secret_file,
            turnstile_hostnames,
            max_game_accounts,
            status_file,
            discord_invite_url,
            itemlist_file,
        } => {
            let is_local_http =
                public_url.starts_with("http://127.0.0.1") || public_url.starts_with("http://localhost");
            if !public_url.starts_with("https://") && !is_local_http {
                bail!("--public-url precisa ser https:// (ou http://127.0.0.1 / http://localhost em dev)");
            }

            let google = match (google_client_id, google_client_secret_file) {
                (Some(id), Some(secret_file)) => {
                    let id = id.trim().to_string();
                    if id.is_empty() {
                        bail!("W2GM_GOOGLE_CLIENT_ID está vazio");
                    }
                    let secret = first_line(&secret_file)?;
                    tracing::info!(
                        "Google OAuth ativo (callback: {}/auth/google/callback)",
                        public_url.trim_end_matches('/')
                    );
                    Some(GoogleOAuthConfig::google(id, secret, &public_url))
                }
                (None, None) => {
                    tracing::warn!(
                        "Google OAuth não configurado: /conta exibirá aviso até configurar W2GM_GOOGLE_CLIENT_ID e W2GM_GOOGLE_CLIENT_SECRET_FILE"
                    );
                    None
                }
                _ => bail!("configure ambos W2GM_GOOGLE_CLIENT_ID e W2GM_GOOGLE_CLIENT_SECRET_FILE"),
            };

            let turnstile = match (turnstile_sitekey, turnstile_secret_file) {
                (Some(sitekey), Some(secret_file)) => {
                    let sitekey = sitekey.trim().to_string();
                    if sitekey.is_empty() {
                        bail!("W2GM_TURNSTILE_SITEKEY está vazio");
                    }
                    let secret = first_line(&secret_file)?;
                    let hostnames: Vec<String> = match turnstile_hostnames {
                        Some(raw) => raw
                            .split(',')
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_string)
                            .collect(),
                        None => extract_host(&public_url).into_iter().collect(),
                    };
                    if hostnames.is_empty() {
                        bail!("W2GM_TURNSTILE_HOSTNAMES precisa de ao menos um hostname");
                    }
                    if !is_local_http
                        && hostnames
                            .iter()
                            .any(|h| h.eq_ignore_ascii_case("localhost") || h == "127.0.0.1")
                    {
                        bail!("produção (https://) não pode incluir localhost/127.0.0.1 em W2GM_TURNSTILE_HOSTNAMES");
                    }
                    tracing::info!("Cloudflare Turnstile ativo (hostnames: {:?})", hostnames);
                    Some(TurnstileConfig::cloudflare(sitekey, secret, hostnames))
                }
                (None, None) => {
                    tracing::warn!(
                        "Cloudflare Turnstile não configurado (defina W2GM_TURNSTILE_SITEKEY e W2GM_TURNSTILE_SECRET_FILE)"
                    );
                    None
                }
                _ => bail!("configure ambos W2GM_TURNSTILE_SITEKEY e W2GM_TURNSTILE_SECRET_FILE"),
            };

            let portal_cfg = PortalConfig {
                public_url: public_url.clone(),
                google,
                turnstile,
                max_game_accounts: max_game_accounts.max(1),
                status_file,
                discord_invite_url: discord_invite_url
                    .map(|s| s.trim().to_string())
                    .filter(|s| s.starts_with("https://")),
                itemlist_file,
                allow_insecure_cookies: is_local_http,
            };

            let pool = connect(cli.database_url).await?;
            let listener = tokio::net::TcpListener::bind(listen)
                .await
                .with_context(|| format!("abrindo {listen}"))?;
            tracing::info!("w2gm em http://{listen} (público: {public_url})");

            if let Some(webhook_file) = discord_bugs_webhook_file {
                let url = w2db::discord::read_url(&webhook_file)?;
                let webhook = w2db::discord::Webhook::new(url)?;
                let poll = Duration::from_secs(discord_poll_secs.max(1));
                tracing::info!("worker /bug do Discord ativo (poll={}s)", poll.as_secs());
                tokio::spawn(webhook.run(pool.clone(), poll));
            }

            let bot = match discord_token_file {
                Some(file) => {
                    let (Some(guild), Some(role)) = (discord_guild, discord_gm_role) else {
                        bail!("o bot precisa de --discord-guild e --discord-gm-role");
                    };
                    let token = first_line(&file)?;
                    let data = bot::Data {
                        pool: pool.clone(),
                        public_url: public_url.clone(),
                        gm_role: serenity::RoleId::new(role),
                    };
                    Some(tokio::spawn(bot::run(token, serenity::GuildId::new(guild), data)))
                }
                None => {
                    tracing::info!("sem --discord-token-file: o bot do Discord não roda");
                    None
                }
            };

            let state = web::AppState::with_portal(pool, portal_cfg);
            state.portal.spawn_discord_invite_refresher();
            let app = web::router(state);
            let server = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>())
                .with_graceful_shutdown(shutdown());
            match bot {
                // O bot caiu de vez (token errado, por exemplo): o processo sai e o systemd avisa.
                Some(bot) => tokio::select! {
                    r = server => r?,
                    r = bot => {
                        r??;
                        bail!("o bot do Discord parou");
                    }
                },
                None => server.await?,
            }
            Ok(())
        }
        Cmd::GmAdd { name } => {
            let pool = connect(cli.database_url).await?;
            let mut password = String::new();
            // A senha vem pela entrada padrão (num pipe, para não ficar no histórico nem no ps).
            if std::io::stdin().lock().read_line(&mut password)? == 0 {
                bail!("nenhuma senha chegou pela entrada padrão: passe-a num pipe (docs/GM.md)");
            }
            let password = password.trim_end_matches(['\r', '\n']);
            let secret = gmauth::add_gm(&pool, &name, password).await?;
            println!("Conta de GM {name} pronta. Cadastre no aplicativo autenticador:");
            println!("{}", gmauth::otpauth_uri(&name, &secret));
            println!(
                "(ou o segredo {} à mão: TOTP, SHA-1, 6 dígitos, 30 s)",
                data_encoding::BASE32_NOPAD.encode(&secret)
            );
            Ok(())
        }
        Cmd::GmDisable { name } => {
            let pool = connect(cli.database_url).await?;
            if !w2db::admin::gm_disable(&pool, &name).await? {
                bail!("não existe conta de GM {name}");
            }
            println!("Conta de GM {name} desativada.");
            Ok(())
        }
    }
}
