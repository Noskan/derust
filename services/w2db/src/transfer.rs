//! Importação, exportação e recuperação de `w2db_pending/*.json`.

use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use sqlx::PgPool;

use crate::model::PendingAccountFile;
use crate::store::{self, RecoverOutcome, SaveMode};
use crate::{auth, legacy};

/// Importa uma conta lida do arquivo legado de 8640 bytes. Devolve `(personagens, itens)`.
pub async fn import_file(pool: &PgPool, bytes: &[u8]) -> anyhow::Result<(usize, usize)> {
    let (acc, secrets) = legacy::decode(bytes)?;
    if !store::valid_name(&acc.name) {
        bail!("nome de conta inválido");
    }
    let password = auth::hash_async(secrets.password).await?;
    let numeric = match secrets.numeric {
        Some(n) => Some(auth::hash_async(n).await?),
        None => None,
    };
    let mut tx = pool.begin().await?;
    let Some(id) = store::create_account(&mut tx, &acc.name, &password, numeric.as_deref(), None).await? else {
        bail!("a conta já existe no banco");
    };
    match store::save_account(&mut tx, id, &acc, &[], "importação", false, SaveMode::Import).await? {
        store::SaveOutcome::Saved(_) => {}
        store::SaveOutcome::NameTaken => bail!("nome de personagem já existe em outra conta"),
        store::SaveOutcome::VersionConflict(_) => unreachable!("a importação não confere versão"),
    }
    tx.commit().await?;
    let items = acc.cargo.len()
        + acc
            .characters
            .iter()
            .map(|c| c.equip.len() + c.carry.len())
            .sum::<usize>();
    Ok((acc.characters.len(), items))
}

pub async fn import_dir(pool: &PgPool, run_dir: &Path) -> anyhow::Result<ImportReport> {
    let root = run_dir.join("account");
    let mut files = Vec::new();
    for dir in std::fs::read_dir(&root).with_context(|| format!("lendo {}", root.display()))? {
        let dir = dir?.path();
        if dir.is_dir() {
            for f in std::fs::read_dir(&dir)? {
                let f = f?.path();
                if f.is_file() {
                    files.push(f);
                }
            }
        }
    }
    files.sort();
    let (mut ok, mut chars, mut items, mut failed) = (0, 0, 0, 0);
    for f in &files {
        let bytes = std::fs::read(f)?;
        match import_file(pool, &bytes).await {
            Ok((c, i)) => {
                ok += 1;
                chars += c;
                items += i;
            }
            Err(e) => {
                failed += 1;
                eprintln!("{}: {e:#}", f.display());
            }
        }
    }
    Ok(ImportReport {
        accounts: ok,
        characters: chars,
        items,
        failed,
    })
}

pub struct ImportReport {
    pub accounts: usize,
    pub characters: usize,
    pub items: usize,
    pub failed: usize,
}

impl std::fmt::Display for ImportReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} conta(s) importada(s), {} personagem(ns), {} item(ns); {} com erro",
            self.accounts, self.characters, self.items, self.failed
        )
    }
}

pub async fn export_dir(pool: &PgPool, out: &Path, only: Option<&str>) -> anyhow::Result<usize> {
    let names = match only {
        Some(n) => vec![n.to_string()],
        None => store::all_account_names(pool).await?,
    };
    for name in &names {
        let bytes = legacy::string_to_cp1252(name)?;
        let id = store::account_id(pool, &bytes)
            .await?
            .with_context(|| format!("conta {name} não existe"))?;
        let acc = store::load_account_pool(pool, id).await?;
        let file = legacy::encode(&acc)?;
        let upper = legacy::name_key(&acc.name);
        let dir = out.join("account").join(legacy::first_key(&upper)?);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join(legacy::cp1252_to_string(&upper)), &file)?;
        for c in &acc.characters {
            let key = legacy::name_key(&c.name);
            let dir = out.join("char").join(legacy::first_key(&key)?);
            std::fs::create_dir_all(&dir)?;
            let mut index = [0u8; 16];
            index[..acc.name.len()].copy_from_slice(&acc.name);
            std::fs::write(dir.join(legacy::cp1252_to_string(&key)), index)?;
        }
    }
    Ok(names.len())
}

pub struct RecoverBatchReport {
    pub applied: usize,
    pub would_apply: usize,
    pub failed: usize,
}

/// Reconcilia um arquivo `w2db_pending/<CONTA>.json` ou todos os `.json` de um diretório.
pub async fn recover_pending_path(
    pool: &PgPool,
    target: &Path,
    dry_run: bool,
    force_version: bool,
    remove_applied: bool,
) -> anyhow::Result<RecoverBatchReport> {
    let mut files: Vec<PathBuf> = Vec::new();
    if target.is_file() {
        files.push(target.to_path_buf());
    } else if target.is_dir() {
        for entry in std::fs::read_dir(target).with_context(|| format!("lendo {}", target.display()))? {
            let p = entry?.path();
            if p.is_file() && p.extension().and_then(|e| e.to_str()) == Some("json") {
                files.push(p);
            }
        }
        files.sort();
    } else {
        bail!("caminho inexistente: {}", target.display());
    }

    let mut report = RecoverBatchReport {
        applied: 0,
        would_apply: 0,
        failed: 0,
    };
    for path in files {
        let raw = std::fs::read_to_string(&path).with_context(|| format!("lendo {}", path.display()))?;
        let pending: PendingAccountFile =
            serde_json::from_str(&raw).with_context(|| format!("JSON inválido em {}", path.display()))?;
        let acc_name = legacy::cp1252_to_string(&pending.account.name);
        match store::recover_pending_account(pool, &pending, dry_run, force_version).await? {
            RecoverOutcome::WouldApply {
                current_version,
                characters,
                items,
            } => {
                println!(
                    "[dry-run] {acc_name} ({}): aplicaria sobre versão {current_version} ({characters} chars, {items} itens, gravado em {})",
                    path.display(),
                    pending.saved_at
                );
                report.would_apply += 1;
            }
            RecoverOutcome::Applied {
                new_version,
                assigned,
                dupe_suspects,
            } => {
                println!(
                    "ok: {acc_name} -> versão {new_version} ({assigned} serial(is) atribuído(s), {dupe_suspects} suspeita(s) de dupe)"
                );
                if remove_applied {
                    let _ = std::fs::remove_file(&path);
                }
                report.applied += 1;
            }
            RecoverOutcome::NoAccount => {
                eprintln!("ERRO: {acc_name}: conta não existe no banco");
                report.failed += 1;
            }
            RecoverOutcome::Online => {
                eprintln!("ERRO: {acc_name}: conta está online no DBSrv (desconecte antes de recuperar)");
                report.failed += 1;
            }
            RecoverOutcome::VersionMismatch { current, expected } => {
                eprintln!(
                    "ERRO: {acc_name}: conflito de versão (banco={current}, arquivo={expected}; use --force-version após conferir)"
                );
                report.failed += 1;
            }
            RecoverOutcome::NameTaken => {
                eprintln!("ERRO: {acc_name}: nome de personagem em uso por outra conta");
                report.failed += 1;
            }
        }
    }
    Ok(report)
}
