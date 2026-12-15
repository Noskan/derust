#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;
use std::time::{Duration, Instant, UNIX_EPOCH};

use flate2::Compression;
use flate2::write::GzEncoder;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const MAX_HTTP_LINE_BYTES: usize = 8192;
const MAX_HTTP_HEADERS: usize = 64;
const MAX_WS_FRAME_BYTES: usize = 256 * 1024; // WYD packets are <= 64 KiB
const RATE_WINDOW: Duration = Duration::from_secs(10);
const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(15);
const TMSRV_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

struct CachedFile {
    mtime_nanos: u128,
    size: u64,
    raw: Vec<u8>,
    gz: Option<Vec<u8>>,
    etag: String,
}

struct Limits {
    max_ws: usize,
    max_ws_per_ip: usize,
    ws_rate_per_10s: usize,
    ws_idle_timeout: Duration,
    active_ws: AtomicUsize,
    per_ip_active: Mutex<HashMap<String, usize>>,
    per_ip_rates: Mutex<HashMap<String, VecDeque<Instant>>>,
}

impl Limits {
    fn new(max_ws: usize, max_ws_per_ip: usize, ws_rate_per_10s: usize, ws_idle_secs: u64) -> Self {
        Self {
            max_ws,
            max_ws_per_ip,
            ws_rate_per_10s,
            ws_idle_timeout: Duration::from_secs(ws_idle_secs),
            active_ws: AtomicUsize::new(0),
            per_ip_active: Mutex::new(HashMap::new()),
            per_ip_rates: Mutex::new(HashMap::new()),
        }
    }

    fn check_rate(&self, ip: &str) -> bool {
        if self.ws_rate_per_10s == 0 {
            return true;
        }
        let now = Instant::now();
        let Ok(mut map) = self.per_ip_rates.lock() else {
            return true;
        };
        if map.len() > 4096 {
            map.retain(|_, q| {
                q.back()
                    .is_some_and(|&t| now.saturating_duration_since(t) <= RATE_WINDOW)
            });
        }
        let q = map.entry(ip.to_string()).or_default();
        while let Some(&front) = q.front() {
            if now.saturating_duration_since(front) > RATE_WINDOW {
                q.pop_front();
            } else {
                break;
            }
        }
        if q.len() >= self.ws_rate_per_10s {
            return false;
        }
        q.push_back(now);
        true
    }

    fn try_acquire_ws(self: &Arc<Self>, ip: &str) -> Result<WsSlotGuard, &'static str> {
        // Reserve global slot atomically
        let mut cur = self.active_ws.load(Ordering::Relaxed);
        loop {
            if cur >= self.max_ws {
                return Err("global websocket limit reached");
            }
            match self
                .active_ws
                .compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Relaxed)
            {
                Ok(_) => break,
                Err(actual) => cur = actual,
            }
        }

        // Reserve per-IP slot
        let mut ok_ip = true;
        if let Ok(mut map) = self.per_ip_active.lock() {
            let entry = map.entry(ip.to_string()).or_insert(0);
            if *entry >= self.max_ws_per_ip {
                ok_ip = false;
            } else {
                *entry += 1;
            }
        }
        if !ok_ip {
            self.active_ws.fetch_sub(1, Ordering::AcqRel);
            return Err("per-ip websocket limit reached");
        }

        Ok(WsSlotGuard {
            limits: Arc::clone(self),
            ip: ip.to_string(),
        })
    }
}

struct WsSlotGuard {
    limits: Arc<Limits>,
    ip: String,
}

impl Drop for WsSlotGuard {
    fn drop(&mut self) {
        self.limits.active_ws.fetch_sub(1, Ordering::AcqRel);
        if let Ok(mut map) = self.limits.per_ip_active.lock()
            && let Some(cnt) = map.get_mut(&self.ip)
        {
            *cnt = cnt.saturating_sub(1);
            if *cnt == 0 {
                map.remove(&self.ip);
            }
        }
    }
}

#[derive(Default)]
struct Metrics {
    ws_upgrades_total: AtomicU64,
    ws_rejected_origin_total: AtomicU64,
    ws_rejected_rate_total: AtomicU64,
    ws_rejected_limit_total: AtomicU64,
    ws_backend_errors_total: AtomicU64,
    http_requests_total: AtomicU64,
}

struct Config {
    tmsrv_addr: String,
    web_dir: PathBuf,
    dist_dir: PathBuf,
    manifest_json: Vec<u8>,
    manifest_json_gz: Option<Vec<u8>>,
    manifest_etag: String,
    core_pack: Vec<u8>,
    core_pack_gz: Option<Vec<u8>>,
    core_pack_etag: String,
    anim_pack: Vec<u8>,
    anim_pack_gz: Option<Vec<u8>>,
    anim_pack_etag: String,
    ci_assets: HashMap<String, PathBuf>,
    file_cache: RwLock<HashMap<PathBuf, CachedFile>>,
    allowed_origins: Vec<String>,
    trust_proxy: bool,
    proxy_protocol: bool,
    limits: Arc<Limits>,
    metrics: Metrics,
}

// ---------------------------------------------------------------------------
// Minimal RFC 3174 SHA-1 + Base64 + Hex + Gzip helpers
// ---------------------------------------------------------------------------
fn sha1(input: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (input.len() as u64) * 8;
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDCu32),
                _ => (b ^ c ^ d, 0xCA62C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn hex_digest_short(data: &[u8]) -> String {
    let digest = sha1(data);
    let mut s = String::with_capacity(24);
    for b in &digest[..12] {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

fn hex_etag(data: &[u8]) -> String {
    format!("\"{}\"", hex_digest_short(data))
}

fn render_prometheus_metrics(cfg: &Config) -> String {
    let active_ws = cfg.limits.active_ws.load(Ordering::Relaxed);
    let max_ws = cfg.limits.max_ws;
    let upgrades = cfg.metrics.ws_upgrades_total.load(Ordering::Relaxed);
    let rej_origin = cfg.metrics.ws_rejected_origin_total.load(Ordering::Relaxed);
    let rej_rate = cfg.metrics.ws_rejected_rate_total.load(Ordering::Relaxed);
    let rej_limit = cfg.metrics.ws_rejected_limit_total.load(Ordering::Relaxed);
    let backend_err = cfg.metrics.ws_backend_errors_total.load(Ordering::Relaxed);
    let http_reqs = cfg.metrics.http_requests_total.load(Ordering::Relaxed);
    let assets = cfg.ci_assets.len();
    let core_raw = cfg.core_pack.len();
    let core_gz = cfg.core_pack_gz.as_ref().map_or(core_raw, Vec::len);

    format!(
        "# HELP derust_ws_bridge_up Whether the Derust WebSocket bridge is up.\n\
         # TYPE derust_ws_bridge_up gauge\n\
         derust_ws_bridge_up 1\n\
         # HELP derust_ws_bridge_active_connections Current active WebSocket-to-TMSrv tunnels.\n\
         # TYPE derust_ws_bridge_active_connections gauge\n\
         derust_ws_bridge_active_connections {active_ws}\n\
         # HELP derust_ws_bridge_max_connections Configured maximum concurrent WebSocket tunnels.\n\
         # TYPE derust_ws_bridge_max_connections gauge\n\
         derust_ws_bridge_max_connections {max_ws}\n\
         # HELP derust_ws_bridge_upgrades_total Total accepted WebSocket tunnels since startup.\n\
         # TYPE derust_ws_bridge_upgrades_total counter\n\
         derust_ws_bridge_upgrades_total {upgrades}\n\
         # HELP derust_ws_bridge_rejected_total Total rejected WebSocket upgrades by reason.\n\
         # TYPE derust_ws_bridge_rejected_total counter\n\
         derust_ws_bridge_rejected_total{{reason=\"origin\"}} {rej_origin}\n\
         derust_ws_bridge_rejected_total{{reason=\"rate\"}} {rej_rate}\n\
         derust_ws_bridge_rejected_total{{reason=\"limit\"}} {rej_limit}\n\
         # HELP derust_ws_bridge_backend_errors_total Failed TCP connections to TMSrv.\n\
         # TYPE derust_ws_bridge_backend_errors_total counter\n\
         derust_ws_bridge_backend_errors_total {backend_err}\n\
         # HELP derust_ws_bridge_http_requests_total Total HTTP requests handled.\n\
         # TYPE derust_ws_bridge_http_requests_total counter\n\
         derust_ws_bridge_http_requests_total {http_reqs}\n\
         # HELP derust_ws_bridge_assets_indexed Total client assets indexed on disk.\n\
         # TYPE derust_ws_bridge_assets_indexed gauge\n\
         derust_ws_bridge_assets_indexed {assets}\n\
         # HELP derust_ws_bridge_core_pack_bytes Core pack size in bytes (raw and gzip).\n\
         # TYPE derust_ws_bridge_core_pack_bytes gauge\n\
         derust_ws_bridge_core_pack_bytes{{encoding=\"raw\"}} {core_raw}\n\
         derust_ws_bridge_core_pack_bytes{{encoding=\"gzip\"}} {core_gz}\n"
    )
}

fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    let mut i = 0;
    while i < data.len() {
        let b0 = data[i];
        let b1 = if i + 1 < data.len() { data[i + 1] } else { 0 };
        let b2 = if i + 2 < data.len() { data[i + 2] } else { 0 };
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        out.push(if i + 1 < data.len() {
            TABLE[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if i + 2 < data.len() {
            TABLE[(b2 & 0x3F) as usize] as char
        } else {
            '='
        });
        i += 3;
    }
    out
}

fn gzip_bytes(raw: &[u8], level: Compression) -> Option<Vec<u8>> {
    if raw.len() < 256 {
        return None;
    }
    let mut enc = GzEncoder::new(Vec::with_capacity(raw.len() / 2), level);
    enc.write_all(raw).ok()?;
    let gz = enc.finish().ok()?;
    // Only keep compressed representation if it meaningfully reduces wire size
    (gz.len() + 32 < raw.len()).then_some(gz)
}

fn is_compressible_mime(mime: &str) -> bool {
    !matches!(mime, "audio/mpeg" | "image/png" | "image/jpeg" | "image/x-icon")
}

fn accepts_gzip(headers: &HashMap<String, String>) -> bool {
    headers.get("accept-encoding").is_some_and(|v| {
        v.split(',')
            .any(|tok| tok.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("gzip"))
    })
}

// ---------------------------------------------------------------------------
// RFC 6455 Binary WebSocket Framing & Tunnel
// ---------------------------------------------------------------------------
fn write_ws_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut hdr = [0u8; 10];
    hdr[0] = 0x80 | (opcode & 0x0F);
    let hdr_len = if payload.len() <= 125 {
        hdr[1] = payload.len() as u8;
        2
    } else if payload.len() <= 65535 {
        hdr[1] = 126;
        let len_bytes = (payload.len() as u16).to_be_bytes();
        hdr[2] = len_bytes[0];
        hdr[3] = len_bytes[1];
        4
    } else {
        hdr[1] = 127;
        let len_bytes = (payload.len() as u64).to_be_bytes();
        hdr[2..10].copy_from_slice(&len_bytes);
        10
    };
    stream.write_all(&hdr[..hdr_len])?;
    if !payload.is_empty() {
        stream.write_all(payload)?;
    }
    stream.flush()
}

fn read_ws_frame(reader: &mut BufReader<TcpStream>) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut b = [0u8; 2];
    match reader.read_exact(&mut b) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let opcode = b[0] & 0x0F;
    let masked = (b[1] & 0x80) != 0;
    if !masked {
        // RFC 6455 §5.1: all frames sent from client to server MUST be masked
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unmasked client websocket frame",
        ));
    }
    let len7 = (b[1] & 0x7F) as usize;
    let payload_len = match len7 {
        0..=125 => len7,
        126 => {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext)?;
            u16::from_be_bytes(ext) as usize
        }
        _ => {
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext)?;
            let v = u64::from_be_bytes(ext);
            usize::try_from(v).map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "ws frame len overflow"))?
        }
    };
    if payload_len > MAX_WS_FRAME_BYTES {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "ws frame too large"));
    }
    let mut mask = [0u8; 4];
    reader.read_exact(&mut mask)?;
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut payload)?;
    }
    for (i, byte) in payload.iter_mut().enumerate() {
        *byte ^= mask[i & 3];
    }
    Ok(Some((opcode, payload)))
}

fn format_proxy_v1_header(client_ip: &str, client_port: u16, dst_addr: SocketAddr) -> String {
    let trimmed = client_ip.trim().trim_start_matches('[').trim_end_matches(']');
    let dst_port = dst_addr.port();
    match trimmed.parse::<IpAddr>() {
        Ok(IpAddr::V4(src_v4)) => {
            let dst_v4 = match dst_addr.ip() {
                IpAddr::V4(v4) => v4,
                IpAddr::V6(v6) => v6.to_ipv4_mapped().unwrap_or(Ipv4Addr::LOCALHOST),
            };
            format!("PROXY TCP4 {src_v4} {dst_v4} {client_port} {dst_port}\r\n")
        }
        Ok(IpAddr::V6(src_v6)) => {
            if let Some(src_v4) = src_v6.to_ipv4_mapped() {
                let dst_v4 = match dst_addr.ip() {
                    IpAddr::V4(v4) => v4,
                    IpAddr::V6(v6) => v6.to_ipv4_mapped().unwrap_or(Ipv4Addr::LOCALHOST),
                };
                format!("PROXY TCP4 {src_v4} {dst_v4} {client_port} {dst_port}\r\n")
            } else {
                let dst_v6 = match dst_addr.ip() {
                    IpAddr::V6(v6) => v6,
                    IpAddr::V4(_) => Ipv6Addr::LOCALHOST,
                };
                format!("PROXY TCP6 {src_v6} {dst_v6} {client_port} {dst_port}\r\n")
            }
        }
        Err(_) => String::from("PROXY UNKNOWN\r\n"),
    }
}

fn connect_tmsrv(tmsrv_addr: &str) -> io::Result<TcpStream> {
    let addrs: Vec<_> = tmsrv_addr.to_socket_addrs()?.collect();
    let mut last_err = io::Error::new(io::ErrorKind::AddrNotAvailable, "no resolved TMSrv address");
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, TMSRV_CONNECT_TIMEOUT) {
            Ok(s) => return Ok(s),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

fn handle_websocket(
    mut reader: BufReader<TcpStream>,
    ws_key: &str,
    client_ip: &str,
    cfg: &Config,
    _guard: WsSlotGuard,
) -> io::Result<()> {
    let mut accept_in = String::with_capacity(ws_key.len() + WS_GUID.len());
    accept_in.push_str(ws_key.trim());
    accept_in.push_str(WS_GUID);
    let accept = base64_encode(&sha1(accept_in.as_bytes()));

    let mut tcp = match connect_tmsrv(&cfg.tmsrv_addr) {
        Ok(s) => s,
        Err(e) => {
            cfg.metrics.ws_backend_errors_total.fetch_add(1, Ordering::Relaxed);
            eprintln!(
                "[ws-bridge] failed to connect to TMSrv {} for {}: {e}",
                cfg.tmsrv_addr, client_ip
            );
            let resp = "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = reader.get_mut().write_all(resp.as_bytes());
            return Ok(());
        }
    };
    let _ = tcp.set_nodelay(true);
    let _ = reader.get_ref().set_nodelay(true);
    if cfg.proxy_protocol {
        let client_port = reader.get_ref().peer_addr().map_or(0, |a| a.port());
        let dst_addr = tcp
            .peer_addr()
            .unwrap_or_else(|_| SocketAddr::from((Ipv4Addr::LOCALHOST, 8281)));
        let proxy_hdr = format_proxy_v1_header(client_ip, client_port, dst_addr);
        if let Err(e) = tcp.write_all(proxy_hdr.as_bytes()) {
            cfg.metrics.ws_backend_errors_total.fetch_add(1, Ordering::Relaxed);
            eprintln!(
                "[ws-bridge] failed to send PROXY v1 header to TMSrv {} for {}: {e}",
                cfg.tmsrv_addr, client_ip
            );
            let resp = "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = reader.get_mut().write_all(resp.as_bytes());
            return Ok(());
        }
    }
    cfg.metrics.ws_upgrades_total.fetch_add(1, Ordering::Relaxed);
    let idle_limit_ms = cfg.limits.ws_idle_timeout.as_secs().saturating_mul(1000);
    let poll_timeout = if idle_limit_ms > 0 {
        Some(Duration::from_secs(30).min(cfg.limits.ws_idle_timeout))
    } else {
        None
    };
    let _ = reader.get_ref().set_read_timeout(poll_timeout);
    let _ = tcp.set_read_timeout(poll_timeout);

    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    reader.get_mut().write_all(handshake.as_bytes())?;
    reader.get_mut().flush()?;

    let active_now = cfg.limits.active_ws.load(Ordering::Relaxed);
    eprintln!(
        "[ws-bridge] tunnel opened ({client_ip} <-> {}, active={active_now}/{})",
        cfg.tmsrv_addr, cfg.limits.max_ws
    );

    let t0 = Instant::now();
    let last_activity_ms = Arc::new(AtomicU64::new(0));
    let ws_writer = Arc::new(Mutex::new(reader.get_ref().try_clone()?));
    let mut tcp_reader = tcp.try_clone()?;

    // Thread: TMSrv TCP -> Browser WS binary frames
    let ws_writer_down = Arc::clone(&ws_writer);
    let last_act_down = Arc::clone(&last_activity_ms);
    let t_down = thread::spawn(move || {
        let mut buf = [0u8; 32768];
        loop {
            match tcp_reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    touch_activity(&last_act_down, t0);
                    let Ok(mut w) = ws_writer_down.lock() else {
                        break;
                    };
                    if write_ws_frame(&mut w, 0x02, &buf[..n]).is_err() {
                        break;
                    }
                }
                Err(e) if is_timeout_error(&e) => {
                    if is_idle_expired(t0, &last_act_down, idle_limit_ms) {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        if let Ok(mut w) = ws_writer_down.lock() {
            let _ = write_ws_frame(&mut w, 0x08, &[]);
            let _ = w.shutdown(Shutdown::Both);
        }
    });

    // Current thread: Browser WS -> TMSrv TCP
    loop {
        match read_ws_frame(&mut reader) {
            Ok(Some((0x00..=0x02, data))) => {
                touch_activity(&last_activity_ms, t0);
                if !data.is_empty() && tcp.write_all(&data).is_err() {
                    break;
                }
            }
            Ok(Some((0x09, ping_data))) => {
                touch_activity(&last_activity_ms, t0);
                if let Ok(mut w) = ws_writer.lock() {
                    let _ = write_ws_frame(&mut w, 0x0A, &ping_data);
                }
            }
            Ok(Some((0x0A, _))) => {
                touch_activity(&last_activity_ms, t0);
            }
            Ok(Some((0x08, _))) | Ok(None) => break,
            Ok(Some(_)) => {}
            Err(e) if is_timeout_error(&e) => {
                if is_idle_expired(t0, &last_activity_ms, idle_limit_ms) {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let _ = tcp.shutdown(Shutdown::Both);
    let _ = t_down.join();
    eprintln!("[ws-bridge] tunnel closed ({client_ip})");
    Ok(())
}

fn is_timeout_error(err: &io::Error) -> bool {
    matches!(err.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut)
}

fn touch_activity(last_activity_ms: &AtomicU64, t0: Instant) {
    let now_ms = t0.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    last_activity_ms.fetch_max(now_ms, Ordering::Relaxed);
}

fn is_idle_expired_at(now_ms: u64, last_ms: u64, idle_limit_ms: u64) -> bool {
    idle_limit_ms > 0 && now_ms.saturating_sub(last_ms) >= idle_limit_ms
}

fn is_idle_expired(t0: Instant, last_activity_ms: &AtomicU64, idle_limit_ms: u64) -> bool {
    let now_ms = t0.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let last_ms = last_activity_ms.load(Ordering::Relaxed);
    is_idle_expired_at(now_ms, last_ms, idle_limit_ms)
}

// ---------------------------------------------------------------------------
// Asset Indexing & Core Pack Builder
// ---------------------------------------------------------------------------
fn should_skip_asset(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    lower.ends_with(".exe")
        || lower.ends_with(".dll")
        || lower.ends_with(".pdb")
        || lower.ends_with(".avi")
        || lower.ends_with(".log")
}

fn is_core_asset(rel: &str) -> bool {
    let lower = rel.to_ascii_lowercase();
    if lower == "font/freesans.ttf" {
        return true;
    }
    if lower.starts_with("shader/") {
        return true;
    }
    if !lower.contains('/') {
        return !lower.ends_with(".exe")
            && !lower.ends_with(".dll")
            && !lower.ends_with(".avi")
            && !lower.ends_with(".log")
            && lower != "missionitems.bin";
    }
    if lower.starts_with("ui/")
        && (lower.ends_with(".bin")
            || lower.ends_with(".txt")
            || lower.ends_with(".pane")
            || lower.ends_with(".panel")
            || lower.ends_with(".wyp")
            || lower.ends_with(".cur")
            || lower.ends_with(".csv")
            || lower.ends_with(".guimat"))
    {
        return true;
    }
    if lower.starts_with("mesh/") && (lower.ends_with(".bin") || lower.ends_with(".txt") || lower.ends_with(".dat")) {
        return true;
    }
    if lower.starts_with("effect/") && (lower.ends_with(".bin") || lower.ends_with(".txt")) {
        return true;
    }
    if lower.starts_with("env/")
        && (lower.ends_with(".bin")
            || lower.ends_with(".txt")
            || lower.ends_with(".dat")
            || lower.ends_with(".trn")
            || lower.ends_with(".map"))
    {
        return true;
    }
    if lower.starts_with("lang/") {
        return true;
    }
    if lower == "sound/soundlist.txt" || lower == "ui/minimap.wyt" {
        return true;
    }
    false
}

/// Esqueletos (`.bon` usados no `BoneAni4.txt`, <= 256 KiB) e animações (`.ani`) carregados
/// uma única vez no boot pelo `MeshManager::InitBoneAnimation`.
fn is_anim_asset(rel: &str, size: u64) -> bool {
    let lower = rel.to_ascii_lowercase();
    if !lower.starts_with("mesh/") {
        return false;
    }
    lower.ends_with(".ani") || (lower.ends_with(".bon") && size <= 256 * 1024)
}

fn walk_assets(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf, u64, u128)>) {
    let Ok(entries) = fs::read_dir(cur) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_assets(root, &path, out);
        } else if let Ok(rel) = path.strip_prefix(root) {
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            if should_skip_asset(&rel_str) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                let mtime_nanos = meta
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |d| d.as_nanos());
                out.push((rel_str, path, meta.len(), mtime_nanos));
            }
        }
    }
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

fn build_index(assets_dir: &Path, font_path: &Path) -> (Vec<u8>, Vec<u8>, Vec<u8>, HashMap<String, PathBuf>) {
    let mut files = Vec::new();
    walk_assets(assets_dir, assets_dir, &mut files);
    if font_path.is_file()
        && let Ok(meta) = fs::metadata(font_path)
    {
        let mtime_nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos());
        files.push((
            String::from("Font/FreeSans.ttf"),
            font_path.to_path_buf(),
            meta.len(),
            mtime_nanos,
        ));
    }
    files.sort_by_key(|a| a.0.to_ascii_lowercase());

    let mut ci_assets = HashMap::with_capacity(files.len());
    let mut core_pack = Vec::with_capacity(32 * 1024 * 1024);
    let mut anim_pack = Vec::with_capacity(40 * 1024 * 1024);
    let mut core_count = 0usize;
    let mut anim_count = 0usize;
    let mut assets_tag_input = Vec::with_capacity(files.len() * 48);

    let mut manifest = String::with_capacity(files.len() * 48);
    manifest.push_str("{\"corePackBytes\":");
    let mut entries_json = String::with_capacity(files.len() * 48);
    entries_json.push_str(",\"files\":[");

    for (idx, (rel, full, size, mtime_nanos)) in files.iter().enumerate() {
        ci_assets.insert(rel.to_ascii_lowercase(), full.clone());
        assets_tag_input.extend_from_slice(rel.as_bytes());
        assets_tag_input.push(0);
        assets_tag_input.extend_from_slice(&size.to_le_bytes());
        assets_tag_input.extend_from_slice(&mtime_nanos.to_le_bytes());
        let is_core = is_core_asset(rel);
        let is_anim = !is_core && is_anim_asset(rel, *size);
        let mut pack_kind = 0u8;
        if is_core && let Ok(data) = fs::read(full) {
            let rel_b = rel.as_bytes();
            core_pack.extend_from_slice(&(rel_b.len() as u32).to_le_bytes());
            core_pack.extend_from_slice(rel_b);
            core_pack.extend_from_slice(&(data.len() as u32).to_le_bytes());
            core_pack.extend_from_slice(&data);
            core_count += 1;
            pack_kind = 1;
        } else if is_anim && let Ok(data) = fs::read(full) {
            let rel_b = rel.as_bytes();
            anim_pack.extend_from_slice(&(rel_b.len() as u32).to_le_bytes());
            anim_pack.extend_from_slice(rel_b);
            anim_pack.extend_from_slice(&(data.len() as u32).to_le_bytes());
            anim_pack.extend_from_slice(&data);
            anim_count += 1;
            pack_kind = 2;
        }
        if idx > 0 {
            entries_json.push(',');
        }
        entries_json.push_str("{\"p\":\"");
        entries_json.push_str(&json_escape(rel));
        entries_json.push_str("\",\"s\":");
        entries_json.push_str(&size.to_string());
        if pack_kind != 0 {
            entries_json.push_str(",\"c\":");
            entries_json.push(char::from(b'0' + pack_kind));
        }
        entries_json.push('}');
    }
    entries_json.push_str("]}");
    let core_pack_hash = hex_digest_short(&core_pack);
    let anim_pack_hash = hex_digest_short(&anim_pack);
    let assets_tag = hex_digest_short(&assets_tag_input);
    manifest.push_str(&core_pack.len().to_string());
    manifest.push_str(",\"corePackEtag\":\"");
    manifest.push_str(&core_pack_hash);
    manifest.push_str("\",\"animPackBytes\":");
    manifest.push_str(&anim_pack.len().to_string());
    manifest.push_str(",\"animPackEtag\":\"");
    manifest.push_str(&anim_pack_hash);
    manifest.push_str("\",\"assetsTag\":\"");
    manifest.push_str(&assets_tag);
    manifest.push('"');
    manifest.push_str(&entries_json);

    eprintln!(
        "[ws-bridge] indexed {} assets (tag={}); core.pack = {} files ({:.2} MiB raw), anim.pack = {} files ({:.2} MiB raw)",
        files.len(),
        assets_tag,
        core_count,
        core_pack.len() as f64 / (1024.0 * 1024.0),
        anim_count,
        anim_pack.len() as f64 / (1024.0 * 1024.0),
    );
    (manifest.into_bytes(), core_pack, anim_pack, ci_assets)
}

// ---------------------------------------------------------------------------
// HTTP Helpers (Gzip, ETag 304, Range 206, Security Headers & Origin Policy)
// ---------------------------------------------------------------------------
fn mime_for(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") || lower.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if lower.ends_with(".wasm") {
        "application/wasm"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else if lower.ends_with(".wav") {
        "audio/wav"
    } else if lower.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let mut out = base.to_path_buf();
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(p) => out.push(p),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(out)
}

fn normalize_origin(origin: &str) -> String {
    origin.trim().trim_end_matches('/').to_ascii_lowercase()
}

fn is_origin_allowed(allowed: &[String], origin_hdr: Option<&String>) -> bool {
    if allowed.is_empty() {
        return true;
    }
    let Some(orig) = origin_hdr else {
        return false;
    };
    let norm = normalize_origin(orig);
    allowed.iter().any(|a| a == &norm)
}

fn cors_header_value(allowed: &[String], origin_hdr: Option<&String>) -> Option<String> {
    if allowed.is_empty() {
        return Some(String::from("*"));
    }
    let orig = origin_hdr?;
    let norm = normalize_origin(orig);
    if allowed.iter().any(|a| a == &norm) {
        Some(orig.trim().to_string())
    } else {
        None
    }
}

fn client_ip(stream: &TcpStream, headers: &HashMap<String, String>, trust_proxy: bool) -> String {
    if trust_proxy {
        if let Some(xff) = headers.get("x-forwarded-for")
            && let Some(first) = xff.split(',').next().map(str::trim)
            && !first.is_empty()
        {
            return first.to_string();
        }
        if let Some(xri) = headers.get("x-real-ip") {
            let trimmed = xri.trim();
            if !trimmed.is_empty() {
                return trimmed.to_string();
            }
        }
    }
    stream
        .peer_addr()
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| String::from("unknown"))
}

fn read_line_bounded(reader: &mut BufReader<TcpStream>, max_len: usize) -> io::Result<Option<String>> {
    let mut buf = String::new();
    let n = reader.take((max_len + 1) as u64).read_line(&mut buf)?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "http header line exceeds limit",
        ));
    }
    Ok(Some(buf))
}

fn parse_range(rh: &str, total: usize) -> Option<(usize, usize)> {
    let spec = rh.strip_prefix("bytes=")?;
    if spec.contains(',') || total == 0 {
        return None;
    }
    let (s_str, e_str) = spec.split_once('-')?;
    if s_str.is_empty() {
        let suffix = e_str.parse::<usize>().ok()?;
        (suffix > 0).then(|| (total.saturating_sub(suffix), total - 1))
    } else {
        let start = s_str.parse::<usize>().ok()?;
        if start >= total {
            return None;
        }
        let end = if e_str.is_empty() {
            total - 1
        } else {
            e_str.parse::<usize>().ok()?.min(total - 1)
        };
        (start <= end).then_some((start, end))
    }
}

struct ResponseOpts<'a> {
    status: &'a str,
    content_type: &'a str,
    cache_ctrl: &'a str,
    etag: Option<&'a str>,
    is_head: bool,
    cors_origin: Option<&'a str>,
    use_gzip: bool,
}

fn send_http_full(
    stream: &mut TcpStream,
    opts: &ResponseOpts<'_>,
    raw: &[u8],
    gz: Option<&[u8]>,
    if_none_match: Option<&String>,
) -> io::Result<()> {
    if let Some(etag) = opts.etag
        && let Some(inm) = if_none_match
        && inm.split(',').any(|t| t.trim() == etag || t.trim() == "*")
    {
        let mut hdr = format!(
            "HTTP/1.1 304 Not Modified\r\n\
             ETag: {etag}\r\n\
             Cache-Control: {}\r\n\
             Vary: Accept-Encoding, Origin\r\n\
             X-Content-Type-Options: nosniff\r\n\
             Referrer-Policy: same-origin\r\n",
            opts.cache_ctrl
        );
        if let Some(co) = opts.cors_origin {
            hdr.push_str("Access-Control-Allow-Origin: ");
            hdr.push_str(co);
            hdr.push_str("\r\n");
        }
        hdr.push_str("Connection: close\r\n\r\n");
        stream.write_all(hdr.as_bytes())?;
        return stream.flush();
    }

    let (body, encoded_gz) = match (opts.use_gzip, gz) {
        (true, Some(compressed)) => (compressed, true),
        _ => (raw, false),
    };

    let mut hdr = format!(
        "HTTP/1.1 {}\r\n\
         Content-Type: {}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: {}\r\n\
         Vary: Accept-Encoding, Origin\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: same-origin\r\n\
         Cross-Origin-Resource-Policy: same-origin\r\n",
        opts.status,
        opts.content_type,
        body.len(),
        opts.cache_ctrl
    );
    if encoded_gz {
        hdr.push_str("Content-Encoding: gzip\r\n");
    }
    if let Some(etag) = opts.etag {
        hdr.push_str("ETag: ");
        hdr.push_str(etag);
        hdr.push_str("\r\n");
    }
    if let Some(co) = opts.cors_origin {
        hdr.push_str("Access-Control-Allow-Origin: ");
        hdr.push_str(co);
        hdr.push_str("\r\n");
    }
    hdr.push_str("Connection: close\r\n\r\n");
    stream.write_all(hdr.as_bytes())?;
    if !opts.is_head && !body.is_empty() {
        stream.write_all(body)?;
    }
    stream.flush()
}

fn send_plain_error(stream: &mut TcpStream, status: &str, msg: &str, is_head: bool) -> io::Result<()> {
    let opts = ResponseOpts {
        status,
        content_type: "text/plain; charset=utf-8",
        cache_ctrl: "no-store",
        etag: None,
        is_head,
        cors_origin: None,
        use_gzip: false,
    };
    send_http_full(stream, &opts, msg.as_bytes(), None, None)
}

fn send_http_asset(
    stream: &mut TcpStream,
    content_type: &str,
    cache_ctrl: &str,
    body: &[u8],
    headers: &HashMap<String, String>,
    is_head: bool,
    cors_origin: Option<&str>,
) -> io::Result<()> {
    let total = body.len();
    if let Some(rh) = headers.get("range") {
        if let Some((start, end)) = parse_range(rh, total) {
            let slice = &body[start..=end];
            let mut hdr = format!(
                "HTTP/1.1 206 Partial Content\r\n\
                 Content-Type: {content_type}\r\n\
                 Content-Length: {}\r\n\
                 Content-Range: bytes {start}-{end}/{total}\r\n\
                 Accept-Ranges: bytes\r\n\
                 Cache-Control: {cache_ctrl}\r\n\
                 X-Content-Type-Options: nosniff\r\n",
                slice.len()
            );
            if let Some(co) = cors_origin {
                hdr.push_str("Access-Control-Allow-Origin: ");
                hdr.push_str(co);
                hdr.push_str("\r\n");
            }
            hdr.push_str("Connection: close\r\n\r\n");
            stream.write_all(hdr.as_bytes())?;
            if !is_head {
                stream.write_all(slice)?;
            }
            return stream.flush();
        }
        let hdr = format!(
            "HTTP/1.1 416 Range Not Satisfiable\r\n\
             Content-Range: bytes */{total}\r\n\
             Content-Length: 0\r\n\
             Connection: close\r\n\r\n"
        );
        stream.write_all(hdr.as_bytes())?;
        return stream.flush();
    }

    let want_gz = accepts_gzip(headers) && is_compressible_mime(content_type);
    let gz_owned = if want_gz {
        gzip_bytes(body, Compression::fast())
    } else {
        None
    };
    let (wire, encoded_gz) = match gz_owned.as_deref() {
        Some(c) => (c, true),
        None => (body, false),
    };

    let mut hdr = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Accept-Ranges: bytes\r\n\
         Cache-Control: {cache_ctrl}\r\n\
         Vary: Accept-Encoding, Origin\r\n\
         X-Content-Type-Options: nosniff\r\n",
        wire.len()
    );
    if encoded_gz {
        hdr.push_str("Content-Encoding: gzip\r\n");
    }
    if let Some(co) = cors_origin {
        hdr.push_str("Access-Control-Allow-Origin: ");
        hdr.push_str(co);
        hdr.push_str("\r\n");
    }
    hdr.push_str("Connection: close\r\n\r\n");
    stream.write_all(hdr.as_bytes())?;
    if !is_head && !wire.is_empty() {
        stream.write_all(wire)?;
    }
    stream.flush()
}

struct ReqCtx<'a> {
    headers: &'a HashMap<String, String>,
    is_head: bool,
    cors_origin: Option<&'a str>,
}

fn serve_cached_file(
    cfg: &Config,
    full: &Path,
    content_type: &str,
    cache_ctrl: &str,
    stream: &mut TcpStream,
    ctx: &ReqCtx<'_>,
) -> io::Result<bool> {
    let Ok(meta) = fs::metadata(full) else {
        return Ok(false);
    };
    if !meta.is_file() {
        return Ok(false);
    }
    let mtime_nanos = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let size = meta.len();

    let want_gz = accepts_gzip(ctx.headers) && is_compressible_mime(content_type);
    let inm = ctx.headers.get("if-none-match");

    if let Ok(guard) = cfg.file_cache.read()
        && let Some(entry) = guard.get(full)
        && entry.mtime_nanos == mtime_nanos
        && entry.size == size
    {
        let opts = ResponseOpts {
            status: "200 OK",
            content_type,
            cache_ctrl,
            etag: Some(&entry.etag),
            is_head: ctx.is_head,
            cors_origin: ctx.cors_origin,
            use_gzip: want_gz,
        };
        send_http_full(stream, &opts, &entry.raw, entry.gz.as_deref(), inm)?;
        return Ok(true);
    }

    let Ok(raw) = fs::read(full) else {
        return Ok(false);
    };
    let gz = if is_compressible_mime(content_type) {
        gzip_bytes(&raw, Compression::default())
    } else {
        None
    };
    let etag = hex_etag(&raw);

    let opts = ResponseOpts {
        status: "200 OK",
        content_type,
        cache_ctrl,
        etag: Some(&etag),
        is_head: ctx.is_head,
        cors_origin: ctx.cors_origin,
        use_gzip: want_gz,
    };
    send_http_full(stream, &opts, &raw, gz.as_deref(), inm)?;

    if let Ok(mut guard) = cfg.file_cache.write() {
        if guard.len() > 128 {
            guard.clear();
        }
        guard.insert(
            full.to_path_buf(),
            CachedFile {
                mtime_nanos,
                size,
                raw,
                gz,
                etag,
            },
        );
    }
    Ok(true)
}

fn handle_client(stream: TcpStream, cfg: Arc<Config>) -> io::Result<()> {
    let _ = stream.set_read_timeout(Some(HTTP_READ_TIMEOUT));
    let mut reader = BufReader::new(stream);
    let Some(req_line) = read_line_bounded(&mut reader, MAX_HTTP_LINE_BYTES)? else {
        return Ok(());
    };
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return send_plain_error(reader.get_mut(), "400 Bad Request", "bad request", false);
    }
    let method = parts[0];
    let is_head = method == "HEAD";
    if method != "GET" && !is_head {
        return send_plain_error(
            reader.get_mut(),
            "405 Method Not Allowed",
            "only GET and HEAD allowed",
            false,
        );
    }
    // Note: query parameters (including any legacy ?host=&port=) are strictly ignored
    // so the bridge NEVER acts as an open SSRF proxy.
    let path_only = parts[1].split('?').next().unwrap_or("/");

    let mut headers = HashMap::new();
    for _ in 0..MAX_HTTP_HEADERS {
        let Some(line) = read_line_bounded(&mut reader, MAX_HTTP_LINE_BYTES)? else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    cfg.metrics.http_requests_total.fetch_add(1, Ordering::Relaxed);
    let ip = client_ip(reader.get_ref(), &headers, cfg.trust_proxy);
    let cors_origin = cors_header_value(&cfg.allowed_origins, headers.get("origin"));

    // WebSocket upgrade on /ws (strictly pinned to cfg.tmsrv_addr)
    if path_only == "/ws" {
        let is_ws = headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if !is_ws {
            return send_plain_error(
                reader.get_mut(),
                "426 Upgrade Required",
                "websocket upgrade required",
                is_head,
            );
        }
        if !is_origin_allowed(&cfg.allowed_origins, headers.get("origin")) {
            cfg.metrics.ws_rejected_origin_total.fetch_add(1, Ordering::Relaxed);
            eprintln!("[ws-bridge] rejected WS origin {:?} from {ip}", headers.get("origin"));
            return send_plain_error(reader.get_mut(), "403 Forbidden", "origin not allowed", is_head);
        }
        let ver_ok = headers.get("sec-websocket-version").is_none_or(|v| v.trim() == "13");
        let Some(key) = headers.get("sec-websocket-key").filter(|k| k.trim().len() == 24) else {
            return send_plain_error(
                reader.get_mut(),
                "400 Bad Request",
                "invalid sec-websocket-key",
                is_head,
            );
        };
        if !ver_ok {
            return send_plain_error(
                reader.get_mut(),
                "400 Bad Request",
                "unsupported websocket version",
                is_head,
            );
        }
        if !cfg.limits.check_rate(&ip) {
            cfg.metrics.ws_rejected_rate_total.fetch_add(1, Ordering::Relaxed);
            eprintln!("[ws-bridge] rate-limited WS upgrade from {ip}");
            return send_plain_error(
                reader.get_mut(),
                "429 Too Many Requests",
                "too many websocket upgrade attempts",
                is_head,
            );
        }
        let guard = match cfg.limits.try_acquire_ws(&ip) {
            Ok(g) => g,
            Err(reason) => {
                cfg.metrics.ws_rejected_limit_total.fetch_add(1, Ordering::Relaxed);
                eprintln!("[ws-bridge] rejected WS from {ip}: {reason}");
                return send_plain_error(reader.get_mut(), "503 Service Unavailable", reason, is_head);
            }
        };
        let key_owned = key.clone();
        return handle_websocket(reader, &key_owned, &ip, &cfg, guard);
    }

    let is_loopback_peer = reader.get_ref().peer_addr().is_ok_and(|a| a.ip().is_loopback());
    let stream = reader.get_mut();
    let want_gz = accepts_gzip(&headers);
    let inm = headers.get("if-none-match");
    let cors_ref = cors_origin.as_deref();
    let req_ctx = ReqCtx {
        headers: &headers,
        is_head,
        cors_origin: cors_ref,
    };

    match path_only {
        "/metrics" => {
            if !is_loopback_peer {
                return send_plain_error(stream, "403 Forbidden", "metrics are loopback-only", is_head);
            }
            let body = render_prometheus_metrics(&cfg);
            let opts = ResponseOpts {
                status: "200 OK",
                content_type: "text/plain; version=0.0.4; charset=utf-8",
                cache_ctrl: "no-store",
                etag: None,
                is_head,
                cors_origin: None,
                use_gzip: false,
            };
            send_http_full(stream, &opts, body.as_bytes(), None, None)
        }
        "/healthz" => {
            let body = format!(
                "{{\"status\":\"ok\",\"active_ws\":{},\"max_ws\":{},\"assets\":{}}}",
                cfg.limits.active_ws.load(Ordering::Relaxed),
                cfg.limits.max_ws,
                cfg.ci_assets.len()
            );
            let opts = ResponseOpts {
                status: "200 OK",
                content_type: "application/json; charset=utf-8",
                cache_ctrl: "no-store",
                etag: None,
                is_head,
                cors_origin: cors_ref,
                use_gzip: false,
            };
            send_http_full(stream, &opts, body.as_bytes(), None, None)
        }
        "/" | "/index.html" | "/jogar" | "/jogar/" => {
            let p = cfg.web_dir.join("index.html");
            if serve_cached_file(&cfg, &p, "text/html; charset=utf-8", "no-cache", stream, &req_ctx)? {
                return Ok(());
            }
            send_plain_error(stream, "404 Not Found", "index.html not found", is_head)
        }
        "/play" | "/play/" => {
            let hdr =
                "HTTP/1.1 301 Moved Permanently\r\nLocation: /jogar\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            stream.write_all(hdr.as_bytes())?;
            stream.flush()
        }
        "/manifest.json" => {
            let opts = ResponseOpts {
                status: "200 OK",
                content_type: "application/json; charset=utf-8",
                cache_ctrl: "no-cache",
                etag: Some(&cfg.manifest_etag),
                is_head,
                cors_origin: cors_ref,
                use_gzip: want_gz,
            };
            send_http_full(stream, &opts, &cfg.manifest_json, cfg.manifest_json_gz.as_deref(), inm)
        }
        "/pack/core.pack" => {
            let opts = ResponseOpts {
                status: "200 OK",
                content_type: "application/octet-stream",
                cache_ctrl: "public, max-age=3600",
                etag: Some(&cfg.core_pack_etag),
                is_head,
                cors_origin: cors_ref,
                use_gzip: want_gz,
            };
            send_http_full(stream, &opts, &cfg.core_pack, cfg.core_pack_gz.as_deref(), inm)
        }
        "/pack/anim.pack" => {
            let opts = ResponseOpts {
                status: "200 OK",
                content_type: "application/octet-stream",
                cache_ctrl: "public, max-age=3600",
                etag: Some(&cfg.anim_pack_etag),
                is_head,
                cors_origin: cors_ref,
                use_gzip: want_gz,
            };
            send_http_full(stream, &opts, &cfg.anim_pack, cfg.anim_pack_gz.as_deref(), inm)
        }
        "/favicon.ico" => {
            let opts = ResponseOpts {
                status: "204 No Content",
                content_type: "image/x-icon",
                cache_ctrl: "public, max-age=86400",
                etag: None,
                is_head: true,
                cors_origin: cors_ref,
                use_gzip: false,
            };
            send_http_full(stream, &opts, &[], None, None)
        }
        p if p.starts_with("/dist/") => {
            let rel = url_decode(&p[6..]);
            if let Some(full) = safe_join(&cfg.dist_dir, &rel)
                && serve_cached_file(&cfg, &full, mime_for(&rel), "no-cache", stream, &req_ctx)?
            {
                return Ok(());
            }
            send_plain_error(stream, "404 Not Found", "dist asset not found", is_head)
        }
        p if p.starts_with("/assets/") => {
            let rel = url_decode(&p[8..]).replace('\\', "/");
            let key = rel.trim_start_matches('/').to_ascii_lowercase();
            if let Some(full) = cfg.ci_assets.get(&key)
                && let Ok(b) = fs::read(full)
            {
                return send_http_asset(
                    stream,
                    mime_for(&rel),
                    "public, max-age=86400",
                    &b,
                    &headers,
                    is_head,
                    cors_ref,
                );
            }
            send_plain_error(stream, "404 Not Found", "asset not found", is_head)
        }
        p => {
            let rel = url_decode(p.trim_start_matches('/'));
            if let Some(full) = safe_join(&cfg.web_dir, &rel)
                && serve_cached_file(&cfg, &full, mime_for(&rel), "no-cache", stream, &req_ctx)?
            {
                return Ok(());
            }
            send_plain_error(stream, "404 Not Found", "not found", is_head)
        }
    }
}

fn main() -> io::Result<()> {
    let mut listen_addr = String::from("0.0.0.0:8080");
    let mut tmsrv_addr = String::from("127.0.0.1:8281");
    let mut web_dir = PathBuf::from("web");
    let mut dist_dir = PathBuf::from("build/wasm-webgpu/client");
    let mut assets_dir = PathBuf::from("build/derust-cliente/Derust");
    let mut font_path = PathBuf::from("/usr/share/fonts/truetype/freefont/FreeSans.ttf");
    let mut allowed_origins: Vec<String> = Vec::new();
    let mut trust_proxy = false;
    let mut proxy_protocol = false;
    let mut max_ws: usize = 512;
    let mut max_ws_per_ip: usize = 8;
    let mut ws_rate_per_10s: usize = 20;
    let mut ws_idle_secs: u64 = 300;

    let args: Vec<String> = env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--listen" if i + 1 < args.len() => {
                listen_addr = args[i + 1].clone();
                i += 2;
            }
            "--tmsrv" if i + 1 < args.len() => {
                tmsrv_addr = args[i + 1].clone();
                i += 2;
            }
            "--web" if i + 1 < args.len() => {
                web_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--dist" if i + 1 < args.len() => {
                dist_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--assets" if i + 1 < args.len() => {
                assets_dir = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--font" if i + 1 < args.len() => {
                font_path = PathBuf::from(&args[i + 1]);
                i += 2;
            }
            "--allowed-origin" if i + 1 < args.len() => {
                for part in args[i + 1].split(',') {
                    let norm = normalize_origin(part);
                    if !norm.is_empty() {
                        allowed_origins.push(norm);
                    }
                }
                i += 2;
            }
            "--trust-proxy" => {
                trust_proxy = true;
                i += 1;
            }
            "--proxy-protocol" => {
                proxy_protocol = true;
                i += 1;
            }
            "--max-ws" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<usize>()
                    && v > 0
                {
                    max_ws = v;
                }
                i += 2;
            }
            "--max-ws-per-ip" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<usize>()
                    && v > 0
                {
                    max_ws_per_ip = v;
                }
                i += 2;
            }
            "--ws-rate-limit" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<usize>() {
                    ws_rate_per_10s = v;
                }
                i += 2;
            }
            "--ws-idle-secs" if i + 1 < args.len() => {
                if let Ok(v) = args[i + 1].parse::<u64>() {
                    ws_idle_secs = v;
                }
                i += 2;
            }
            _ => i += 1,
        }
    }

    let t0 = Instant::now();
    let (manifest_json, core_pack, anim_pack, ci_assets) = build_index(&assets_dir, &font_path);
    let manifest_json_gz = gzip_bytes(&manifest_json, Compression::default());
    let manifest_etag = hex_etag(&manifest_json);
    let core_pack_gz = gzip_bytes(&core_pack, Compression::fast());
    let core_pack_etag = hex_etag(&core_pack);
    let anim_pack_gz = gzip_bytes(&anim_pack, Compression::fast());
    let anim_pack_etag = hex_etag(&anim_pack);

    eprintln!(
        "[ws-bridge] gzip ready in {:.2}s: core.pack {:.2} -> {:.2} MiB, anim.pack {:.2} -> {:.2} MiB, manifest {:.0} -> {:.0} KiB",
        t0.elapsed().as_secs_f64(),
        core_pack.len() as f64 / (1024.0 * 1024.0),
        core_pack_gz.as_ref().map_or(core_pack.len(), Vec::len) as f64 / (1024.0 * 1024.0),
        anim_pack.len() as f64 / (1024.0 * 1024.0),
        anim_pack_gz.as_ref().map_or(anim_pack.len(), Vec::len) as f64 / (1024.0 * 1024.0),
        manifest_json.len() as f64 / 1024.0,
        manifest_json_gz.as_ref().map_or(manifest_json.len(), Vec::len) as f64 / 1024.0,
    );

    let cfg = Arc::new(Config {
        tmsrv_addr: tmsrv_addr.clone(),
        web_dir,
        dist_dir,
        manifest_json,
        manifest_json_gz,
        manifest_etag,
        core_pack,
        core_pack_gz,
        core_pack_etag,
        anim_pack,
        anim_pack_gz,
        anim_pack_etag,
        ci_assets,
        file_cache: RwLock::new(HashMap::new()),
        allowed_origins: allowed_origins.clone(),
        trust_proxy,
        proxy_protocol,
        limits: Arc::new(Limits::new(max_ws, max_ws_per_ip, ws_rate_per_10s, ws_idle_secs)),
        metrics: Metrics::default(),
    });

    let listener = TcpListener::bind(&listen_addr)?;
    let origin_mode = if allowed_origins.is_empty() {
        String::from("dev-any")
    } else {
        allowed_origins.join(",")
    };
    eprintln!(
        "[ws-bridge] HTTP + WS listening on http://{listen_addr} (WS /ws -> {tmsrv_addr} pinned, max_ws={max_ws}, per_ip={max_ws_per_ip}, rate={ws_rate_per_10s}/10s, origins={origin_mode}, trust_proxy={trust_proxy}, proxy_protocol={proxy_protocol})"
    );

    for incoming in listener.incoming() {
        match incoming {
            Ok(stream) => {
                let cfg_c = Arc::clone(&cfg);
                thread::spawn(move || {
                    let _ = handle_client(stream, cfg_c);
                });
            }
            Err(e) => eprintln!("[ws-bridge] accept error: {e}"),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::read::GzDecoder;

    #[test]
    fn rfc6455_websocket_accept_vector() {
        let mut s = String::from("dGhlIHNhbXBsZSBub25jZQ==");
        s.push_str(WS_GUID);
        let accept = base64_encode(&sha1(s.as_bytes()));
        assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }

    #[test]
    fn gzip_roundtrip_and_shrink() {
        let sample = "Derust WYD WebGPU browser client payload ".repeat(64);
        let gz = gzip_bytes(sample.as_bytes(), Compression::default()).expect("should compress");
        assert!(gz.len() < sample.len() / 4);
        assert_eq!(&gz[..2], &[0x1f, 0x8b]);
        let mut dec = GzDecoder::new(&gz[..]);
        let mut out = Vec::new();
        dec.read_to_end(&mut out).expect("valid gzip");
        assert_eq!(out, sample.as_bytes());
    }

    #[test]
    fn range_parsing_edge_cases() {
        assert_eq!(parse_range("bytes=0-1023", 10000), Some((0, 1023)));
        assert_eq!(parse_range("bytes=500-", 1000), Some((500, 999)));
        assert_eq!(parse_range("bytes=-100", 1000), Some((900, 999)));
        assert_eq!(parse_range("bytes=0-99999", 1000), Some((0, 999)));
        assert_eq!(parse_range("bytes=1000-1005", 1000), None);
        assert_eq!(parse_range("bytes=500-400", 1000), None);
        assert_eq!(parse_range("bytes=0-10,20-30", 1000), None);
    }

    #[test]
    fn origin_allowlist_enforcement() {
        assert!(is_origin_allowed(&[], None));
        let allowed = vec![String::from("https://wyd.example.com")];
        assert!(!is_origin_allowed(&allowed, None));
        assert!(is_origin_allowed(
            &allowed,
            Some(&String::from("https://WYD.EXAMPLE.COM/"))
        ));
        assert!(!is_origin_allowed(
            &allowed,
            Some(&String::from("https://evil.example.com"))
        ));
    }

    #[test]
    fn ws_limits_raii_and_rate_limiter() {
        let lim = Arc::new(Limits::new(2, 1, 2, 60));
        assert!(lim.check_rate("10.0.0.1"));
        assert!(lim.check_rate("10.0.0.1"));
        assert!(!lim.check_rate("10.0.0.1"));
        assert!(lim.check_rate("10.0.0.2"));

        let g1 = lim.try_acquire_ws("10.0.0.1").expect("slot 1");
        assert!(lim.try_acquire_ws("10.0.0.1").is_err()); // per-ip cap
        let g2 = lim.try_acquire_ws("10.0.0.2").expect("slot 2");
        assert!(lim.try_acquire_ws("10.0.0.3").is_err()); // global cap
        drop(g1);
        assert!(lim.try_acquire_ws("10.0.0.1").is_ok());
        drop(g2);
        assert_eq!(lim.active_ws.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn prometheus_metrics_render_format() {
        let cfg = Config {
            tmsrv_addr: String::from("127.0.0.1:8281"),
            web_dir: PathBuf::from("web"),
            dist_dir: PathBuf::from("dist"),
            manifest_json: Vec::new(),
            manifest_json_gz: None,
            manifest_etag: String::from("\"abc\""),
            core_pack: vec![0u8; 1024],
            core_pack_gz: Some(vec![0u8; 256]),
            core_pack_etag: String::from("\"def\""),
            anim_pack: vec![0u8; 512],
            anim_pack_gz: Some(vec![0u8; 128]),
            anim_pack_etag: String::from("\"ghi\""),
            ci_assets: HashMap::new(),
            file_cache: RwLock::new(HashMap::new()),
            allowed_origins: Vec::new(),
            trust_proxy: false,
            proxy_protocol: false,
            limits: Arc::new(Limits::new(512, 8, 20, 300)),
            metrics: Metrics::default(),
        };
        let text = render_prometheus_metrics(&cfg);
        assert!(text.contains("derust_ws_bridge_up 1"));
        assert!(text.contains("derust_ws_bridge_max_connections 512"));
        assert!(text.contains("derust_ws_bridge_core_pack_bytes{encoding=\"raw\"} 1024"));
        assert!(text.contains("derust_ws_bridge_core_pack_bytes{encoding=\"gzip\"} 256"));
    }

    #[test]
    fn proxy_v1_header_formatting() {
        let dst_v4 = SocketAddr::from((Ipv4Addr::LOCALHOST, 8281));
        assert_eq!(
            format_proxy_v1_header("203.0.113.42", 54321, dst_v4),
            "PROXY TCP4 203.0.113.42 127.0.0.1 54321 8281\r\n"
        );
        assert_eq!(
            format_proxy_v1_header("::ffff:198.51.100.7", 40000, dst_v4),
            "PROXY TCP4 198.51.100.7 127.0.0.1 40000 8281\r\n"
        );
        assert_eq!(
            format_proxy_v1_header("[2001:db8::9]", 12345, dst_v4),
            "PROXY TCP6 2001:db8::9 ::1 12345 8281\r\n"
        );
        assert_eq!(format_proxy_v1_header("unknown", 12345, dst_v4), "PROXY UNKNOWN\r\n");
    }

    #[test]
    fn idle_timeout_tracks_bidirectional_activity() {
        assert!(!is_idle_expired_at(299_999, 0, 300_000));
        assert!(is_idle_expired_at(300_000, 0, 300_000));
        // Client ping at 240s keeps tunnel alive past 300s even if TMSrv is silent.
        assert!(!is_idle_expired_at(360_000, 240_000, 300_000));
        // Idle limit 0 disables expiration completely.
        assert!(!is_idle_expired_at(10_000_000, 0, 0));
    }

    #[test]
    fn build_index_emits_deterministic_assets_tag_that_changes_on_update() {
        let dir = env::temp_dir().join(format!("ws_bridge_assets_tag_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("Mesh")).expect("mkdir");
        let asset = dir.join("Mesh/hero.msh");
        fs::write(&asset, b"mesh-v1").expect("write v1");

        let (m1, _, _, _) = build_index(&dir, &dir.join("missing.ttf"));
        let (m2, _, _, _) = build_index(&dir, &dir.join("missing.ttf"));
        assert_eq!(m1, m2);
        let s1 = String::from_utf8(m1).expect("utf8");
        assert!(s1.contains("\"assetsTag\":\""));
        assert!(s1.contains("\"animPackBytes\":"));

        fs::write(&asset, b"mesh-v2-longer").expect("write v2");
        let (m3, _, _, _) = build_index(&dir, &dir.join("missing.ttf"));
        let s3 = String::from_utf8(m3).expect("utf8");
        assert_ne!(s1, s3, "assetsTag must change when a lazy asset changes");

        // Verify .bon (<=256 KiB) and .ani go into anim.pack, while oversized .bon (>256 KiB) is skipped.
        fs::write(dir.join("Mesh/ch01.bon"), b"bone-data").expect("bon");
        fs::write(dir.join("Mesh/ch010001.ani"), b"ani-data").expect("ani");
        fs::write(dir.join("Mesh/tn.bon"), vec![0u8; 300 * 1024]).expect("big bon");
        let (m4, _, anim, _) = build_index(&dir, &dir.join("missing.ttf"));
        let s4 = String::from_utf8(m4).expect("utf8");
        assert!(!anim.is_empty(), "anim.pack must include small .bon and .ani");
        assert!(anim.len() < 1024, "oversized tn.bon must not enter anim.pack");
        assert!(s4.contains("\"c\":2"), "anim.pack entries should be tagged c=2");

        let _ = fs::remove_dir_all(&dir);
    }
}
