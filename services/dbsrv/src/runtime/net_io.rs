//! Async TCP acceptors and encrypted `PacketFramer` I/O tasks for `TMSrv` and Admin sockets.

use std::net::SocketAddr;
use std::path::PathBuf;

use dbsrv_core::prng::W2Rng;
use dbsrv_core::protocol::framer::PacketFramer;
use dbsrv_core::protocol::{MAX_SEND_BUFFER_SIZE, MAX_SERVER};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

use super::config::find_tmsrv_slot;
use super::imports::append_log_line;
use crate::wire::MsgHeader;

/// Network events delivered from async socket tasks to the daemon event loop.
pub enum NetEvent {
    TmConnected {
        slot: usize,
        gen_id: u64,
        tx: mpsc::UnboundedSender<Vec<u8>>,
    },
    TmPacket {
        slot: usize,
        payload: Vec<u8>,
    },
    TmClosed {
        slot: usize,
        gen_id: u64,
    },
    AdminConnected {
        slot: usize,
        gen_id: u64,
        ip: String,
        tx: mpsc::UnboundedSender<Vec<u8>>,
    },
    AdminPacket {
        slot: usize,
        payload: Vec<u8>,
    },
    AdminClosed {
        slot: usize,
        gen_id: u64,
    },
}

/// Accepts `TMSrv` connections on `DB_PORT`, validates host group membership, and spawns peer I/O.
pub fn spawn_tm_accept_loop(
    listener: TcpListener,
    server_list: Vec<[String; MAX_SERVER + 1]>,
    server_index: usize,
    local_ip: [u8; 4],
    ev_tx: mpsc::UnboundedSender<NetEvent>,
    run_dir: PathBuf,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut gen_id: u64 = 1;
        while let Ok((stream, addr)) = listener.accept().await {
            let peer_v4 = match addr {
                SocketAddr::V4(v4) => *v4.ip(),
                SocketAddr::V6(_) => continue,
            };
            let Some(slot) = find_tmsrv_slot(&server_list, server_index, local_ip, peer_v4) else {
                append_log_line(&run_dir, "-system", &format!("err wsa_accept request from  {peer_v4}"));
                continue;
            };
            let g = gen_id;
            gen_id += 1;
            let (tx, rx) = mpsc::unbounded_channel();
            spawn_peer_io(stream, slot, g, false, ev_tx.clone(), rx, tx);
        }
    })
}

/// Accepts NP/Admin connections on `ADMIN_PORT` and spawns peer I/O.
pub fn spawn_admin_accept_loop(
    listener: TcpListener,
    ev_tx: mpsc::UnboundedSender<NetEvent>,
) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut gen_id: u64 = 1;
        let mut next_slot: usize = 0;
        while let Ok((stream, addr)) = listener.accept().await {
            let slot = next_slot % 10;
            next_slot += 1;
            let g = gen_id;
            gen_id += 1;
            let (tx, rx) = mpsc::unbounded_channel();
            let admin_tx = tx.clone();
            if ev_tx
                .send(NetEvent::AdminConnected {
                    slot,
                    gen_id: g,
                    ip: addr.ip().to_string(),
                    tx,
                })
                .is_err()
            {
                break;
            }
            spawn_peer_io(stream, slot, g, true, ev_tx.clone(), rx, admin_tx);
        }
    })
}

fn spawn_peer_io(
    stream: TcpStream,
    slot: usize,
    gen_id: u64,
    is_admin: bool,
    ev_tx: mpsc::UnboundedSender<NetEvent>,
    mut out_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    self_tx: mpsc::UnboundedSender<Vec<u8>>,
) {
    let _ = stream.set_nodelay(true);
    let (mut rd, mut wr) = tokio::io::split(stream);

    tokio::spawn(async move {
        let mut framer = PacketFramer::new();
        framer.set_max_send_buffer(MAX_SEND_BUFFER_SIZE);
        let mut rng = W2Rng::new((gen_id as u32) | 1);
        while let Some(mut pkt) = out_rx.recv().await {
            if pkt.len() > 8192 {
                let mut hdr = MsgHeader::decode(&pkt).unwrap_or_default();
                hdr.size = pkt.len() as u16;
                hdr.encode(&mut pkt);
                if wr.write_all(&pkt).await.is_err() {
                    break;
                }
                continue;
            }
            let kw = (rng.next_u16() & 0xFF) as u8;
            if framer.queue_message(&mut pkt, kw, 0).is_err() {
                break;
            }
            let data = framer.pending_send().to_vec();
            let n = data.len();
            framer.consume_send(n);
            if wr.write_all(&data).await.is_err() {
                break;
            }
        }
    });

    tokio::spawn(async move {
        let mut framer = PacketFramer::new();
        let mut buf = [0u8; 8192];
        let mut tm_announced = is_admin;
        let mut init_bytes: usize = 0;
        loop {
            match rd.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    init_bytes = init_bytes.saturating_add(n);
                    if !tm_announced && init_bytes >= 4 {
                        tm_announced = true;
                        if ev_tx
                            .send(NetEvent::TmConnected {
                                slot,
                                gen_id,
                                tx: self_tx.clone(),
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                    if framer.push_recv_bytes(&buf[..n]).is_err() {
                        break;
                    }
                    while let Ok(Some((_frame, payload))) = framer.pop_message() {
                        let ev = if is_admin {
                            NetEvent::AdminPacket {
                                slot,
                                payload: payload.to_vec(),
                            }
                        } else {
                            NetEvent::TmPacket {
                                slot,
                                payload: payload.to_vec(),
                            }
                        };
                        if ev_tx.send(ev).is_err() {
                            return;
                        }
                    }
                }
            }
        }
        if !tm_announced {
            return;
        }
        let closed = if is_admin {
            NetEvent::AdminClosed { slot, gen_id }
        } else {
            NetEvent::TmClosed { slot, gen_id }
        };
        let _ = ev_tx.send(closed);
    });
}
