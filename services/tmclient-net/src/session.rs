//! Safe Rust packet framing, aligned message extraction, and send/recv ring state (`CPSock`).
//!
//! Replaces the mutable buffer pointer arithmetic in `client/src/net/CPSock.cpp` with
//! [`ClientNetSession`]:
//! - Guarantees **8-byte alignment** for every decoded packet via [`AlignedPacketBuf`],
//!   preventing Undefined Behavior when C++ scenes cast packets to structs containing `int64_t`
//!   (`MSG_CNFCharacterLogin` / `STRUCT_MOB`).
//! - Bounds-checks both encrypted (`read_message`) and raw (`read_message_raw` / `ReadMessage2`)
//!   framing so malformed lengths (`0`, `< 12`, `>= RECV_BUFFER_SIZE`, or exceeding buffered
//!   bytes) never stall or read out of bounds.

use crate::NetError;
use crate::cipher::{decrypt_packet_scalar, decrypt_packet_simd, encrypt_packet_scalar, encrypt_packet_simd};
use crate::header::{
    HEADER_SIZE, INIT_CODE, MAX_KEYWORD_QUEUE, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE, next_send_queue_keyword,
    verify_recv_queue_keyword,
};
use crate::prng::W2Rng;
pub use crate::types::{AlignedPacketBuf, ReadErrorCode, ReadOutcome, ReadReject};

/// Stateful client packet framer, stream cipher session, and send/recv ring manager.
///
/// # Examples
///
/// ```rust
/// use tmclient_net::session::ClientNetSession;
///
/// let mut sess = ClientNetSession::new_connected();
/// sess.add_raw_message(&[12, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]).unwrap();
/// assert_eq!(sess.pending_send_bytes().len(), 12);
/// sess.advance_sent(12);
/// assert!(sess.pending_send_bytes().is_empty());
/// ```
pub struct ClientNetSession {
    pub(crate) connected: bool,
    pub(crate) initialized: bool,
    pub(crate) use_simd: bool,
    pub(crate) send_buf: Vec<u8>,
    pub(crate) recv_buf: Vec<u8>,
    pub(crate) aligned_out: Box<AlignedPacketBuf>,
    pub(crate) last_msg_len: usize,
    pub send_pos: usize,
    pub sent_pos: usize,
    pub recv_pos: usize,
    pub proc_pos: usize,
    pub send_queue: [u8; MAX_KEYWORD_QUEUE],
    pub recv_queue: [u8; MAX_KEYWORD_QUEUE],
    pub send_count: i32,
    pub recv_count: i32,
    pub err_count: i32,
    pub last_send_time: u32,
}

impl Default for ClientNetSession {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientNetSession {
    /// Creates a disconnected session with pre-allocated 128 KB send/recv buffers and SIMD enabled.
    #[must_use]
    pub fn new() -> Self {
        Self {
            connected: false,
            initialized: false,
            use_simd: true,
            send_buf: vec![0u8; SEND_BUFFER_SIZE],
            recv_buf: vec![0u8; RECV_BUFFER_SIZE],
            aligned_out: Box::default(),
            last_msg_len: 0,
            send_pos: 0,
            sent_pos: 0,
            recv_pos: 0,
            proc_pos: 0,
            send_queue: [0u8; MAX_KEYWORD_QUEUE],
            recv_queue: [0u8; MAX_KEYWORD_QUEUE],
            send_count: 0,
            recv_count: 0,
            err_count: 0,
            last_send_time: 0,
        }
    }

    /// Creates an active, handshake-initialized client session (`Sock != 0`, `Init = 1`).
    #[must_use]
    pub fn new_connected() -> Self {
        let mut s = Self::new();
        s.connected = true;
        s.initialized = true;
        s
    }

    /// Creates an active session awaiting the 4-byte `INIT_CODE` handshake (`Sock != 0`, `Init = 0`).
    #[must_use]
    pub fn new_uninitialized_connected() -> Self {
        let mut s = Self::new();
        s.connected = true;
        s.initialized = false;
        s
    }

    /// Selects between the Stage 3 `soa_simd` kernel (`true`, default) and Stage 2 `safe_rust` scalar (`false`).
    #[inline]
    pub fn set_simd_enabled(&mut self, enabled: bool) {
        self.use_simd = enabled;
    }

    /// Resets cursors, queues, and counters in-place without reallocating the 384 KB buffers.
    #[inline]
    pub fn reset(&mut self, connected: bool, initialized: bool) {
        self.connected = connected;
        self.initialized = initialized;
        self.last_msg_len = 0;
        self.send_pos = 0;
        self.sent_pos = 0;
        self.recv_pos = 0;
        self.proc_pos = 0;
        self.send_queue = [0u8; MAX_KEYWORD_QUEUE];
        self.recv_queue = [0u8; MAX_KEYWORD_QUEUE];
        self.send_count = 0;
        self.recv_count = 0;
        self.err_count = 0;
        self.last_send_time = 0;
    }

    /// Updates connection & handshake flags (`CloseSocket` / `ConnectServer` transitions).
    #[inline]
    pub fn set_connection_state(&mut self, connected: bool, initialized: bool) {
        self.connected = connected;
        self.initialized = initialized;
        if !connected {
            self.send_pos = 0;
            self.sent_pos = 0;
            self.recv_pos = 0;
            self.proc_pos = 0;
        }
    }

    /// Returns whether the 4-byte `INIT_CODE` handshake has completed (`Init != 0`).
    #[must_use]
    #[inline]
    pub const fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Appends newly received network bytes into `recv_buf`.
    ///
    /// # Errors
    ///
    /// Returns [`NetError::BufferOverflow`] if `bytes.len()` exceeds remaining `RECV_BUFFER_SIZE`.
    #[inline]
    pub fn append_recv(&mut self, bytes: &[u8]) -> Result<(), NetError> {
        let end = self.recv_pos.saturating_add(bytes.len());
        if end > RECV_BUFFER_SIZE {
            return Err(NetError::BufferOverflow {
                attempted: end,
                capacity: RECV_BUFFER_SIZE,
            });
        }
        self.recv_buf[self.recv_pos..end].copy_from_slice(bytes);
        self.recv_pos = end;
        Ok(())
    }

    /// Returns the unconsumed encrypted send bytes (`&send_buf[sent_pos..send_pos]`).
    #[must_use]
    #[inline]
    pub fn pending_send_bytes(&self) -> &[u8] {
        if self.sent_pos <= self.send_pos && self.send_pos <= SEND_BUFFER_SIZE {
            &self.send_buf[self.sent_pos..self.send_pos]
        } else {
            &[]
        }
    }

    /// Marks `count` bytes as transmitted by the OS socket (`send()`), resetting cursors if empty.
    #[inline]
    pub fn advance_sent(&mut self, count: usize) {
        self.sent_pos = self.sent_pos.saturating_add(count);
        if self.sent_pos >= self.send_pos {
            self.send_pos = 0;
            self.sent_pos = 0;
        }
    }

    /// Compacts unread bytes in `recv_buf` to offset `0` (`CPSock::RefreshRecvBuffer`).
    #[inline]
    pub fn refresh_recv_buffer(&mut self) {
        if self.recv_pos <= self.proc_pos {
            self.proc_pos = 0;
            self.recv_pos = 0;
            return;
        }
        let left = self.recv_pos - self.proc_pos;
        if left <= RECV_BUFFER_SIZE {
            if self.proc_pos > 0 {
                self.recv_buf.copy_within(self.proc_pos..self.recv_pos, 0);
            }
            self.proc_pos = 0;
            self.recv_pos = left;
        }
    }

    /// Compacts unsent bytes in `send_buf` to offset `0` (`CPSock::RefreshSendBuffer`).
    #[inline]
    pub fn refresh_send_buffer(&mut self) {
        if self.send_pos <= self.sent_pos {
            self.sent_pos = 0;
            self.send_pos = 0;
            return;
        }
        let left = self.send_pos - self.sent_pos;
        if left <= SEND_BUFFER_SIZE {
            if self.sent_pos > 0 {
                self.send_buf.copy_within(self.sent_pos..self.send_pos, 0);
            }
            self.sent_pos = 0;
            self.send_pos = left;
        }
    }

    /// Encrypts and appends `plain` into `send_buf` (`CPSock::AddMessage`).
    ///
    /// When `fixed_keyword` is `None` (legacy `FixedKeyWord == 0`), consults `send_queue` first
    /// and falls back to `rng.next_keyword()`.
    ///
    /// # Errors
    ///
    /// Returns [`NetError::Disconnected`], [`NetError::PacketTooSmall`], or [`NetError::BufferOverflow`].
    #[inline]
    pub fn add_message(
        &mut self,
        plain: &mut [u8],
        fixed_keyword: Option<u8>,
        current_time: u32,
        rng: &mut W2Rng,
    ) -> Result<usize, NetError> {
        if !self.connected {
            self.err_count = 10;
            return Err(NetError::Disconnected);
        }
        let len = plain.len();
        if len < HEADER_SIZE {
            self.err_count = 1;
            return Err(NetError::PacketTooSmall {
                needed: HEADER_SIZE,
                available: len,
            });
        }
        // Legacy check is strictly `< SEND_BUFFER_SIZE` (`Size + nSendPosition < SEND_BUFFER_SIZE`).
        let end = self.send_pos.saturating_add(len);
        if end >= SEND_BUFFER_SIZE {
            self.err_count = 1;
            return Err(NetError::BufferOverflow {
                attempted: end,
                capacity: SEND_BUFFER_SIZE,
            });
        }

        let keyword = match fixed_keyword {
            Some(kw) => kw,
            None => match next_send_queue_keyword(&self.send_queue, &mut self.send_count) {
                Some(kw) if kw != 0 => kw,
                // Note: if `SendQueue[i] == 0xFF`, C++ passed `-256` (`!FixedKeyWord == false`,
                // truncated to `u8 = 0` without advancing `rand()`).
                Some(0) => 0,
                Some(kw) => kw,
                None => rng.next_keyword(),
            },
        };

        self.last_send_time = current_time;
        let dst = &mut self.send_buf[self.send_pos..end];
        let written = if self.use_simd {
            encrypt_packet_simd(plain, dst, keyword, current_time)?
        } else {
            encrypt_packet_scalar(plain, dst, keyword, current_time)?
        };
        self.send_pos = end;
        Ok(written)
    }

    /// Extracts and decrypts the next complete packet into the 8-byte aligned output buffer
    /// (`CPSock::ReadMessage`).
    ///
    /// Returns:
    /// - `Ok(None)` when more bytes are needed from the socket,
    /// - `Ok(Some(outcome))` when a complete packet was decoded into [`Self::last_message`]
    ///   (with `outcome.error_code == ChecksumMismatch` if payload bytes were corrupted),
    /// - `Err(reject)` when handshake `INIT_CODE`, `RecvQueue` keyword, or header `Size` is invalid.
    pub fn read_message(&mut self, encode_bytes: &[u8; 4]) -> Result<Option<ReadOutcome>, ReadReject> {
        if self.proc_pos >= self.recv_pos {
            self.recv_pos = 0;
            self.proc_pos = 0;
            return Ok(None);
        }

        if !self.initialized {
            if self.recv_pos - self.proc_pos < 4 {
                return Ok(None);
            }
            let b = &self.recv_buf[self.proc_pos..self.proc_pos + 4];
            let code = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            if code != INIT_CODE {
                return Err(ReadReject {
                    error_code: ReadErrorCode::InvalidFrame,
                    error_type: code as i32,
                });
            }
            self.initialized = true;
            self.proc_pos += 4;
        }

        if self.recv_pos - self.proc_pos < HEADER_SIZE {
            return Ok(None);
        }

        let avail = self.recv_pos - self.proc_pos;
        let hdr_slice = &self.recv_buf[self.proc_pos..self.proc_pos + HEADER_SIZE];
        let size = usize::from(u16::from_le_bytes([hdr_slice[0], hdr_slice[1]]));
        let header_keyword = hdr_slice[2];

        if !verify_recv_queue_keyword(&self.recv_queue, &mut self.recv_count, encode_bytes, header_keyword) {
            return Err(ReadReject {
                error_code: ReadErrorCode::KeywordMismatch,
                error_type: size as i32,
            });
        }

        if !(HEADER_SIZE..RECV_BUFFER_SIZE).contains(&size) {
            self.recv_pos = 0;
            self.proc_pos = 0;
            return Err(ReadReject {
                error_code: ReadErrorCode::InvalidFrame,
                error_type: size as i32,
            });
        }

        if size > avail {
            return Ok(None);
        }

        let wire_pkt = &self.recv_buf[self.proc_pos..self.proc_pos + size];
        let out_slice = &mut self.aligned_out.data[..size];
        let checksum_ok = if self.use_simd {
            decrypt_packet_simd(wire_pkt, out_slice).unwrap_or(false)
        } else {
            decrypt_packet_scalar(wire_pkt, out_slice).unwrap_or(false)
        };

        self.proc_pos += size;
        if self.recv_pos <= self.proc_pos {
            self.recv_pos = 0;
            self.proc_pos = 0;
        }
        self.last_msg_len = size;

        if checksum_ok {
            Ok(Some(ReadOutcome {
                len: size,
                error_code: ReadErrorCode::None,
                error_type: 0,
            }))
        } else {
            Ok(Some(ReadOutcome {
                len: size,
                error_code: ReadErrorCode::ChecksumMismatch,
                error_type: size as i32,
            }))
        }
    }

    /// Returns the most recently decoded packet slice (guaranteed 8-byte aligned at index `0`).
    #[must_use]
    #[inline]
    pub fn last_message(&self) -> &[u8] {
        &self.aligned_out.data[..self.last_msg_len]
    }
}
