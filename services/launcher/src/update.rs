//! Atualização da pasta do jogo a partir do manifest.
//!
//! 1. Baixa o `manifest.txt`.
//! 2. Se o Launcher.exe publicado difere do que está rodando, baixa o novo, troca os dois de
//!    lugar (o Windows deixa renomear um .exe em uso) e devolve [`Outcome::Restart`].
//! 3. Confere cada arquivo: falta, tamanho diferente ou hash diferente vira download. O hash é
//!    guardado no `Launcher.idx` com o tamanho e a data, para não reler a pasta toda a cada vez.
//! 4. Baixa cada objeto num `.derust-tmp`, confere tamanho e SHA-256 e só então o põe no lugar.
//! 5. Apaga os arquivos que saíram do jogo (`D`).
//!
//! Arquivos que o manifest não cita (prints, logs) não são tocados.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::read::GzDecoder;
use sha2::{Digest as _, Sha256};

use crate::manifest::{self, Digest, Entry, Kind, Manifest, TMP_SUFFIX};

/// Onde o launcher busca o manifest e os objetos.
pub trait Fetch {
    /// Abre `rel` (relativo à URL do manifest) para leitura.
    fn open(&self, rel: &str) -> Result<Box<dyn Read + Send>, String>;
}

#[derive(Debug)]
pub enum Error {
    Network(String),
    Manifest(manifest::ManifestError),
    /// O objeto baixado não bate com o manifest (tamanho ou hash), mesmo depois das tentativas.
    Integrity(String),
    /// O arquivo não pôde ser trocado: em geral o jogo está aberto.
    Locked(String),
    Io(String, io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Network(e) => write!(f, "Sem conexão com o servidor de atualização: {e}"),
            Error::Manifest(e) => write!(f, "{e}"),
            Error::Integrity(p) => write!(f, "O arquivo baixado não confere: {p}"),
            Error::Locked(p) => write!(f, "Não foi possível trocar {p}; feche o jogo e tente de novo"),
            Error::Io(p, e) => write!(f, "{p}: {e}"),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Manifest,
    Checking,
    Downloading,
    Done,
}

#[derive(Clone, Debug)]
pub struct Progress {
    pub phase: Phase,
    /// Arquivo atual (no download) ou último conferido.
    pub file: String,
    pub files_done: usize,
    pub files_total: usize,
    pub bytes_done: u64,
    pub bytes_total: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A pasta está igual ao manifest.
    Updated {
        version: String,
        downloaded: usize,
        deleted: usize,
    },
    /// O Launcher.exe foi trocado: quem chamou tem que abrir o novo e sair.
    Restart,
}

const INDEX_MAGIC: &str = "derust-index 1";
const INDEX_FILE: &str = "Launcher.idx";
const MAX_MANIFEST: u64 = 32 << 20;
const ATTEMPTS: usize = 3;

/// Cache do hash de cada arquivo (`(tamanho, data em ns) -> sha256`) e da última versão concluída.
#[derive(Default)]
struct Index {
    version: Option<String>,
    files: HashMap<String, (u64, u128, Digest)>,
}

impl Index {
    fn load(dir: &Path) -> Index {
        let Ok(text) = fs::read_to_string(dir.join(INDEX_FILE)) else {
            return Index::default();
        };
        let mut lines = text.lines();
        if lines.next() != Some(INDEX_MAGIC) {
            return Index::default();
        }
        let mut version = None;
        let mut files = HashMap::new();
        for l in lines {
            if let Some(v) = l.strip_prefix("version ") {
                let v = v.trim();
                if !v.is_empty() {
                    version = Some(v.to_string());
                }
                continue;
            }
            let mut it = l.splitn(4, ' ');
            let (Some(sha), Some(size), Some(mtime), Some(path)) = (it.next(), it.next(), it.next(), it.next()) else {
                continue;
            };
            if let (Some(sha), Ok(size), Ok(mtime)) = (Digest::parse(sha), size.parse(), mtime.parse()) {
                files.insert(path.to_string(), (size, mtime, sha));
            }
        }
        Index { version, files }
    }

    fn save(&self, dir: &Path) -> io::Result<()> {
        let mut keys: Vec<_> = self.files.keys().collect();
        keys.sort();
        let mut s = format!("{INDEX_MAGIC}\n");
        if let Some(v) = &self.version {
            s += &format!("version {v}\n");
        }
        for k in keys {
            let (size, mtime, sha) = self.files[k];
            s += &format!("{sha} {size} {mtime} {k}\n");
        }
        let tmp = dir.join(format!("{INDEX_FILE}{TMP_SUFFIX}"));
        fs::write(&tmp, s)?;
        fs::rename(tmp, dir.join(INDEX_FILE))
    }
}

/// Última versão gravada em `Launcher.idx` (disponível mesmo sem conexão).
pub fn installed_version(dir: &Path) -> Option<String> {
    Index::load(dir).version
}

fn mtime_ns(meta: &fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos())
}

fn io_err(path: &Path) -> impl Fn(io::Error) -> Error + '_ {
    move |e| Error::Io(path.display().to_string(), e)
}

/// SHA-256 de um arquivo.
pub fn hash_file(path: &Path) -> io::Result<Digest> {
    let mut f = fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(Digest(h.finalize().into()))
}

fn tmp_path(target: &Path) -> PathBuf {
    let mut s = target.as_os_str().to_owned();
    s.push(TMP_SUFFIX);
    PathBuf::from(s)
}

/// Baixa o objeto `sha` em `dest`, conferindo tamanho e hash. `on_bytes` recebe os bytes
/// descompactados conforme chegam.
fn download_one(
    fetch: &dyn Fetch,
    sha: &Digest,
    size: u64,
    dest: &Path,
    on_bytes: &mut dyn FnMut(u64),
) -> Result<(), Error> {
    let mut last = String::new();
    for _ in 0..ATTEMPTS {
        let reader = match fetch.open(&manifest::object_path(sha)) {
            Ok(r) => r,
            Err(e) => {
                last = e;
                continue;
            }
        };
        let mut gz = GzDecoder::new(reader);
        let mut out = fs::File::create(dest).map_err(io_err(dest))?;
        let mut h = Sha256::new();
        let mut got = 0u64;
        let mut buf = vec![0u8; 256 << 10];
        let ok = loop {
            match gz.read(&mut buf) {
                Ok(0) => break true,
                Ok(n) => {
                    got += n as u64;
                    if got > size {
                        last = "maior que o esperado".into();
                        break false;
                    }
                    h.update(&buf[..n]);
                    out.write_all(&buf[..n]).map_err(io_err(dest))?;
                    on_bytes(n as u64);
                }
                Err(e) => {
                    last = e.to_string();
                    break false;
                }
            }
        };
        out.sync_all().map_err(io_err(dest))?;
        drop(out);
        if ok && got == size && Digest(h.finalize().into()) == *sha {
            return Ok(());
        }
        if ok {
            last = "tamanho ou hash diferente".into();
        }
        let _ = fs::remove_file(dest);
    }
    Err(Error::Integrity(format!("{} ({last})", dest.display())))
}

/// Põe `tmp` no lugar de `target` (substituindo).
fn replace(tmp: &Path, target: &Path, rel: &str) -> Result<(), Error> {
    fs::rename(tmp, target).map_err(|e| {
        let _ = fs::remove_file(tmp);
        // ERROR_SHARING_VIOLATION (32): o arquivo está aberto por outro processo.
        if e.kind() == io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) {
            Error::Locked(rel.to_string())
        } else {
            Error::Io(rel.to_string(), e)
        }
    })
}

/// Lê o manifest de `fetch`.
pub fn fetch_manifest(fetch: &dyn Fetch) -> Result<Manifest, Error> {
    let mut text = String::new();
    fetch
        .open("manifest.txt")
        .map_err(Error::Network)?
        .take(MAX_MANIFEST)
        .read_to_string(&mut text)
        .map_err(|e| Error::Network(e.to_string()))?;
    Manifest::parse(&text).map_err(Error::Manifest)
}

/// Atualiza `dir`. `self_exe` é o Launcher.exe em execução (para a troca de si mesmo); `None`
/// pula essa etapa.
pub fn run(
    dir: &Path,
    fetch: &dyn Fetch,
    self_exe: Option<&Path>,
    report: &mut dyn FnMut(&Progress),
) -> Result<Outcome, Error> {
    let mut p = Progress {
        phase: Phase::Manifest,
        file: String::new(),
        files_done: 0,
        files_total: 0,
        bytes_done: 0,
        bytes_total: 0,
    };
    report(&p);
    let m = fetch_manifest(fetch)?;

    if let (Some(exe), Some((sha, size))) = (self_exe, m.launcher)
        && hash_file(exe).map_err(io_err(exe))? != sha
    {
        let base = exe.parent().unwrap_or(dir);
        let new = base.join("Launcher.exe.new");
        let old = base.join("Launcher.exe.old");
        p.phase = Phase::Downloading;
        p.file = manifest::LAUNCHER_EXE.to_string();
        p.files_total = 1;
        p.bytes_total = size;
        report(&p);
        download_one(fetch, &sha, size, &new, &mut |n| {
            p.bytes_done += n;
            report(&p);
        })?;
        let _ = fs::remove_file(&old);
        fs::rename(exe, &old).map_err(io_err(exe))?;
        if let Err(e) = fs::rename(&new, exe) {
            let _ = fs::rename(&old, exe);
            return Err(Error::Io(exe.display().to_string(), e));
        }
        return Ok(Outcome::Restart);
    }

    let mut index = Index::load(dir);
    let result = sync(dir, fetch, &m, &mut index, &mut p, report);
    // O índice vale também depois de uma falha: o que já foi conferido não é relido.
    index.files.retain(|k, _| m.entries.iter().any(|e| &e.path == k));
    if result.is_ok() {
        index.version = Some(m.version.clone());
    }
    let saved = index.save(dir);
    let (downloaded, deleted) = result?;
    saved.map_err(io_err(&dir.join(INDEX_FILE)))?;
    p.phase = Phase::Done;
    report(&p);
    Ok(Outcome::Updated {
        version: m.version,
        downloaded,
        deleted,
    })
}

fn sync(
    dir: &Path,
    fetch: &dyn Fetch,
    m: &Manifest,
    index: &mut Index,
    p: &mut Progress,
    report: &mut dyn FnMut(&Progress),
) -> Result<(usize, usize), Error> {
    p.phase = Phase::Checking;
    p.files_total = m.entries.len();
    report(p);
    let mut need: Vec<&Entry> = Vec::new();
    for (i, e) in m.entries.iter().enumerate() {
        let target = dir.join(&e.path);
        p.files_done = i;
        p.file.clone_from(&e.path);
        if i % 64 == 0 {
            report(p);
        }
        let meta = match fs::metadata(&target) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => {
                return Err(Error::Io(
                    e.path.clone(),
                    io::Error::other("existe uma pasta com esse nome"),
                ));
            }
            Err(_) => {
                need.push(e);
                continue;
            }
        };
        if e.kind == Kind::Keep {
            continue;
        }
        if meta.len() != e.size {
            need.push(e);
            continue;
        }
        let mtime = mtime_ns(&meta);
        let sha = match index.files.get(&e.path) {
            Some(&(size, t, sha)) if size == meta.len() && t == mtime => sha,
            _ => {
                let sha = hash_file(&target).map_err(io_err(&target))?;
                index.files.insert(e.path.clone(), (meta.len(), mtime, sha));
                sha
            }
        };
        if sha != e.sha256 {
            need.push(e);
        }
    }

    p.phase = Phase::Downloading;
    p.file.clear();
    p.files_done = 0;
    p.files_total = need.len();
    p.bytes_done = 0;
    p.bytes_total = need.iter().map(|e| e.size).sum();
    report(p);
    for (i, e) in need.iter().enumerate() {
        let target = dir.join(&e.path);
        p.file.clone_from(&e.path);
        p.files_done = i;
        report(p);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(io_err(parent))?;
        }
        let tmp = tmp_path(&target);
        download_one(fetch, &e.sha256, e.size, &tmp, &mut |n| {
            p.bytes_done += n;
            report(p);
        })?;
        replace(&tmp, &target, &e.path)?;
        let meta = fs::metadata(&target).map_err(io_err(&target))?;
        index
            .files
            .insert(e.path.clone(), (meta.len(), mtime_ns(&meta), e.sha256));
    }
    p.files_done = need.len();

    let mut deleted = 0;
    for d in &m.deleted {
        let target = dir.join(d);
        if target.is_file() {
            fs::remove_file(&target).map_err(|_| Error::Locked(d.clone()))?;
            deleted += 1;
        }
    }
    Ok((need.len(), deleted))
}
