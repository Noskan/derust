//! Non-blocking TCP packet pump (`NetPump`) and pure `serv00.htm` channel-load parser.
//!
//! Bridges a non-blocking [`std::net::TcpStream`] with [`tmclient_net::session::ClientNetSession`]:
//! - Transmits the 4-byte little-endian [`INIT_CODE`] handshake magic on connection.
//! - Encrypts outbound frames via [`NetPump::encrypt_packet_for_send`] and flushes non-blocking
//!   socket writes in [`NetPump::queue_packet`] / [`NetPump::flush_writes`].
//! - Drains non-blocking socket reads via [`NetPump::recv_into`] into a FIFO queue of
//!   `(opcode, client_id, decrypted_packet)` tuples popped via [`NetPump::read_next_packet`].

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::Duration;

use tmclient_common::codecs::parse_user_count;
use tmclient_common::types::{MAX_SERVER, MAX_SERVERNUMBER};
use tmclient_net::NetError;
use tmclient_net::header::{INIT_CODE, MAX_KEYWORD_QUEUE, PacketHeader, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE};
use tmclient_net::prng::W2Rng;
use tmclient_net::session::{ClientNetSession, ReadErrorCode};

/// Decoded inbound WYD packet tuple: `(opcode, client_id, decrypted_packet_bytes)`.
pub type DecodedPacket = (u16, u16, Vec<u8>);

const SOCKET_READ_CHUNK: usize = 8192;
/// Bounded TCP connect timeout preventing 60-120s OS SYN freezes on the `winit` UI thread.
pub const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Idle keepalive interval matching `TMFieldScene.cpp:79-85` & `TMSelectCharScene.cpp:1599-1606` (`250 s`).
pub const KEEPALIVE_INTERVAL_MS: u32 = 250_000;
/// `MSG_Ping` (`0x03A0`, 12B) keepalive opcode preventing `TMSrv` AFK disconnect.
pub const MSG_PING_OPCODE: u16 = 0x03A0;

/// Non-blocking TCP client pump backed by [`ClientNetSession`].
pub struct NetPump {
    stream: TcpStream,
    session: ClientNetSession,
    rng: W2Rng,
    hello_buf: [u8; 4],
    hello_sent: usize,
    encode_bytes: [u8; 4],
    inbound_queue: VecDeque<DecodedPacket>,
    peer_closed: bool,
    checksum_errors: u32,
}

impl NetPump {
    /// Connects to `addr` with [`DEFAULT_CONNECT_TIMEOUT`], enables non-blocking `TCP_NODELAY`,
    /// and flushes the 4-byte [`INIT_CODE`].
    pub fn connect<A: ToSocketAddrs>(addr: A) -> io::Result<Self> {
        let mut last_err = None;
        for sa in addr.to_socket_addrs()? {
            match TcpStream::connect_timeout(&sa, DEFAULT_CONNECT_TIMEOUT) {
                Ok(stream) => return Self::from_stream(stream),
                Err(e) => last_err = Some(e),
            }
        }
        Err(last_err.unwrap_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "could not resolve server address")))
    }

    /// Connects to `addr` with `timeout`, then initializes non-blocking [`INIT_CODE`] I/O.
    pub fn connect_timeout(addr: &SocketAddr, timeout: Duration) -> io::Result<Self> {
        Self::from_stream(TcpStream::connect_timeout(addr, timeout)?)
    }

    /// Wraps an already-connected [`TcpStream`], sets non-blocking mode, and flushes [`INIT_CODE`].
    pub fn from_stream(stream: TcpStream) -> io::Result<Self> {
        let _ = stream.set_nodelay(true);
        stream.set_nonblocking(true)?;
        let mut pump = Self {
            stream,
            session: ClientNetSession::new_connected(),
            rng: W2Rng::new(1),
            hello_buf: INIT_CODE.to_le_bytes(),
            hello_sent: 0,
            encode_bytes: [0_u8; 4],
            inbound_queue: VecDeque::new(),
            peer_closed: false,
            checksum_errors: 0,
        };
        let _ = pump.flush_writes()?;
        Ok(pump)
    }

    /// Encrypts `pkt` into the outbound ring buffer using `tick_ms` (`CPSock::AddMessage`).
    pub fn encrypt_packet_for_send(&mut self, pkt: &mut [u8], tick_ms: u32) -> Result<usize, NetError> {
        if self.session.send_pos.saturating_add(pkt.len()) >= SEND_BUFFER_SIZE {
            self.session.refresh_send_buffer();
        }
        self.session.add_message(pkt, None, tick_ms, &mut self.rng)
    }

    /// Encrypts `pkt` via [`Self::encrypt_packet_for_send`] and flushes non-blocking socket writes.
    pub fn queue_packet(&mut self, pkt: &mut [u8], tick_ms: u32) -> io::Result<usize> {
        let len = self
            .encrypt_packet_for_send(pkt, tick_ms)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e.to_string()))?;
        let _ = self.flush_writes()?;
        Ok(len)
    }

    /// Flushes any remaining [`INIT_CODE`] hello bytes followed by pending encrypted outbound bytes.
    pub fn flush_writes(&mut self) -> io::Result<usize> {
        let mut flushed = 0_usize;
        while self.hello_sent < self.hello_buf.len() {
            match self.stream.write(&self.hello_buf[self.hello_sent..]) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "closed during INIT_CODE")),
                Ok(n) => {
                    self.hello_sent += n;
                    flushed += n;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(flushed),
                Err(e) => return Err(e),
            }
        }

        while !self.session.pending_send_bytes().is_empty() {
            match self.stream.write(self.session.pending_send_bytes()) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::WriteZero, "closed during packet send")),
                Ok(n) => {
                    self.session.advance_sent(n);
                    flushed += n;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if self.session.sent_pos > 0 {
                        self.session.refresh_send_buffer();
                    }
                    break;
                }
                Err(e) => return Err(e),
            }
        }
        Ok(flushed)
    }

    /// Reads available non-blocking bytes from the socket and extracts complete decrypted packets.
    pub fn recv_into(&mut self) -> io::Result<usize> {
        let mut scratch = [0_u8; SOCKET_READ_CHUNK];
        let mut total_read = 0_usize;

        loop {
            if RECV_BUFFER_SIZE.saturating_sub(self.session.recv_pos) < SOCKET_READ_CHUNK && self.session.proc_pos > 0 {
                self.session.refresh_recv_buffer();
            }
            let space = RECV_BUFFER_SIZE.saturating_sub(self.session.recv_pos);
            if space == 0 {
                break;
            }
            match self.stream.read(&mut scratch[..space.min(SOCKET_READ_CHUNK)]) {
                Ok(0) => {
                    self.peer_closed = true;
                    break;
                }
                Ok(n) => {
                    self.session
                        .append_recv(&scratch[..n])
                        .map_err(|e| io::Error::new(io::ErrorKind::OutOfMemory, e.to_string()))?;
                    total_read += n;
                    self.extract_ready_packets()?;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }

        self.extract_ready_packets()?;
        if self.session.proc_pos > 0 {
            self.session.refresh_recv_buffer();
        }
        Ok(total_read)
    }

    /// Runs one non-blocking pump step (`flush_writes` + `recv_into`), returning queued packet count.
    pub fn poll(&mut self) -> io::Result<usize> {
        let _ = self.flush_writes()?;
        let _ = self.recv_into()?;
        Ok(self.inbound_queue.len())
    }

    /// Pops the next decrypted `(opcode, client_id, packet_bytes)` frame from the inbound queue.
    #[must_use]
    pub fn read_next_packet(&mut self) -> Option<DecodedPacket> {
        self.inbound_queue.pop_front()
    }

    /// Installs the 16-byte `SecretCode` outgoing keyword rotation table from `MSG_CNFAccountLogin`.
    pub fn set_send_keyword_queue(&mut self, secret_codes: &[u8; MAX_KEYWORD_QUEUE]) {
        self.session.send_queue = *secret_codes;
        self.session.send_count = 0;
    }

    /// Installs an incoming keyword verification ring and rolling `encode_bytes`.
    pub fn set_recv_keyword_queue(&mut self, recv_codes: &[u8; MAX_KEYWORD_QUEUE], encode_bytes: [u8; 4]) {
        self.session.recv_queue = *recv_codes;
        self.session.recv_count = 0;
        self.encode_bytes = encode_bytes;
    }

    /// Seeds the deterministic keyword PRNG (`W2Rng`).
    pub fn seed_rng(&mut self, seed: u32) {
        self.rng = W2Rng::new(seed);
    }

    /// Returns `true` once all 4 [`INIT_CODE`] handshake bytes have been written to the OS socket.
    #[must_use]
    pub const fn is_hello_flushed(&self) -> bool {
        self.hello_sent >= 4
    }

    /// Returns `true` when either [`INIT_CODE`] or encrypted packet bytes remain unsent.
    #[must_use]
    pub fn has_pending_writes(&self) -> bool {
        !self.is_hello_flushed() || !self.session.pending_send_bytes().is_empty()
    }

    /// Returns `true` if the remote peer reached EOF (`read() == Ok(0)`).
    #[must_use]
    pub const fn is_peer_closed(&self) -> bool {
        self.peer_closed
    }

    /// Number of decrypted packets currently buffered in the inbound queue.
    #[must_use]
    pub fn queued_packet_count(&self) -> usize {
        self.inbound_queue.len()
    }

    /// Number of inbound packets dropped due to cipher checksum mismatch.
    #[must_use]
    pub const fn checksum_error_count(&self) -> u32 {
        self.checksum_errors
    }

    /// Borrows the underlying [`ClientNetSession`].
    #[must_use]
    pub const fn session(&self) -> &ClientNetSession {
        &self.session
    }

    /// Returns the local socket address of the underlying TCP stream.
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.stream.local_addr()
    }

    /// Returns the remote peer socket address of the underlying TCP stream.
    pub fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.stream.peer_addr()
    }

    fn extract_ready_packets(&mut self) -> io::Result<()> {
        loop {
            match self.session.read_message(&self.encode_bytes) {
                Ok(None) => return Ok(()),
                Ok(Some(outcome)) => {
                    if outcome.error_code == ReadErrorCode::ChecksumMismatch {
                        self.checksum_errors = self.checksum_errors.saturating_add(1);
                        continue;
                    }
                    let msg = self.session.last_message();
                    let hdr = PacketHeader::decode(msg)
                        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
                    self.inbound_queue.push_back((hdr.msg_type, hdr.id, msg.to_vec()));
                }
                Err(reject) => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        format!("WYD frame rejected: {:?} ({})", reject.error_code, reject.error_type),
                    ));
                }
            }
        }
    }
}

/// Pure parser for `serv00.htm` channel status pages (`-1` = offline, `>= 0` = online player load).
#[must_use]
pub fn parse_serv_status_htm(text: &str) -> Vec<i32> {
    let mut counts = [-1_i32; MAX_SERVERNUMBER];
    let mut week = -1_i32;
    let mut day = -1_i32;
    let parsed = parse_user_count(text.as_bytes(), &mut counts, Some(&mut week), Some(&mut day));
    counts[1..=parsed.min(MAX_SERVER)]
        .iter()
        .map(|&v| if v < 0 { -1 } else { v })
        .collect()
}
