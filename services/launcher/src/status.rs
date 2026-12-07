//! Consulta de status do servidor (`serverlist.bin` + `serv00.htm` + porta `8281`) e formatação
//! da versão exibida no Launcher.

use std::fs;
use std::io::Read;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::Path;
use std::time::Duration;

pub const SERVERLIST_FILE: &str = "serverlist.bin";
pub const DEFAULT_GAME_PORT: u16 = 8281;

const GROUPS: usize = 10;
const FIELDS_PER_GROUP: usize = 11;
const FIELD_LEN: usize = 64;
const SERVERLIST_LEN: usize = GROUPS * FIELDS_PER_GROUP * FIELD_LEN;

/// Chave `szList` de 64 bytes (`BASE_InitializeServerList` em `client/src/common/Basedef.cpp`).
pub const SERVERLIST_KEY: [u8; FIELD_LEN] = *b"\
\xA4\xA1\xA4\xA4\xA4\xA7\xA4\xA9\xA4\xB1\xA4\xB2\xA4\xB5\xA4\xB7\
\xA4\xB8\xA4\xBA\xA4\xBB\xA4\xBC\xA4\xBD\xA4\xBE\xA4\xBF\xA4\xC1\
\xA4\xC3\xA4\xC5\xA4\xC7\xA4\xCB\xA4\xCC\xA4\xD0\xA4\xD1\xA4\xD3\
\xA4\xBF\xA4\xC4\xA4\xD3\xA4\xC7\xA4\xCC\xB0\xA1\xB3\xAA\xB4\xD9";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerStatus {
    Checking,
    Online { channels: usize },
    Offline,
}

impl ServerStatus {
    pub fn label(self) -> String {
        match self {
            ServerStatus::Checking => "Verificando servidor...".into(),
            ServerStatus::Online { channels } if channels > 1 => {
                format!("Servidor Online ({channels} canais)")
            }
            ServerStatus::Online { .. } => "Servidor Online".into(),
            ServerStatus::Offline => "Servidor Offline".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerEndpoints {
    pub status_url: Option<String>,
    pub game_host: Option<String>,
    pub game_port: u16,
}

impl ServerEndpoints {
    /// Descobre a URL do `serv00.htm` e o IP do `TMSrv` a partir do `serverlist.bin` da pasta do
    /// jogo, com fallback para `<site>/status/serv00.htm` derivado da URL do `launcher.cfg`.
    pub fn discover(dir: &Path, update_url: Option<&str>) -> ServerEndpoints {
        let mut ep = fs::read(dir.join(SERVERLIST_FILE))
            .ok()
            .and_then(|b| Self::from_serverlist_bytes(&b))
            .unwrap_or(ServerEndpoints {
                status_url: None,
                game_host: None,
                game_port: DEFAULT_GAME_PORT,
            });
        if ep.status_url.is_none() {
            ep.status_url = update_url.and_then(derive_status_url);
        }
        ep
    }

    pub fn from_serverlist_bytes(data: &[u8]) -> Option<ServerEndpoints> {
        if data.len() < SERVERLIST_LEN {
            return None;
        }
        let decode_field = |group: usize, col: usize| -> String {
            let start = (group * FIELDS_PER_GROUP + col) * FIELD_LEN;
            let chunk = &data[start..start + FIELD_LEN];
            let mut plain = Vec::with_capacity(FIELD_LEN);
            for (i, &b) in chunk.iter().enumerate() {
                let c = b.wrapping_sub(SERVERLIST_KEY[FIELD_LEN - 1 - i]);
                if c == 0 {
                    break;
                }
                plain.push(c);
            }
            String::from_utf8_lossy(&plain).trim().to_string()
        };

        let status_url = (0..GROUPS)
            .map(|g| decode_field(g, 0))
            .find(|s| s.starts_with("http://") || s.starts_with("https://"));

        let game_host = (0..GROUPS)
            .flat_map(|g| (1..FIELDS_PER_GROUP).map(move |c| (g, c)))
            .map(|(g, c)| decode_field(g, c))
            .find(|s| !s.is_empty());

        let (game_host, game_port) = match game_host {
            Some(h) => match h.rsplit_once(':') {
                Some((host, port)) if !host.is_empty() && port.parse::<u16>().is_ok() => {
                    (Some(host.to_string()), port.parse().unwrap_or(DEFAULT_GAME_PORT))
                }
                _ => (Some(h), DEFAULT_GAME_PORT),
            },
            None => (None, DEFAULT_GAME_PORT),
        };

        Some(ServerEndpoints {
            status_url,
            game_host,
            game_port,
        })
    }
}

/// Converte `https://exemplo/update/` em `https://exemplo/status/serv00.htm` (layout do Caddyfile).
pub fn derive_status_url(update_url: &str) -> Option<String> {
    let trimmed = update_url.trim().trim_end_matches('/');
    let base = trimmed.strip_suffix("/update")?;
    if base.starts_with("http://") || base.starts_with("https://") {
        Some(format!("{base}/status/serv00.htm"))
    } else {
        None
    }
}

/// Interpreta o conteúdo de `serv00.htm` gravado pelo `DBSrv` (uma linha por canal; `-1` = desconectado).
pub fn parse_serv00(text: &str) -> Option<ServerStatus> {
    let mut parsed_any = false;
    let mut channels = 0usize;
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() {
            continue;
        }
        let count: i32 = s.parse().ok()?;
        parsed_any = true;
        if count >= 0 {
            channels += 1;
        }
    }
    if !parsed_any {
        return None;
    }
    if channels > 0 {
        Some(ServerStatus::Online { channels })
    } else {
        Some(ServerStatus::Offline)
    }
}

fn fetch_status_page(url: &str) -> Option<ServerStatus> {
    let agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(4)))
        .timeout_recv_response(Some(Duration::from_secs(5)))
        .user_agent(concat!("derust-launcher/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent();
    let resp = agent.get(url).header("Cache-Control", "no-cache").call().ok()?;
    let mut body = String::new();
    resp.into_body()
        .into_reader()
        .take(4096)
        .read_to_string(&mut body)
        .ok()?;
    parse_serv00(&body)
}

fn tcp_reachable(host: &str, port: u16, timeout: Duration) -> bool {
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return false;
    };
    for addr in addrs {
        if TcpStream::connect_timeout(&addr, timeout).is_ok() {
            return true;
        }
    }
    false
}

/// Verifica se o servidor de jogo está online.
///
/// Consulta primeiro o `serv00.htm` (se configurado) para respeitar o estado dos canais no `DBSrv`
/// e, quando há IP de jogo no `serverlist.bin`, confirma que a porta TCP do `TMSrv` aceita conexão.
pub fn probe(dir: &Path, update_url: Option<&str>) -> ServerStatus {
    probe_endpoints(&ServerEndpoints::discover(dir, update_url))
}

pub fn probe_endpoints(ep: &ServerEndpoints) -> ServerStatus {
    let tcp_timeout = Duration::from_secs(3);
    if let Some(url) = &ep.status_url
        && let Some(st) = fetch_status_page(url)
    {
        return match st {
            ServerStatus::Offline => ServerStatus::Offline,
            ServerStatus::Online { channels } => match &ep.game_host {
                Some(host) if !tcp_reachable(host, ep.game_port, tcp_timeout) => ServerStatus::Offline,
                _ => ServerStatus::Online { channels },
            },
            ServerStatus::Checking => ServerStatus::Offline,
        };
    }
    if let Some(host) = &ep.game_host
        && tcp_reachable(host, ep.game_port, tcp_timeout)
    {
        return ServerStatus::Online { channels: 1 };
    }
    ServerStatus::Offline
}

/// Formata timestamps ISO (`2026-11-29T02:30:00Z`) como `29/11/2026 02:30` para exibição na UI,
/// mantendo nomes curtos de versão (`v1.2`) intactos.
pub fn format_version(version: &str) -> String {
    let v = version.trim();
    if v.len() >= 16
        && v.as_bytes().get(4) == Some(&b'-')
        && v.as_bytes().get(7) == Some(&b'-')
        && v.as_bytes().get(10) == Some(&b'T')
        && v.as_bytes().get(13) == Some(&b':')
    {
        let year = &v[0..4];
        let month = &v[5..7];
        let day = &v[8..10];
        let hm = &v[11..16];
        return format!("{day}/{month}/{year} {hm}");
    }
    v.to_string()
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;
    use std::net::TcpListener;

    use super::*;

    fn encode_serverlist(status_url: &str, ip: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(SERVERLIST_LEN);
        for g in 0..GROUPS {
            for c in 0..FIELDS_PER_GROUP {
                let s = match (g, c) {
                    (0, 0) | (1, 0) => status_url.as_bytes(),
                    (0, 1) => ip.as_bytes(),
                    _ => b"",
                };
                let mut plain = [0u8; FIELD_LEN];
                plain[..s.len()].copy_from_slice(s);
                for (i, &p) in plain.iter().enumerate() {
                    out.push(p.wrapping_add(SERVERLIST_KEY[FIELD_LEN - 1 - i]));
                }
            }
        }
        out
    }

    #[test]
    fn decodes_serverlist_matching_client_key() {
        let bin = encode_serverlist("https://derust.exemplo/status/serv00.htm", "10.0.0.2");
        let ep = ServerEndpoints::from_serverlist_bytes(&bin).unwrap();
        assert_eq!(
            ep.status_url.as_deref(),
            Some("https://derust.exemplo/status/serv00.htm")
        );
        assert_eq!(ep.game_host.as_deref(), Some("10.0.0.2"));
        assert_eq!(ep.game_port, DEFAULT_GAME_PORT);
    }

    #[test]
    fn parses_serv00_lines() {
        assert_eq!(parse_serv00("-1\n-1\n-1\n"), Some(ServerStatus::Offline));
        assert_eq!(parse_serv00("4\n-1\n-1\n"), Some(ServerStatus::Online { channels: 1 }));
        assert_eq!(parse_serv00("4\n0\n-1\n"), Some(ServerStatus::Online { channels: 2 }));
        assert_eq!(parse_serv00("<html>erro</html>"), None);
    }

    #[test]
    fn derives_status_url_and_formats_version() {
        assert_eq!(
            derive_status_url("https://derust.noskan.org/update/"),
            Some("https://derust.noskan.org/status/serv00.htm".into())
        );
        assert_eq!(format_version("2026-11-29T02:30:00Z"), "29/11/2026 02:30");
        assert_eq!(format_version("v1.0"), "v1.0");
    }

    #[test]
    fn probes_live_http_and_tcp_endpoints() {
        let game = TcpListener::bind("127.0.0.1:0").unwrap();
        let game_addr = game.local_addr().unwrap();
        let accept_thread = std::thread::spawn(move || {
            let _ = game.accept();
        });

        let http = TcpListener::bind("127.0.0.1:0").unwrap();
        let http_addr = http.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut s, _)) = http.accept() {
                let mut buf = [0u8; 512];
                let _ = s.read(&mut buf);
                let body = b"3\n-1\n-1\n";
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = s.write_all(body);
            }
        });

        let ep = ServerEndpoints {
            status_url: Some(format!("http://{http_addr}/status/serv00.htm")),
            game_host: Some(game_addr.ip().to_string()),
            game_port: game_addr.port(),
        };
        assert_eq!(probe_endpoints(&ep), ServerStatus::Online { channels: 1 });
        let _ = accept_thread.join();
    }
}
