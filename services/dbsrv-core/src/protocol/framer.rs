//! Stateful TCP stream framer mirroring `CPSock` receive/send buffering and `INITCODE` handshake.

use super::cipher::decrypt_packet;
use super::cipher::encrypt_packet;
use super::{
    HEADER_SIZE, INITCODE, MAX_MESSAGE_SIZE, MAX_SEND_BUFFER_SIZE, ProtocolError, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE,
};

/// Result of extracting one frame from [`PacketFramer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedFrame {
    /// Total byte length of the decoded packet.
    pub size: usize,
    /// True if checksum matched, false if checksum mismatch occurred (`ErrorCode = 1`).
    pub checksum_ok: bool,
}

/// Stateful TCP stream framer mirroring `CPSock` receive/send buffering and `INITCODE` handshake.
///
/// # Examples
///
/// ```rust
/// use dbsrv_core::protocol::INITCODE;
/// use dbsrv_core::protocol::framer::PacketFramer;
///
/// let mut sender = PacketFramer::new();
/// let mut receiver = PacketFramer::new();
/// let mut pkt = [0u8; 16];
/// pkt[4..6].copy_from_slice(&0x0803u16.to_le_bytes());
/// sender.queue_message(&mut pkt, 5, 100).unwrap();
///
/// receiver.push_recv_bytes(&INITCODE.to_le_bytes()).unwrap();
/// receiver.push_recv_bytes(sender.pending_send()).unwrap();
/// let (frame, payload) = receiver.pop_message().unwrap().unwrap();
/// assert!(frame.checksum_ok);
/// assert_eq!(payload.len(), 16);
/// ```
#[derive(Debug, Clone)]
pub struct PacketFramer {
    init_done: bool,
    recv_buf: Vec<u8>,
    recv_pos: usize,
    recv_proc: usize,
    send_buf: Vec<u8>,
    send_pos: usize,
    sent_pos: usize,
    max_send_capacity: usize,
    msg_buf: [u8; MAX_MESSAGE_SIZE],
}

impl Default for PacketFramer {
    fn default() -> Self {
        Self::new()
    }
}

impl PacketFramer {
    /// Creates a new stream framer initialized with default `128 KiB` send/recv capacities.
    #[must_use]
    pub fn new() -> Self {
        Self::with_capacities(RECV_BUFFER_SIZE, SEND_BUFFER_SIZE, SEND_BUFFER_SIZE)
    }

    /// Creates a stream framer with custom initial receive/send capacities and growable send cap.
    ///
    /// Useful for split reader/writer tasks where one direction's buffer is unused (`0` bytes).
    #[must_use]
    pub fn with_capacities(recv_cap: usize, send_cap: usize, max_send_cap: usize) -> Self {
        let clamped_max = max_send_cap.min(MAX_SEND_BUFFER_SIZE).max(send_cap);
        Self {
            init_done: false,
            recv_buf: vec![0u8; recv_cap],
            recv_pos: 0,
            recv_proc: 0,
            send_buf: vec![0u8; send_cap],
            send_pos: 0,
            sent_pos: 0,
            max_send_capacity: clamped_max,
            msg_buf: [0u8; MAX_MESSAGE_SIZE],
        }
    }

    /// Sets the upper limit for growable send buffering (`SetMaxSendBuffer`).
    pub fn set_max_send_buffer(&mut self, max_size: usize) {
        let clamped = max_size.min(MAX_SEND_BUFFER_SIZE);
        if clamped >= self.send_buf.len() {
            self.max_send_capacity = clamped;
        }
    }

    /// Marks the 4-byte [`INITCODE`] handshake as already completed.
    pub fn mark_initialized(&mut self) {
        self.init_done = true;
    }

    /// Returns whether the initial 4-byte [`INITCODE`] handshake has completed.
    #[must_use]
    pub const fn is_initialized(&self) -> bool {
        self.init_done
    }

    /// Compacts unread received bytes to the front of `recv_buf` (`RefreshRecvBuffer`).
    pub fn compact_recv(&mut self) {
        let left = self.recv_pos.saturating_sub(self.recv_proc);
        if left == 0 {
            self.recv_proc = 0;
            self.recv_pos = 0;
            return;
        }
        if self.recv_proc > 0 {
            self.recv_buf.copy_within(self.recv_proc..self.recv_pos, 0);
        }
        self.recv_proc = 0;
        self.recv_pos = left;
    }

    /// Compacts unsent queued bytes to the front of `send_buf` (`RefreshSendBuffer`).
    pub fn compact_send(&mut self) {
        let left = self.send_pos.saturating_sub(self.sent_pos);
        if left == 0 {
            self.sent_pos = 0;
            self.send_pos = 0;
            return;
        }
        if self.sent_pos > 0 {
            self.send_buf.copy_within(self.sent_pos..self.send_pos, 0);
        }
        self.sent_pos = 0;
        self.send_pos = left;
    }

    /// Appends raw bytes received from the network into the internal receive buffer.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::RecvBufferFull`] if `bytes.len()` exceeds remaining space after compaction.
    pub fn push_recv_bytes(&mut self, bytes: &[u8]) -> Result<(), ProtocolError> {
        if self.recv_proc > 0 {
            self.compact_recv();
        }
        let free = self.recv_buf.len().saturating_sub(self.recv_pos);
        if bytes.len() > free {
            return Err(ProtocolError::RecvBufferFull(self.recv_buf.len()));
        }
        self.recv_buf[self.recv_pos..self.recv_pos + bytes.len()].copy_from_slice(bytes);
        self.recv_pos += bytes.len();
        Ok(())
    }

    /// Attempts to read and decrypt the next complete message frame from the receive buffer.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidHandshake`] on bad magic bytes, or
    /// [`ProtocolError::InvalidPacketSize`] if header `Size` is out of bounds.
    pub fn pop_message(&mut self) -> Result<Option<(DecodedFrame, &[u8])>, ProtocolError> {
        if self.recv_proc >= self.recv_pos {
            self.recv_pos = 0;
            self.recv_proc = 0;
            return Ok(None);
        }

        if !self.init_done {
            if self.recv_pos - self.recv_proc < 4 {
                return Ok(None);
            }
            let magic = u32::from_le_bytes([
                self.recv_buf[self.recv_proc],
                self.recv_buf[self.recv_proc + 1],
                self.recv_buf[self.recv_proc + 2],
                self.recv_buf[self.recv_proc + 3],
            ]);
            if magic != INITCODE {
                return Err(ProtocolError::InvalidHandshake(magic));
            }
            self.init_done = true;
            self.recv_proc += 4;
        }

        let avail = self.recv_pos - self.recv_proc;
        if avail < HEADER_SIZE {
            return Ok(None);
        }

        let size = usize::from(u16::from_le_bytes([
            self.recv_buf[self.recv_proc],
            self.recv_buf[self.recv_proc + 1],
        ]));
        if !(HEADER_SIZE..=MAX_MESSAGE_SIZE).contains(&size) {
            self.recv_pos = 0;
            self.recv_proc = 0;
            return Err(ProtocolError::InvalidPacketSize(size));
        }

        if size > avail {
            return Ok(None);
        }

        let checksum_ok = decrypt_packet(
            &self.recv_buf[self.recv_proc..self.recv_proc + size],
            &mut self.msg_buf[..size],
        )?;
        self.recv_proc += size;
        if self.recv_proc >= self.recv_pos {
            self.recv_pos = 0;
            self.recv_proc = 0;
        }

        Ok(Some((DecodedFrame { size, checksum_ok }, &self.msg_buf[..size])))
    }

    /// Encrypts `plain` and appends it to the growable send buffer (`CPSock::AddMessage`).
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidPacketSize`] or [`ProtocolError::SendBufferFull`] if the
    /// packet is malformed or exceeds `max_send_capacity`.
    pub fn queue_message(
        &mut self,
        plain: &mut [u8],
        keyword_index: u8,
        client_tick: u32,
    ) -> Result<usize, ProtocolError> {
        let size = plain.len();
        if !(HEADER_SIZE..=MAX_MESSAGE_SIZE).contains(&size) {
            return Err(ProtocolError::InvalidPacketSize(size));
        }
        if self.send_pos + size >= self.send_buf.len() && self.sent_pos > 0 {
            self.compact_send();
        }
        if self.send_pos + size >= self.send_buf.len()
            && self.max_send_capacity > self.send_buf.len()
            && self.send_pos + size < self.max_send_capacity
        {
            let needed = self.send_pos + size + 1;
            let mut next = self.send_buf.len();
            while next < needed && next < self.max_send_capacity {
                next = if next <= self.max_send_capacity / 2 {
                    next * 2
                } else {
                    self.max_send_capacity
                };
            }
            if next >= needed {
                self.send_buf.resize(next, 0);
            }
        }
        if self.send_pos + size >= self.send_buf.len() {
            return Err(ProtocolError::SendBufferFull {
                capacity: self.send_buf.len(),
                requested: self.send_pos + size,
            });
        }

        let written = encrypt_packet(plain, &mut self.send_buf[self.send_pos..], keyword_index, client_tick)?;
        self.send_pos += written;
        Ok(written)
    }

    /// Returns a slice of pending encrypted bytes ready to write to the socket.
    #[must_use]
    pub fn pending_send(&self) -> &[u8] {
        &self.send_buf[self.sent_pos..self.send_pos]
    }

    /// Marks `count` bytes from `pending_send()` as flushed and clears pointers when empty.
    pub fn consume_send(&mut self, count: usize) {
        let clamped = count.min(self.send_pos.saturating_sub(self.sent_pos));
        self.sent_pos += clamped;
        if self.sent_pos >= self.send_pos {
            self.sent_pos = 0;
            self.send_pos = 0;
        }
    }

    /// Returns the current allocated send buffer capacity in bytes.
    #[must_use]
    pub fn send_capacity(&self) -> usize {
        self.send_buf.len()
    }
}
