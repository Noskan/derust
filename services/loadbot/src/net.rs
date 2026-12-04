//! Non-blocking `tokio` TCP transport with per-bot `127.10.x.y` loopback source binding
//! and split `PacketFramer` encryption/decryption.

use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::time::Duration;

use dbsrv_core::protocol::INITCODE;
use dbsrv_core::protocol::framer::PacketFramer;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpSocket;
use tokio::sync::mpsc;

/// Outbound commands sent from the fleet coordinator to a single bot's TCP task.
#[derive(Debug)]
pub enum NetCommand {
    Send(Vec<u8>),
    Close,
}

/// Inbound network events delivered from per-bot TCP tasks to the fleet coordinator.
#[derive(Debug)]
pub enum NetEvent {
    Connected {
        bot_slot: usize,
        conn_id: u64,
    },
    ConnectFailed {
        bot_slot: usize,
        conn_id: u64,
        bind_failed: bool,
    },
    Packet {
        bot_slot: usize,
        conn_id: u64,
        payload: Vec<u8>,
    },
    ProtocolError {
        bot_slot: usize,
        conn_id: u64,
        detail: String,
    },
    Closed {
        bot_slot: usize,
        conn_id: u64,
    },
}

/// Handle held by a [`crate::bot::Bot`] to send encrypted frames or drop its TCP connection.
#[derive(Debug)]
pub struct BotConn {
    pub conn_id: u64,
    tx: mpsc::UnboundedSender<NetCommand>,
}

impl BotConn {
    /// Queues a plaintext packet (with `client_tick` in `[8..12]`) for encryption and delivery.
    pub fn send(&self, plain: Vec<u8>) -> bool {
        self.tx.send(NetCommand::Send(plain)).is_ok()
    }

    /// Requests immediate TCP socket teardown.
    pub fn close(self) {
        let _ = self.tx.send(NetCommand::Close);
    }
}

/// Computes the deterministic per-bot loopback IP (`127.10.x.y`) matching `NetGuard` tests.
#[must_use]
pub fn bot_source_ip(plan_index: usize) -> Ipv4Addr {
    let octet3 = ((plan_index / 250) & 0xFF) as u8;
    let octet4 = (2 + (plan_index % 250)) as u8;
    Ipv4Addr::new(127, 10, octet3, octet4)
}

/// Spawns an async TCP task for `bot_slot`, returning its [`BotConn`] command handle.
pub fn spawn_connection(
    bot_slot: usize,
    plan_index: usize,
    conn_id: u64,
    host: Ipv4Addr,
    port: u16,
    source_net: bool,
    event_tx: mpsc::UnboundedSender<NetEvent>,
) -> BotConn {
    let (cmd_tx, mut cmd_rx) = mpsc::unbounded_channel::<NetCommand>();
    tokio::spawn(async move {
        let Ok(socket) = TcpSocket::new_v4() else {
            let _ = event_tx.send(NetEvent::ConnectFailed {
                bot_slot,
                conn_id,
                bind_failed: false,
            });
            return;
        };

        if source_net {
            let src = SocketAddr::V4(SocketAddrV4::new(bot_source_ip(plan_index), 0));
            if socket.bind(src).is_err() {
                let _ = event_tx.send(NetEvent::ConnectFailed {
                    bot_slot,
                    conn_id,
                    bind_failed: true,
                });
                return;
            }
        }

        let target = SocketAddr::V4(SocketAddrV4::new(host, port));
        let Ok(Ok(mut stream)) = tokio::time::timeout(Duration::from_secs(10), socket.connect(target)).await else {
            let _ = event_tx.send(NetEvent::ConnectFailed {
                bot_slot,
                conn_id,
                bind_failed: false,
            });
            return;
        };
        let _ = stream.set_nodelay(true);

        if stream.write_all(&INITCODE.to_le_bytes()).await.is_err() {
            let _ = event_tx.send(NetEvent::ConnectFailed {
                bot_slot,
                conn_id,
                bind_failed: false,
            });
            return;
        }

        if event_tx.send(NetEvent::Connected { bot_slot, conn_id }).is_err() {
            return;
        }

        let (mut rd, mut wr) = stream.into_split();
        let mut rx_framer = PacketFramer::new();
        rx_framer.mark_initialized();
        let mut tx_framer = PacketFramer::new();
        let mut seq = 0u8;
        let mut buf = [0u8; 8192];

        loop {
            tokio::select! {
                cmd = cmd_rx.recv() => {
                    match cmd {
                        Some(NetCommand::Send(mut plain)) => {
                            if plain.len() < 12 {
                                continue;
                            }
                            let tick = u32::from_le_bytes([plain[8], plain[9], plain[10], plain[11]]);
                            seq = seq.wrapping_add(1);
                            if tx_framer.queue_message(&mut plain, seq, tick).is_err() {
                                let _ = event_tx.send(NetEvent::ProtocolError {
                                    bot_slot,
                                    conn_id,
                                    detail: "send_overflow".to_owned(),
                                });
                                return;
                            }
                            while !tx_framer.pending_send().is_empty() {
                                let chunk = tx_framer.pending_send().to_vec();
                                if wr.write_all(&chunk).await.is_err() {
                                    let _ = event_tx.send(NetEvent::Closed { bot_slot, conn_id });
                                    return;
                                }
                                tx_framer.consume_send(chunk.len());
                            }
                        }
                        Some(NetCommand::Close) | None => return,
                    }
                }
                res = rd.read(&mut buf) => {
                    match res {
                        Ok(0) | Err(_) => {
                            let _ = event_tx.send(NetEvent::Closed { bot_slot, conn_id });
                            return;
                        }
                        Ok(n) => {
                            if let Err(e) = rx_framer.push_recv_bytes(&buf[..n]) {
                                let _ = event_tx.send(NetEvent::ProtocolError {
                                    bot_slot,
                                    conn_id,
                                    detail: format!("{e}"),
                                });
                                return;
                            }
                            loop {
                                match rx_framer.pop_message() {
                                    Ok(Some((_, msg))) => {
                                        if event_tx.send(NetEvent::Packet {
                                            bot_slot,
                                            conn_id,
                                            payload: msg.to_vec(),
                                        }).is_err() {
                                            return;
                                        }
                                    }
                                    Ok(None) => break,
                                    Err(e) => {
                                        let _ = event_tx.send(NetEvent::ProtocolError {
                                            bot_slot,
                                            conn_id,
                                            detail: format!("{e}"),
                                        });
                                        return;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    });

    BotConn { conn_id, tx: cmd_tx }
}
