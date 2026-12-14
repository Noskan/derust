//! Async TCP networking for `DBSrv` client link (`7514`) and `TMSrv` game clients (`8281`).

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::Duration;

use dbsrv_core::protocol::framer::PacketFramer;
use dbsrv_core::protocol::{INITCODE, MAX_SEND_BUFFER_SIZE};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

/// Events delivered from TCP reader/accept tasks to the main world loop.
#[derive(Debug)]
pub enum NetEvent {
    ClientConnected {
        peer_ip: Ipv4Addr,
        gen_id: u64,
        out_tx: mpsc::UnboundedSender<Vec<u8>>,
    },
    ClientPacket {
        gen_id: u64,
        raw: Vec<u8>,
    },
    ClientBadFrame {
        gen_id: u64,
    },
    ClientClosed {
        gen_id: u64,
    },
    DbPacket(Vec<u8>),
    DbDisconnected,
}

/// Outbound command queued for a per-socket writer task.
pub enum DbWriteCmd {
    Packet(Vec<u8>),
    DrainAndClose(tokio::sync::oneshot::Sender<()>),
}

/// Connects to `DBSrv`, sends `INITCODE`, spawns reader/writer tasks, and returns the DB writer channel.
pub async fn connect_dbsrv(
    addr: &str,
    port: u16,
    ev_tx: mpsc::UnboundedSender<NetEvent>,
) -> Result<mpsc::UnboundedSender<DbWriteCmd>, String> {
    let stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect((addr, port)))
        .await
        .map_err(|_| format!("connect DBSrv {addr}:{port} timed out"))?
        .map_err(|e| format!("connect DBSrv {addr}:{port} failed: {e}"))?;
    let _ = stream.set_nodelay(true);
    let (mut rd, mut wr) = stream.into_split();
    wr.write_all(&INITCODE.to_le_bytes())
        .await
        .map_err(|e| format!("DBSrv handshake write failed: {e}"))?;

    let (db_tx, mut db_rx) = mpsc::unbounded_channel::<DbWriteCmd>();
    tokio::spawn(async move {
        let mut framer = PacketFramer::with_capacities(0, 64 * 1024, MAX_SEND_BUFFER_SIZE);
        let mut seq = 0u8;
        while let Some(cmd) = db_rx.recv().await {
            match cmd {
                DbWriteCmd::Packet(mut pkt) => {
                    seq = seq.wrapping_add(1);
                    let tick = packet_tick_or(&pkt, 0);
                    if framer.queue_message(&mut pkt, seq, tick).is_ok()
                        && flush_framer(&mut wr, &mut framer).await.is_err()
                    {
                        break;
                    }
                }
                DbWriteCmd::DrainAndClose(ack) => {
                    let _ = flush_framer(&mut wr, &mut framer).await;
                    let _ = wr.shutdown().await;
                    let _ = ack.send(());
                    break;
                }
            }
        }
    });

    tokio::spawn(async move {
        let mut framer = PacketFramer::with_capacities(128 * 1024, 0, 0);
        framer.mark_initialized();
        let mut buf = [0u8; 8192];
        loop {
            match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if framer.push_recv_bytes(&buf[..n]).is_err() {
                        break;
                    }
                    loop {
                        match framer.pop_message() {
                            Ok(Some((_frame, msg))) => {
                                if ev_tx.send(NetEvent::DbPacket(msg.to_vec())).is_err() {
                                    return;
                                }
                            }
                            Ok(None) => break,
                            Err(_) => {
                                let _ = ev_tx.send(NetEvent::DbDisconnected);
                                return;
                            }
                        }
                    }
                }
            }
        }
        let _ = ev_tx.send(NetEvent::DbDisconnected);
    });

    Ok(db_tx)
}

/// Maximum HAProxy PROXY protocol v1 header line length including `\r\n` (spec limit is 107).
pub const MAX_PROXY_V1_LEN: usize = 108;
const PROXY_V1_TIMEOUT: Duration = Duration::from_secs(2);

/// Maps any IPv4 or IPv6 peer address into an IPv4 bucket for `NetGuard` and legacy `u32` IP logs.
///
/// IPv4 and IPv4-mapped IPv6 addresses keep their exact IPv4 octets; pure IPv6 addresses are hashed
/// deterministically (FNV-1a) into RFC 6598 CGNAT space (`100.64.0.0/10`) so distinct IPv6 players
/// do not collide on `127.0.0.1`.
#[must_use]
pub fn ip_to_bucket_v4(ip: IpAddr) -> Ipv4Addr {
    match ip {
        IpAddr::V4(v4) => v4,
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                v4
            } else {
                ipv6_to_cgnat_bucket(v6)
            }
        }
    }
}

fn ipv6_to_cgnat_bucket(v6: Ipv6Addr) -> Ipv4Addr {
    let mut hash: u32 = 0x811C_9DC5;
    for byte in v6.octets() {
        hash ^= u32::from(byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }
    Ipv4Addr::new(100, 64 | (((hash >> 16) as u8) & 0x3F), (hash >> 8) as u8, hash as u8)
}

/// Parses a single HAProxy PROXY protocol v1 line (without the trailing `\r\n`).
///
/// Returns `Ok(Some(src_ip))` for `TCP4`/`TCP6`, `Ok(None)` for `UNKNOWN`, or `Err` on malformed input.
pub fn parse_proxy_v1_line(line: &[u8]) -> Result<Option<IpAddr>, &'static str> {
    let text = std::str::from_utf8(line).map_err(|_| "non-utf8 proxy header")?;
    let mut parts = text.split(' ');
    if parts.next() != Some("PROXY") {
        return Err("missing PROXY signature");
    }
    match parts.next() {
        Some("TCP4") => {
            let src_s = parts.next().ok_or("missing TCP4 src ip")?;
            let dst_s = parts.next().ok_or("missing TCP4 dst ip")?;
            let sport_s = parts.next().ok_or("missing TCP4 src port")?;
            let dport_s = parts.next().ok_or("missing TCP4 dst port")?;
            if parts.next().is_some() {
                return Err("trailing tokens in TCP4 header");
            }
            let src: Ipv4Addr = src_s.parse().map_err(|_| "invalid TCP4 src ip")?;
            let _: Ipv4Addr = dst_s.parse().map_err(|_| "invalid TCP4 dst ip")?;
            let _: u16 = sport_s.parse().map_err(|_| "invalid TCP4 src port")?;
            let _: u16 = dport_s.parse().map_err(|_| "invalid TCP4 dst port")?;
            Ok(Some(IpAddr::V4(src)))
        }
        Some("TCP6") => {
            let src_s = parts.next().ok_or("missing TCP6 src ip")?;
            let dst_s = parts.next().ok_or("missing TCP6 dst ip")?;
            let sport_s = parts.next().ok_or("missing TCP6 src port")?;
            let dport_s = parts.next().ok_or("missing TCP6 dst port")?;
            if parts.next().is_some() {
                return Err("trailing tokens in TCP6 header");
            }
            let src: Ipv6Addr = src_s.parse().map_err(|_| "invalid TCP6 src ip")?;
            let _: Ipv6Addr = dst_s.parse().map_err(|_| "invalid TCP6 dst ip")?;
            let _: u16 = sport_s.parse().map_err(|_| "invalid TCP6 src port")?;
            let _: u16 = dport_s.parse().map_err(|_| "invalid TCP6 dst port")?;
            Ok(Some(IpAddr::V6(src)))
        }
        Some("UNKNOWN") => Ok(None),
        _ => Err("unsupported PROXY protocol family"),
    }
}

async fn read_proxy_v1_header(stream: &mut TcpStream) -> Result<(Option<IpAddr>, Vec<u8>), &'static str> {
    let mut buf = [0u8; 256];
    let mut filled = 0usize;
    let fut = async {
        loop {
            if let Some(pos) = buf[..filled].windows(2).position(|w| w == b"\r\n") {
                if pos + 2 > MAX_PROXY_V1_LEN {
                    return Err("proxy v1 header too long");
                }
                let parsed = parse_proxy_v1_line(&buf[..pos])?;
                let leftover = buf[pos + 2..filled].to_vec();
                return Ok((parsed, leftover));
            }
            if filled >= MAX_PROXY_V1_LEN {
                return Err("proxy v1 header exceeds 108 bytes");
            }
            if filled >= 6 && &buf[..6] != b"PROXY " {
                return Err("missing PROXY v1 prefix");
            }
            let n = stream
                .read(&mut buf[filled..])
                .await
                .map_err(|_| "proxy v1 read error")?;
            if n == 0 {
                return Err("eof before proxy v1 header");
            }
            filled += n;
        }
    };
    tokio::time::timeout(PROXY_V1_TIMEOUT, fut)
        .await
        .map_err(|_| "proxy v1 header timeout")?
}

fn drain_client_framer(framer: &mut PacketFramer, ev_rx_tx: &mpsc::UnboundedSender<NetEvent>, gen_id: u64) -> bool {
    loop {
        match framer.pop_message() {
            Ok(Some((frame, msg))) => {
                if !frame.checksum_ok {
                    let _ = ev_rx_tx.send(NetEvent::ClientBadFrame { gen_id });
                    return false;
                }
                if ev_rx_tx
                    .send(NetEvent::ClientPacket {
                        gen_id,
                        raw: msg.to_vec(),
                    })
                    .is_err()
                {
                    return false;
                }
            }
            Ok(None) => return true,
            Err(_) => {
                let _ = ev_rx_tx.send(NetEvent::ClientBadFrame { gen_id });
                return false;
            }
        }
    }
}

/// Spawns client accept loop on `listener`, assigning monotonically increasing `gen_id` values.
///
/// When `proxy_protocol` is enabled, connections arriving from loopback (`127.0.0.1` / `::1`) must
/// begin with a valid HAProxy PROXY protocol v1 header; non-loopback peers are never trusted to
/// spoof their IP via PROXY headers.
pub fn spawn_client_accept_loop(listener: TcpListener, ev_tx: mpsc::UnboundedSender<NetEvent>, proxy_protocol: bool) {
    tokio::spawn(async move {
        let mut next_gen: u64 = 1;
        loop {
            let Ok((mut stream, addr)) = listener.accept().await else {
                break;
            };
            let _ = stream.set_nodelay(true);
            let gen_id = next_gen;
            next_gen = next_gen.wrapping_add(1).max(1);
            let ev_conn_tx = ev_tx.clone();
            tokio::spawn(async move {
                let fallback_ip = ip_to_bucket_v4(addr.ip());
                let (peer_ip, leftover) = if proxy_protocol && addr.ip().is_loopback() {
                    match read_proxy_v1_header(&mut stream).await {
                        Ok((Some(proxied), rest)) => (ip_to_bucket_v4(proxied), rest),
                        Ok((None, rest)) => (fallback_ip, rest),
                        Err(_) => return,
                    }
                } else {
                    (fallback_ip, Vec::new())
                };

                let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
                if ev_conn_tx
                    .send(NetEvent::ClientConnected {
                        peer_ip,
                        gen_id,
                        out_tx,
                    })
                    .is_err()
                {
                    return;
                }
                let (mut rd, mut wr) = stream.into_split();
                tokio::spawn(async move {
                    let mut framer = PacketFramer::with_capacities(0, 8 * 1024, 256 * 1024);
                    let mut seq = 0u8;
                    while let Some(mut pkt) = out_rx.recv().await {
                        seq = seq.wrapping_add(1);
                        let tick = packet_tick_or(&pkt, 0);
                        if framer.queue_message(&mut pkt, seq, tick).is_ok()
                            && flush_framer(&mut wr, &mut framer).await.is_err()
                        {
                            break;
                        }
                    }
                    let _ = wr.shutdown().await;
                });

                let mut framer = PacketFramer::with_capacities(32 * 1024, 0, 0);
                if !leftover.is_empty() {
                    if framer.push_recv_bytes(&leftover).is_err() {
                        let _ = ev_conn_tx.send(NetEvent::ClientBadFrame { gen_id });
                        let _ = ev_conn_tx.send(NetEvent::ClientClosed { gen_id });
                        return;
                    }
                    if !drain_client_framer(&mut framer, &ev_conn_tx, gen_id) {
                        let _ = ev_conn_tx.send(NetEvent::ClientClosed { gen_id });
                        return;
                    }
                }

                let mut buf = [0u8; 4096];
                loop {
                    match rd.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if framer.push_recv_bytes(&buf[..n]).is_err() {
                                let _ = ev_conn_tx.send(NetEvent::ClientBadFrame { gen_id });
                                break;
                            }
                            if !drain_client_framer(&mut framer, &ev_conn_tx, gen_id) {
                                break;
                            }
                        }
                    }
                }
                let _ = ev_conn_tx.send(NetEvent::ClientClosed { gen_id });
            });
        }
    });
}

fn packet_tick_or(pkt: &[u8], fallback: u32) -> u32 {
    if pkt.len() >= 12 {
        let t = u32::from_le_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]);
        if t != 0 {
            return t;
        }
    }
    fallback
}

async fn flush_framer(wr: &mut OwnedWriteHalf, framer: &mut PacketFramer) -> std::io::Result<()> {
    while !framer.pending_send().is_empty() {
        let len = framer.pending_send().len();
        wr.write_all(framer.pending_send()).await?;
        framer.consume_send(len);
    }
    wr.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proxy_v1_valid_and_invalid() {
        assert_eq!(
            parse_proxy_v1_line(b"PROXY TCP4 203.0.113.42 127.0.0.1 54321 8281"),
            Ok(Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 42))))
        );
        assert_eq!(
            parse_proxy_v1_line(b"PROXY TCP6 2001:db8::9 ::1 54321 8281"),
            Ok(Some(IpAddr::V6("2001:db8::9".parse().unwrap())))
        );
        assert_eq!(parse_proxy_v1_line(b"PROXY UNKNOWN"), Ok(None));
        assert_eq!(parse_proxy_v1_line(b"PROXY UNKNOWN foo bar"), Ok(None));
        assert!(parse_proxy_v1_line(b"GET / HTTP/1.1").is_err());
        assert!(parse_proxy_v1_line(b"PROXY TCP4 999.0.0.1 127.0.0.1 1 8281").is_err());
        assert!(parse_proxy_v1_line(b"PROXY TCP4 1.2.3.4 127.0.0.1 99999 8281").is_err());
        assert!(parse_proxy_v1_line(b"PROXY TCP4 1.2.3.4 127.0.0.1 1234 8281 extra").is_err());
    }

    #[test]
    fn ipv6_buckets_are_cgnat_and_distinct() {
        let a = ip_to_bucket_v4("2001:db8::1".parse().unwrap());
        let b = ip_to_bucket_v4("2001:db8::2".parse().unwrap());
        assert_eq!(a.octets()[0], 100);
        assert!((64..=127).contains(&a.octets()[1]));
        assert_ne!(a, b);
        assert_eq!(
            ip_to_bucket_v4("::ffff:198.51.100.7".parse().unwrap()),
            Ipv4Addr::new(198, 51, 100, 7)
        );
    }

    #[tokio::test]
    async fn read_proxy_v1_preserves_coalesced_payload_and_rejects_bad_header() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();

        // 1. Valid PROXY v1 coalesced with INITCODE bytes in one write.
        let cli = tokio::spawn(async move {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
            let mut payload = b"PROXY TCP4 198.51.100.9 127.0.0.1 44444 8281\r\n".to_vec();
            payload.extend_from_slice(&INITCODE.to_le_bytes());
            s.write_all(&payload).await.unwrap();
            s
        });
        let (mut srv, _) = listener.accept().await.unwrap();
        let (ip, rest) = read_proxy_v1_header(&mut srv).await.expect("valid header");
        assert_eq!(ip, Some(IpAddr::V4(Ipv4Addr::new(198, 51, 100, 9))));
        assert_eq!(rest, INITCODE.to_le_bytes());
        drop(cli.await.unwrap());

        // 2. Garbage bytes without PROXY prefix rejected immediately.
        let cli_bad = tokio::spawn(async move {
            let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).await.unwrap();
            s.write_all(&[0x11, 0xF3, 0x11, 0x1F, 0x00, 0x00, 0x00, 0x00])
                .await
                .unwrap();
            s
        });
        let (mut srv_bad, _) = listener.accept().await.unwrap();
        assert!(read_proxy_v1_header(&mut srv_bad).await.is_err());
        drop(cli_bad.await.unwrap());
    }
}
