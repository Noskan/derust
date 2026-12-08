//! `launcher.cfg` (URL do manifest) e `Launcher.prefs` (preferências locais do jogador no launcher,
//! como a quantidade de clientes a abrir). Linhas com `#` são comentário.

use std::fs;
use std::io;
use std::path::Path;

use crate::manifest::TMP_SUFFIX;

pub const FILE: &str = "launcher.cfg";
pub const PREFS_FILE: &str = "Launcher.prefs";
pub const MAX_CLIENTS: u8 = 5;

/// URL do manifest lida de `dir/launcher.cfg`.
pub fn read_url(dir: &Path) -> Result<String, String> {
    let path = dir.join(FILE);
    let text = fs::read_to_string(&path).map_err(|e| format!("Não consegui ler {}: {e}", path.display()))?;
    parse_url(&text).ok_or_else(|| format!("O {} não tem a linha url = ...", path.display()))
}

pub fn parse_url(text: &str) -> Option<String> {
    parse_kv(text, "url").map(str::to_string)
}

/// Quantidade de clientes a abrir (`1..=MAX_CLIENTS`), lida de `dir/Launcher.prefs`.
pub fn read_client_count(dir: &Path) -> u8 {
    let Ok(text) = fs::read_to_string(dir.join(PREFS_FILE)) else {
        return 1;
    };
    parse_client_count(&text)
}

pub fn parse_client_count(text: &str) -> u8 {
    parse_kv(text, "clients")
        .and_then(|v| v.parse::<u8>().ok())
        .map_or(1, |n| n.clamp(1, MAX_CLIENTS))
}

/// Salva a quantidade de clientes (`1..=MAX_CLIENTS`) em `dir/Launcher.prefs`.
pub fn write_client_count(dir: &Path, count: u8) -> io::Result<()> {
    let clamped = count.clamp(1, MAX_CLIENTS);
    let target = dir.join(PREFS_FILE);
    let tmp = dir.join(format!("{PREFS_FILE}{TMP_SUFFIX}"));
    fs::write(&tmp, format!("clients = {clamped}\n"))?;
    fs::rename(tmp, target)
}

fn parse_kv<'a>(text: &'a str, wanted_key: &str) -> Option<&'a str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            let v = v.trim();
            (k.trim() == wanted_key && !v.is_empty()).then_some(v)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url() {
        assert_eq!(
            parse_url("# x\r\nurl = https://a/update/ \r\n"),
            Some("https://a/update/".into())
        );
        assert_eq!(parse_url("# url = x\n"), None);
        assert_eq!(parse_url("url =\n"), None);
    }

    #[test]
    fn client_count_clamps_and_persists() {
        assert_eq!(parse_client_count(""), 1);
        assert_eq!(parse_client_count("clients = 0\n"), 1);
        assert_eq!(parse_client_count("clients = 3\n"), 3);
        assert_eq!(parse_client_count("clients = 99\n"), MAX_CLIENTS);

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_client_count(dir.path()), 1);
        write_client_count(dir.path(), 4).unwrap();
        assert_eq!(read_client_count(dir.path()), 4);
    }
}
