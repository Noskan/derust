#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

struct Config {
    tmsrv_addr: String,
    web_dir: PathBuf,
    dist_dir: PathBuf,
    manifest_json: String,
    core_pack: Vec<u8>,
    ci_assets: HashMap<String, PathBuf>,
}

// ---------------------------------------------------------------------------
// Minimal RFC 3174 SHA-1 + Base64 (for RFC 6455 Sec-WebSocket-Accept)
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
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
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

fn base64_encode(data: &[u8]) -> String {
    const LUT: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(LUT[((triple >> 18) & 0x3F) as usize] as char);
        out.push(LUT[((triple >> 12) & 0x3F) as usize] as char);
        out.push(if chunk.len() > 1 {
            LUT[((triple >> 6) & 0x3F) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            LUT[(triple & 0x3F) as usize] as char
        } else {
            '='
        });
    }
    out
}

// ---------------------------------------------------------------------------
// RFC 6455 Binary WebSocket Framing
// ---------------------------------------------------------------------------
fn write_ws_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut hdr = Vec::with_capacity(10);
    hdr.push(0x80 | (opcode & 0x0F));
    let len = payload.len();
    if len <= 125 {
        hdr.push(len as u8);
    } else if len <= 65535 {
        hdr.push(126);
        hdr.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        hdr.push(127);
        hdr.extend_from_slice(&(len as u64).to_be_bytes());
    }
    stream.write_all(&hdr)?;
    if !payload.is_empty() {
        stream.write_all(payload)?;
    }
    stream.flush()
}

fn read_ws_frame(reader: &mut BufReader<TcpStream>) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut b2 = [0u8; 2];
    if let Err(e) = reader.read_exact(&mut b2) {
        if e.kind() == io::ErrorKind::UnexpectedEof || e.kind() == io::ErrorKind::ConnectionReset {
            return Ok(None);
        }
        return Err(e);
    }
    let opcode = b2[0] & 0x0F;
    let masked = (b2[1] & 0x80) != 0;
    let len7 = (b2[1] & 0x7F) as u64;
    let payload_len: usize = match len7 {
        0..=125 => len7 as usize,
        126 => {
            let mut ext = [0u8; 2];
            reader.read_exact(&mut ext)?;
            u16::from_be_bytes(ext) as usize
        }
        _ => {
            let mut ext = [0u8; 8];
            reader.read_exact(&mut ext)?;
            u64::from_be_bytes(ext) as usize
        }
    };
    if payload_len > 16 * 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "ws frame too large"));
    }
    let mut mask = [0u8; 4];
    if masked {
        reader.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        reader.read_exact(&mut payload)?;
    }
    if masked {
        for (i, byte) in payload.iter_mut().enumerate() {
            *byte ^= mask[i & 3];
        }
    }
    Ok(Some((opcode, payload)))
}

fn handle_websocket(mut reader: BufReader<TcpStream>, ws_key: &str, tmsrv_addr: &str) -> io::Result<()> {
    let mut accept_in = String::with_capacity(ws_key.len() + WS_GUID.len());
    accept_in.push_str(ws_key.trim());
    accept_in.push_str(WS_GUID);
    let accept = base64_encode(&sha1(accept_in.as_bytes()));

    let mut tcp = match TcpStream::connect(tmsrv_addr) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[ws-bridge] failed to connect to TMSrv {tmsrv_addr}: {e}");
            let resp = "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = reader.get_mut().write_all(resp.as_bytes());
            return Ok(());
        }
    };
    let _ = tcp.set_nodelay(true);
    let _ = reader.get_ref().set_nodelay(true);

    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    reader.get_mut().write_all(handshake.as_bytes())?;
    reader.get_mut().flush()?;

    eprintln!("[ws-bridge] tunnel opened <-> {tmsrv_addr}");

    let mut ws_writer = reader.get_ref().try_clone()?;
    let mut tcp_reader = tcp.try_clone()?;

    // Thread: TMSrv TCP -> Browser WS binary frames
    let t_down = thread::spawn(move || {
        let mut buf = [0u8; 32768];
        loop {
            match tcp_reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if write_ws_frame(&mut ws_writer, 0x02, &buf[..n]).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        let _ = write_ws_frame(&mut ws_writer, 0x08, &[]);
        let _ = ws_writer.shutdown(Shutdown::Both);
    });

    // Current thread: Browser WS -> TMSrv TCP
    let mut ws_ctrl_writer = reader.get_ref().try_clone()?;
    loop {
        match read_ws_frame(&mut reader) {
            Ok(Some((0x00..=0x02, data))) => {
                if !data.is_empty() && tcp.write_all(&data).is_err() {
                    break;
                }
            }
            Ok(Some((0x09, ping_data))) => {
                let _ = write_ws_frame(&mut ws_ctrl_writer, 0x0A, &ping_data);
            }
            Ok(Some((0x08, _))) | Ok(None) | Err(_) => break,
            Ok(Some(_)) => {}
        }
    }

    let _ = tcp.shutdown(Shutdown::Both);
    let _ = t_down.join();
    eprintln!("[ws-bridge] tunnel closed");
    Ok(())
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
    // Root tables (ItemList.bin, SkillData.bin, HeightMap.dat, object.bin, sn*.bin, serverlist.bin, etc.)
    if !lower.contains('/') {
        return !lower.ends_with(".exe")
            && !lower.ends_with(".dll")
            && !lower.ends_with(".avi")
            && !lower.ends_with(".log")
            && lower != "missionitems.bin";
    }
    // Essential metadata tables & .rc.bin layouts in subfolders
    if lower.starts_with("ui/") && (lower.ends_with(".bin") || lower.ends_with(".txt")) {
        return true;
    }
    if lower.starts_with("mesh/") && (lower.ends_with(".bin") || lower.ends_with(".txt")) {
        return true;
    }
    if lower.starts_with("effect/") && (lower.ends_with(".bin") || lower.ends_with(".txt")) {
        return true;
    }
    if lower.starts_with("env/")
        && (lower.ends_with(".bin") || lower.ends_with(".txt") || lower == "env/attributemap.dat")
    {
        return true;
    }
    if lower == "sound/soundlist.txt" || lower == "ui/minimap.wyt" {
        return true;
    }
    false
}

fn walk_assets(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf, u64)>) {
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
                out.push((rel_str, path, meta.len()));
            }
        }
    }
}

fn build_index(assets_dir: &Path, font_path: &Path) -> (String, Vec<u8>, HashMap<String, PathBuf>) {
    let mut files = Vec::new();
    walk_assets(assets_dir, assets_dir, &mut files);
    if font_path.is_file()
        && let Ok(meta) = fs::metadata(font_path)
    {
        files.push(("Font/FreeSans.ttf".to_string(), font_path.to_path_buf(), meta.len()));
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));

    let mut ci_map = HashMap::with_capacity(files.len());
    let mut manifest = String::from("{\"files\":[");
    let mut core_pack = Vec::new();
    let mut core_count = 0usize;

    for (idx, (rel, full_path, size)) in files.iter().enumerate() {
        ci_map.insert(rel.to_ascii_lowercase(), full_path.clone());
        if idx > 0 {
            manifest.push(',');
        }
        let escaped = rel.replace('\\', "\\\\").replace('"', "\\\"");
        let core_flag = if is_core_asset(rel) { "true" } else { "false" };
        manifest.push_str(&format!("{{\"p\":\"{escaped}\",\"s\":{size},\"c\":{core_flag}}}"));

        if is_core_asset(rel)
            && let Ok(bytes) = fs::read(full_path)
        {
            let pbytes = rel.as_bytes();
            core_pack.extend_from_slice(&(pbytes.len() as u32).to_le_bytes());
            core_pack.extend_from_slice(pbytes);
            core_pack.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            core_pack.extend_from_slice(&bytes);
            core_count += 1;
        }
    }
    manifest.push_str(&format!(
        "],\"corePackBytes\":{},\"coreCount\":{}}}",
        core_pack.len(),
        core_count
    ));

    eprintln!(
        "[ws-bridge] indexed {} assets; core.pack = {} files ({:.2} MiB)",
        files.len(),
        core_count,
        core_pack.len() as f64 / (1024.0 * 1024.0)
    );
    (manifest, core_pack, ci_map)
}

// ---------------------------------------------------------------------------
// HTTP Static / Asset Handler
// ---------------------------------------------------------------------------
fn mime_for(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".html") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".js") {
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

fn send_http(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    cache_ctrl: &str,
    body: &[u8],
) -> io::Result<()> {
    let hdr = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: {cache_ctrl}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn send_http_range(
    stream: &mut TcpStream,
    content_type: &str,
    cache_ctrl: &str,
    body: &[u8],
    range_hdr: Option<&String>,
) -> io::Result<()> {
    let total = body.len();
    if let Some(rh) = range_hdr
        && let Some(spec) = rh.strip_prefix("bytes=")
        && !spec.contains(',')
        && let Some((s_str, e_str)) = spec.split_once('-')
    {
        let parsed = if s_str.is_empty() {
            e_str
                .parse::<usize>()
                .ok()
                .filter(|&suffix| suffix > 0 && total > 0)
                .map(|suffix| (total.saturating_sub(suffix), total - 1))
        } else {
            s_str.parse::<usize>().ok().and_then(|start| {
                if start >= total {
                    return None;
                }
                let end = if e_str.is_empty() {
                    total - 1
                } else {
                    e_str.parse::<usize>().ok()?.min(total - 1)
                };
                (start <= end).then_some((start, end))
            })
        };
        if let Some((start, end)) = parsed {
            let slice = &body[start..=end];
            let hdr = format!(
                "HTTP/1.1 206 Partial Content\r\n\
                 Content-Type: {content_type}\r\n\
                 Content-Length: {}\r\n\
                 Content-Range: bytes {start}-{end}/{total}\r\n\
                 Accept-Ranges: bytes\r\n\
                 Cache-Control: {cache_ctrl}\r\n\
                 Access-Control-Allow-Origin: *\r\n\
                 Connection: close\r\n\r\n",
                slice.len()
            );
            stream.write_all(hdr.as_bytes())?;
            stream.write_all(slice)?;
            return stream.flush();
        }
    }
    let hdr = format!(
        "HTTP/1.1 200 OK\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {total}\r\n\
         Accept-Ranges: bytes\r\n\
         Cache-Control: {cache_ctrl}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Connection: close\r\n\r\n"
    );
    stream.write_all(hdr.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle_client(stream: TcpStream, cfg: Arc<Config>) -> io::Result<()> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(stream);
    let mut req_line = String::new();
    if reader.read_line(&mut req_line)? == 0 {
        return Ok(());
    }
    let parts: Vec<&str> = req_line.split_whitespace().collect();
    if parts.len() < 2 {
        return Ok(());
    }
    let raw_target = parts[1];
    let path_only = raw_target.split('?').next().unwrap_or("/");

    let mut headers = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    // Check WebSocket upgrade on /ws
    if path_only == "/ws" {
        let is_ws = headers
            .get("upgrade")
            .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
        if is_ws && let Some(key) = headers.get("sec-websocket-key") {
            let _ = reader.get_ref().set_read_timeout(None);
            return handle_websocket(reader, key, &cfg.tmsrv_addr);
        }
    }

    let stream = reader.get_mut();
    match path_only {
        "/" | "/index.html" => {
            let p = cfg.web_dir.join("index.html");
            match fs::read(&p) {
                Ok(b) => send_http(stream, "200 OK", "text/html; charset=utf-8", "no-cache", &b),
                Err(_) => send_http(
                    stream,
                    "404 Not Found",
                    "text/plain",
                    "no-cache",
                    b"index.html not found",
                ),
            }
        }
        "/manifest.json" => send_http(
            stream,
            "200 OK",
            "application/json; charset=utf-8",
            "no-cache",
            cfg.manifest_json.as_bytes(),
        ),
        "/pack/core.pack" => send_http(
            stream,
            "200 OK",
            "application/octet-stream",
            "public, max-age=3600",
            &cfg.core_pack,
        ),
        p if p.starts_with("/dist/") => {
            let rel = url_decode(&p[6..]);
            if let Some(full) = safe_join(&cfg.dist_dir, &rel)
                && let Ok(b) = fs::read(&full)
            {
                return send_http(stream, "200 OK", mime_for(&rel), "no-cache", &b);
            }
            send_http(
                stream,
                "404 Not Found",
                "text/plain",
                "no-cache",
                b"dist asset not found",
            )
        }
        "/favicon.ico" => send_http(stream, "204 No Content", "image/x-icon", "public, max-age=86400", &[]),
        p if p.starts_with("/assets/") => {
            let rel = url_decode(&p[8..]).replace('\\', "/");
            let key = rel.trim_start_matches('/').to_ascii_lowercase();
            if let Some(full) = cfg.ci_assets.get(&key)
                && let Ok(b) = fs::read(full)
            {
                return send_http_range(
                    stream,
                    mime_for(&rel),
                    "public, max-age=86400",
                    &b,
                    headers.get("range"),
                );
            }
            send_http(stream, "404 Not Found", "text/plain", "no-cache", b"asset not found")
        }
        p => {
            let rel = url_decode(p.trim_start_matches('/'));
            if let Some(full) = safe_join(&cfg.web_dir, &rel)
                && full.is_file()
                && let Ok(b) = fs::read(&full)
            {
                return send_http(stream, "200 OK", mime_for(&rel), "no-cache", &b);
            }
            send_http(stream, "404 Not Found", "text/plain", "no-cache", b"not found")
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
            _ => i += 1,
        }
    }

    let (manifest_json, core_pack, ci_assets) = build_index(&assets_dir, &font_path);
    let cfg = Arc::new(Config {
        tmsrv_addr: tmsrv_addr.clone(),
        web_dir,
        dist_dir,
        manifest_json,
        core_pack,
        ci_assets,
    });

    let listener = TcpListener::bind(&listen_addr)?;
    eprintln!("[ws-bridge] HTTP + WS listening on http://{listen_addr} (WS /ws -> {tmsrv_addr})");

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

    #[test]
    fn rfc6455_websocket_accept_vector() {
        let mut s = String::from("dGhlIHNhbXBsZSBub25jZQ==");
        s.push_str(WS_GUID);
        let accept = base64_encode(&sha1(s.as_bytes()));
        assert_eq!(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    }
}
