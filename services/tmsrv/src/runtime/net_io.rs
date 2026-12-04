//! Async TCP networking for `DBSrv` client link (`7514`) and `TMSrv` game clients (`8281`).

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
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

/// Spawns client accept loop on `listener`, assigning monotonically increasing `gen_id` values.
pub fn spawn_client_accept_loop(listener: TcpListener, ev_tx: mpsc::UnboundedSender<NetEvent>) {
    tokio::spawn(async move {
        let mut next_gen: u64 = 1;
        loop {
            let Ok((stream, addr)) = listener.accept().await else {
                break;
            };
            let _ = stream.set_nodelay(true);
            let gen_id = next_gen;
            next_gen = next_gen.wrapping_add(1).max(1);
            let peer_ip = match addr {
                SocketAddr::V4(v4) => *v4.ip(),
                SocketAddr::V6(v6) => match v6.ip().to_ipv4_mapped() {
                    Some(v4) => v4,
                    None => Ipv4Addr::LOCALHOST,
                },
            };
            let _ = IpAddr::V4(peer_ip);
            let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Vec<u8>>();
            if ev_tx
                .send(NetEvent::ClientConnected {
                    peer_ip,
                    gen_id,
                    out_tx,
                })
                .is_err()
            {
                break;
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
            let ev_rx_tx = ev_tx.clone();
            tokio::spawn(async move {
                let mut framer = PacketFramer::with_capacities(32 * 1024, 0, 0);
                let mut buf = [0u8; 4096];
                loop {
                    match rd.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if framer.push_recv_bytes(&buf[..n]).is_err() {
                                let _ = ev_rx_tx.send(NetEvent::ClientBadFrame { gen_id });
                                break;
                            }
                            loop {
                                match framer.pop_message() {
                                    Ok(Some((frame, msg))) => {
                                        if !frame.checksum_ok {
                                            let _ = ev_rx_tx.send(NetEvent::ClientBadFrame { gen_id });
                                            let _ = ev_rx_tx.send(NetEvent::ClientClosed { gen_id });
                                            return;
                                        }
                                        if ev_rx_tx
                                            .send(NetEvent::ClientPacket {
                                                gen_id,
                                                raw: msg.to_vec(),
                                            })
                                            .is_err()
                                        {
                                            return;
                                        }
                                    }
                                    Ok(None) => break,
                                    Err(_) => {
                                        let _ = ev_rx_tx.send(NetEvent::ClientBadFrame { gen_id });
                                        let _ = ev_rx_tx.send(NetEvent::ClientClosed { gen_id });
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = ev_rx_tx.send(NetEvent::ClientClosed { gen_id });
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
