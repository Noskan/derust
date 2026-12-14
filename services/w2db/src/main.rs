//! CLI operacional do `w2db`: migrações, conferência de backup, importação/exportação legada,
//! criação de convites, recuperação de `w2db_pending` e manutenção periódica (`prune`).
//!
//! Em runtime, a persistência roda embutida diretamente no `DBSrv` e no `w2gm` sobre o `PgPool`.

#![forbid(unsafe_code)]

use std::path::PathBuf;

use anyhow::{Context, bail};
use clap::{Parser, Subcommand};
use sqlx::PgPool;

use w2db::{auth, check, metrics, store, transfer};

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
    /// Aplica as migrações SQL embutidas.
    Migrate,
    /// Importa contas de um diretório legado DBSRV/Run (`account/<letra>/<CONTA>`).
    Import { run_dir: PathBuf },
    /// Exporta contas do banco para o formato legado (`account/` e `char/`).
    Export {
        out_dir: PathBuf,
        /// Exporta apenas esta conta.
        #[arg(long)]
        account: Option<String>,
    },
    /// Cria um código de convite para um id do Discord.
    Invite { discord_id: String },
    /// Confere integridade do banco (ex.: pós-restauração). Só lê; sai com 1 se achar problema.
    Check,
    /// Imprime um snapshot único das métricas Prometheus do banco (`w2db_wal_*`, `w2db_database_up`).
    Metrics,
    /// Reconcilia um arquivo ou diretório `w2db_pending/*.json` no Postgres, preservando senhas e bans.
    RecoverPending {
        /// Arquivo `.json` individual ou diretório `w2db_pending`.
        path: PathBuf,
        /// Apenas simula e valida sem gravar no banco.
        #[arg(long)]
        dry_run: bool,
        /// Ignora divergência entre `base_version` do arquivo e a versão atual da conta no banco.
        #[arg(long)]
        force_version: bool,
        /// Remove o arquivo `.json` após aplicação bem-sucedida.
        #[arg(long)]
        remove: bool,
    },
    /// Expurga itens órfãos (`container = 0`) antigos e links de registro expirados.
    Prune {
        /// Retenção em dias para itens órfãos (`container = 0`, padrão: 7).
        #[arg(long, default_value_t = store::DEFAULT_ORPHAN_TTL_DAYS)]
        orphan_days: i64,
    },
}

async fn connect(url: Option<String>) -> anyhow::Result<PgPool> {
    let url = url.context("falta --database-url ou DATABASE_URL")?;
    Ok(store::connect_pool(&url, 8).await?)
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let cli = Cli::parse();
    let pool = connect(cli.database_url).await?;
    match cli.cmd {
        Cmd::Check => {
            let r = check::run(&pool).await?;
            println!("{r}");
            if !r.problems.is_empty() {
                std::process::exit(1);
            }
            Ok(())
        }
        Cmd::Metrics => {
            print!("{}", metrics::METRICS.render(&pool).await);
            Ok(())
        }
        Cmd::Migrate => {
            store::migrate(&pool).await?;
            println!("migrações aplicadas");
            Ok(())
        }
        Cmd::Import { run_dir } => {
            let r = transfer::import_dir(&pool, &run_dir).await?;
            println!("{r}");
            if r.failed > 0 {
                bail!("{} conta(s) não importada(s)", r.failed);
            }
            Ok(())
        }
        Cmd::Export { out_dir, account } => {
            let n = transfer::export_dir(&pool, &out_dir, account.as_deref()).await?;
            println!("{n} conta(s) exportada(s) para {}", out_dir.display());
            Ok(())
        }
        Cmd::Invite { discord_id } => {
            let code = auth::invite_code()?;
            store::create_invite(&pool, &code, &discord_id).await?;
            println!("{code}");
            Ok(())
        }
        Cmd::RecoverPending {
            path,
            dry_run,
            force_version,
            remove,
        } => {
            let r = transfer::recover_pending_path(&pool, &path, dry_run, force_version, remove).await?;
            if dry_run {
                println!(
                    "dry-run concluído: {} aplicável(is), {} com erro",
                    r.would_apply, r.failed
                );
            } else {
                println!(
                    "recuperação concluída: {} aplicada(s), {} com erro",
                    r.applied, r.failed
                );
            }
            if r.failed > 0 {
                std::process::exit(1);
            }
            Ok(())
        }
        Cmd::Prune { orphan_days } => {
            let r = store::prune_maintenance(&pool, orphan_days).await?;
            println!(
                "prune concluído: {} item(ns) órfão(s) e {} registro(s) expirado(s) removidos",
                r.deleted_orphans, r.deleted_registrations
            );
            Ok(())
        }
    }
}
