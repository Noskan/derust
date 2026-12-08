//! Manifest publicado em `<url>/manifest.txt`: a lista do que a pasta do jogo tem que ter.
//!
//! Texto, uma entrada por linha, campos separados por um espaço (o caminho é o último e pode ter
//! espaços):
//!
//! ```text
//! derust-manifest 1
//! version 2026-11-29T02:30:00Z
//! L <sha256> <tamanho>             o próprio Launcher.exe (o launcher se troca e reabre)
//! F <sha256> <tamanho> <caminho>   arquivo do jogo: baixado quando falta ou difere
//! K <sha256> <tamanho> <caminho>   arquivo do jogador (Config.bin...): baixado só quando falta
//! D <caminho>                      arquivo que saiu do jogo: apagado se existir
//! ```
//!
//! O conteúdo de cada arquivo fica em `<url>/objects/<sha256>.gz` (gzip do arquivo; o hash e o
//! tamanho são os do arquivo descompactado). Linhas vazias e as que começam com `#` são ignoradas.

use std::collections::HashSet;
use std::fmt;

pub const MAGIC: &str = "derust-manifest 1";

/// Nomes que o launcher usa na pasta do jogo e que um manifest não pode reivindicar.
pub const LAUNCHER_EXE: &str = "Launcher.exe";
pub const RESERVED: &[&str] = &[
    LAUNCHER_EXE,
    "Launcher.exe.new",
    "Launcher.exe.old",
    "Launcher.idx",
    "Launcher.log",
    "Launcher.prefs",
];
/// Sufixo do arquivo temporário de um download em andamento.
pub const TMP_SUFFIX: &str = ".derust-tmp";

/// SHA-256 de um arquivo.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Digest(pub [u8; 32]);

impl Digest {
    pub fn parse(s: &str) -> Option<Digest> {
        if s.len() != 64 {
            return None;
        }
        let mut out = [0u8; 32];
        for (i, b) in out.iter_mut().enumerate() {
            *b = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
        }
        // Só minúsculas, para o nome do objeto ser um só.
        if s.bytes().any(|c| c.is_ascii_uppercase()) {
            return None;
        }
        Some(Digest(out))
    }

    pub fn of(data: &[u8]) -> Digest {
        use sha2::Digest as _;
        Digest(sha2::Sha256::digest(data).into())
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in self.0 {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Digest({self})")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Arquivo do jogo: tem que ser igual ao publicado.
    File,
    /// Arquivo que o jogador muda (configurações): só é baixado quando falta.
    Keep,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub kind: Kind,
    pub sha256: Digest,
    pub size: u64,
    pub path: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    /// Hash e tamanho do Launcher.exe publicado.
    pub launcher: Option<(Digest, u64)>,
    pub entries: Vec<Entry>,
    pub deleted: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ManifestError {
    pub line: usize,
    pub msg: String,
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Manifest inválido (linha {}): {}", self.line, self.msg)
    }
}

impl std::error::Error for ManifestError {}

/// Nome de dispositivo do Windows (CON, NUL, COM1...), com ou sem extensão.
fn is_device_name(seg: &str) -> bool {
    let stem = seg.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit())
}

/// Confere um caminho relativo do manifest. Ele vira um caminho dentro da pasta do jogo, então
/// não pode sair dela (`..`, absoluto, letra de unidade) nem ter o que o Windows trata diferente.
pub fn check_path(p: &str) -> Result<(), String> {
    if p.is_empty() || p.len() > 240 {
        return Err(format!("caminho com {} bytes", p.len()));
    }
    if !p.bytes().all(|c| (0x20..0x7f).contains(&c)) {
        return Err(format!("caminho fora do ASCII imprimível: {p:?}"));
    }
    if p.contains(['\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Err(format!("caractere proibido no caminho: {p:?}"));
    }
    for seg in p.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!("segmento inválido no caminho: {p:?}"));
        }
        if seg.ends_with(' ') || seg.ends_with('.') || seg.starts_with(' ') {
            return Err(format!("segmento com espaço ou ponto nas pontas: {p:?}"));
        }
        if is_device_name(seg) {
            return Err(format!("nome de dispositivo do Windows: {p:?}"));
        }
    }
    let lower = p.to_ascii_lowercase();
    if RESERVED.iter().any(|r| r.to_ascii_lowercase() == lower) || lower.ends_with(TMP_SUFFIX) {
        return Err(format!("nome reservado ao launcher: {p:?}"));
    }
    Ok(())
}

fn parse_hash_size<'a>(it: &mut impl Iterator<Item = &'a str>, line: usize) -> Result<(Digest, u64), ManifestError> {
    let err = |msg: &str| ManifestError {
        line,
        msg: msg.to_string(),
    };
    let sha = it
        .next()
        .and_then(Digest::parse)
        .ok_or_else(|| err("sha256 inválido"))?;
    let size = it
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| err("tamanho inválido"))?;
    Ok((sha, size))
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest, ManifestError> {
        let mut lines = text.lines().enumerate().map(|(i, l)| (i + 1, l));
        match lines.next() {
            Some((_, l)) if l.trim_end() == MAGIC => {}
            _ => {
                return Err(ManifestError {
                    line: 1,
                    msg: format!("a primeira linha tem que ser \"{MAGIC}\""),
                });
            }
        }
        let mut m = Manifest::default();
        let mut seen = HashSet::new();
        for (n, raw) in lines {
            let l = raw.trim_end_matches('\r');
            if l.trim().is_empty() || l.starts_with('#') {
                continue;
            }
            let err = |msg: String| ManifestError { line: n, msg };
            let (tag, rest) = l.split_once(' ').unwrap_or((l, ""));
            match tag {
                "version" => m.version = rest.to_string(),
                "L" => {
                    let mut it = rest.split(' ');
                    m.launcher = Some(parse_hash_size(&mut it, n)?);
                    if it.next().is_some() {
                        return Err(err("campos demais na linha L".into()));
                    }
                }
                "F" | "K" => {
                    let mut it = rest.splitn(3, ' ');
                    let (sha256, size) = parse_hash_size(&mut it, n)?;
                    let path = it.next().ok_or_else(|| err("falta o caminho".into()))?;
                    check_path(path).map_err(err)?;
                    if !seen.insert(path.to_ascii_lowercase()) {
                        return Err(err(format!("caminho repetido: {path}")));
                    }
                    let kind = if tag == "F" { Kind::File } else { Kind::Keep };
                    m.entries.push(Entry {
                        kind,
                        sha256,
                        size,
                        path: path.to_string(),
                    });
                }
                "D" => {
                    check_path(rest).map_err(err)?;
                    if !seen.insert(rest.to_ascii_lowercase()) {
                        return Err(err(format!("caminho repetido: {rest}")));
                    }
                    m.deleted.push(rest.to_string());
                }
                _ => return Err(err(format!("entrada desconhecida: {tag:?}"))),
            }
        }
        Ok(m)
    }

    pub fn render(&self) -> String {
        let mut s = format!("{MAGIC}\nversion {}\n", self.version);
        if let Some((sha, size)) = self.launcher {
            s += &format!("L {sha} {size}\n");
        }
        for e in &self.entries {
            let tag = match e.kind {
                Kind::File => 'F',
                Kind::Keep => 'K',
            };
            s += &format!("{tag} {} {} {}\n", e.sha256, e.size, e.path);
        }
        for d in &self.deleted {
            s += &format!("D {d}\n");
        }
        s
    }
}

/// Nome do objeto de um arquivo, relativo à URL do manifest.
pub fn object_path(sha: &Digest) -> String {
    format!("objects/{sha}.gz")
}

#[cfg(test)]
mod tests {
    use super::*;

    const H: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[test]
    fn round_trip() {
        let text = format!("{MAGIC}\nversion v1\nL {H} 10\nF {H} 3 UI/a b.txt\nK {H} 0 Config.bin\nD extraitem.bin\n");
        let m = Manifest::parse(&text).unwrap();
        assert_eq!(m.version, "v1");
        assert_eq!(m.launcher, Some((Digest::parse(H).unwrap(), 10)));
        assert_eq!(m.entries.len(), 2);
        assert_eq!(m.entries[0].path, "UI/a b.txt");
        assert_eq!(m.entries[1].kind, Kind::Keep);
        assert_eq!(m.deleted, vec!["extraitem.bin"]);
        assert_eq!(m.render(), text);
    }

    #[test]
    fn crlf_and_comments() {
        let text = format!("{MAGIC}\r\n# x\r\n\r\nF {H} 1 a.txt\r\n");
        assert_eq!(Manifest::parse(&text).unwrap().entries[0].path, "a.txt");
    }

    #[test]
    fn rejects_bad_input() {
        let bad = [
            "outra coisa\n".to_string(),
            format!("{MAGIC}\nF {H} 1 ../fora.txt\n"),
            format!("{MAGIC}\nF {H} 1 /abs.txt\n"),
            format!("{MAGIC}\nF {H} 1 C:/x.txt\n"),
            format!("{MAGIC}\nF {H} 1 a\\b.txt\n"),
            format!("{MAGIC}\nF {H} 1 a//b.txt\n"),
            format!("{MAGIC}\nF {H} 1 mesh/NUL.txt\n"),
            format!("{MAGIC}\nF {H} 1 pasta./a\n"),
            format!("{MAGIC}\nF {H} 1 Launcher.exe\n"),
            format!("{MAGIC}\nF {H} 1 launcher.IDX\n"),
            format!("{MAGIC}\nF {H} 1 a.txt.derust-tmp\n"),
            format!("{MAGIC}\nF {H} 1 a.txt\nF {H} 1 A.TXT\n"),
            format!("{MAGIC}\nF {H} 1 a.txt\nD a.txt\n"),
            format!("{MAGIC}\nF {} 1 a.txt\n", H.to_uppercase()),
            format!("{MAGIC}\nF {H} -1 a.txt\n"),
            format!("{MAGIC}\nF {H} 1\n"),
            format!("{MAGIC}\nX y\n"),
            format!("{MAGIC}\nF {H} 1 caf\u{e9}.txt\n"),
        ];
        for t in bad {
            assert!(Manifest::parse(&t).is_err(), "deveria recusar: {t:?}");
        }
    }

    #[test]
    fn digest_hex() {
        let d = Digest::of(b"abc");
        assert_eq!(
            d.to_string(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(Digest::parse(&d.to_string()), Some(d));
    }
}
