//! Montagem do que vai para `/srv/derust/update` na VPS: `manifest.txt` e `objects/<sha256>.gz`.
//!
//! Os objetos são endereçados pelo conteúdo, então a publicação é: enviar os objetos novos e só
//! depois trocar o manifest. Quem estiver baixando com o manifest antigo continua achando os
//! objetos dele.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use flate2::Compression;
use flate2::write::GzEncoder;

use crate::manifest::{self, Digest, Entry, Kind, LAUNCHER_EXE, Manifest};
use crate::update::hash_file;

/// Arquivos que o jogador muda: só são baixados quando faltam. O Mixlist.bin não entra: o cliente
/// nunca o grava, e as receitas do painel vêm da camada (tools/global_client_data.py).
pub const DEFAULT_KEEP: &[&str] = &["Config.bin"];

pub struct Options<'a> {
    pub version: String,
    /// Manifest publicado antes: o que saiu dele vira `D`.
    pub previous: Option<&'a Manifest>,
    /// Caminhos a apagar nos jogadores mesmo que nenhum manifest os tenha listado.
    pub delete: Vec<String>,
    pub keep: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Summary {
    pub files: usize,
    pub bytes: u64,
    pub new_objects: usize,
    pub new_object_bytes: u64,
    pub deleted: usize,
    /// Arquivos deixados de fora (nome fora do que o manifest aceita).
    pub skipped: Vec<String>,
}

fn walk(base: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        if e.file_type()?.is_dir() {
            walk(base, &p, out)?;
        } else {
            out.push(p.strip_prefix(base).unwrap().to_path_buf());
        }
    }
    Ok(())
}

fn rel_string(p: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = p.components().map(|c| c.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

/// Grava `objects/<sha>.gz` em `out` se ainda não existir. Devolve o tamanho gravado, ou 0.
fn store_object(out: &Path, src: &Path, sha: &Digest) -> io::Result<u64> {
    let dest = out.join(manifest::object_path(sha));
    if dest.exists() {
        return Ok(0);
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension("gz.tmp");
    let mut enc = GzEncoder::new(fs::File::create(&tmp)?, Compression::best());
    io::copy(&mut fs::File::open(src)?, &mut enc)?;
    enc.finish()?.sync_all()?;
    fs::rename(&tmp, &dest)?;
    Ok(fs::metadata(&dest)?.len())
}

/// Monta o manifest de `src` (a pasta do pacote) em `out`, com os objetos que faltam.
pub fn build(src: &Path, out: &Path, opt: &Options) -> io::Result<(Manifest, Summary)> {
    let mut files = Vec::new();
    walk(src, src, &mut files)?;
    files.sort();
    let keep: HashSet<String> = opt.keep.iter().map(|k| k.to_ascii_lowercase()).collect();

    let mut m = Manifest {
        version: opt.version.clone(),
        ..Manifest::default()
    };
    let mut sum = Summary::default();
    for rel in files {
        let path = src.join(&rel);
        let Some(name) = rel_string(&rel) else {
            sum.skipped.push(rel.display().to_string());
            continue;
        };
        let sha = hash_file(&path)?;
        let size = fs::metadata(&path)?.len();
        let stored = store_object(out, &path, &sha)?;
        if stored > 0 {
            sum.new_objects += 1;
            sum.new_object_bytes += stored;
        }
        if name.eq_ignore_ascii_case(LAUNCHER_EXE) {
            m.launcher = Some((sha, size));
            continue;
        }
        if manifest::check_path(&name).is_err() {
            sum.skipped.push(name);
            continue;
        }
        let kind = if keep.contains(&name.to_ascii_lowercase()) {
            Kind::Keep
        } else {
            Kind::File
        };
        sum.files += 1;
        sum.bytes += size;
        m.entries.push(Entry {
            kind,
            sha256: sha,
            size,
            path: name,
        });
    }

    // O que saiu desde o manifest anterior (e o que já tinha saído) continua sendo apagado,
    // para quem pular publicações.
    let present: HashSet<String> = m.entries.iter().map(|e| e.path.to_ascii_lowercase()).collect();
    let mut deleted = BTreeMap::new();
    let previous = opt.previous.into_iter().flat_map(|p| {
        p.entries
            .iter()
            .map(|e| e.path.clone())
            .chain(p.deleted.iter().cloned())
    });
    for d in previous.chain(opt.delete.iter().cloned()) {
        let key = d.to_ascii_lowercase();
        if !present.contains(&key) && manifest::check_path(&d).is_ok() {
            deleted.entry(key).or_insert(d);
        }
    }
    m.deleted = deleted.into_values().collect();
    sum.deleted = m.deleted.len();

    // O texto sai pelo parser, que confere o que foi montado.
    let text = m.render();
    Manifest::parse(&text).map_err(io::Error::other)?;
    let tmp = out.join("manifest.txt.tmp");
    fs::File::create(&tmp)?.write_all(text.as_bytes())?;
    fs::rename(tmp, out.join("manifest.txt"))?;
    Ok((m, sum))
}

/// Apaga de `out/objects` o que o `manifest.txt` de `out` não usa. Devolve quantos apagou.
pub fn prune(out: &Path) -> io::Result<usize> {
    let m = Manifest::parse(&fs::read_to_string(out.join("manifest.txt"))?).map_err(io::Error::other)?;
    let used: HashSet<String> = m
        .entries
        .iter()
        .map(|e| e.sha256)
        .chain(m.launcher.map(|l| l.0))
        .map(|d| format!("{d}.gz"))
        .collect();
    let mut n = 0;
    for e in fs::read_dir(out.join("objects"))? {
        let e = e?;
        if !used.contains(e.file_name().to_string_lossy().as_ref()) {
            fs::remove_file(e.path())?;
            n += 1;
        }
    }
    Ok(n)
}

/// Data UTC no formato `AAAA-MM-DDTHH:MM:SSZ`.
pub fn utc_now() -> String {
    utc(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs()))
}

/// `secs` (desde 1970-01-01 UTC) no formato `AAAA-MM-DDTHH:MM:SSZ`.
pub fn utc(secs: u64) -> String {
    let (days, rem) = (secs / 86400, secs % 86400);
    // Dias desde 1970-01-01 para data civil (Howard Hinnant, days_from_civil invertido).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(mo <= 2);
    format!(
        "{y:04}-{mo:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn utc() {
        assert_eq!(super::utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(super::utc(1795908645), "2026-11-28T23:30:45Z");
    }
}
