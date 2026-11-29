//! `launcher.cfg`, na pasta do jogo: `url = <pasta do manifest>`. Linhas com `#` são comentário.

use std::path::Path;

pub const FILE: &str = "launcher.cfg";

/// URL do manifest lida de `dir/launcher.cfg`.
pub fn read_url(dir: &Path) -> Result<String, String> {
    let path = dir.join(FILE);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("Não consegui ler {}: {e}", path.display()))?;
    parse_url(&text).ok_or_else(|| format!("O {} não tem a linha url = ...", path.display()))
}

pub fn parse_url(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .find_map(|l| {
            let (k, v) = l.split_once('=')?;
            (k.trim() == "url" && !v.trim().is_empty()).then(|| v.trim().to_string())
        })
}

#[cfg(test)]
mod tests {
    use super::parse_url;

    #[test]
    fn url() {
        assert_eq!(
            parse_url("# x\r\nurl = https://a/update/ \r\n"),
            Some("https://a/update/".into())
        );
        assert_eq!(parse_url("# url = x\n"), None);
        assert_eq!(parse_url("url =\n"), None);
    }
}
