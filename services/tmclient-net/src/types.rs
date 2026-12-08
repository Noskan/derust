//! Aligned output buffer and frame-extraction outcome types for [`crate::session`].

use crate::NetError;
use crate::header::{HEADER_SIZE, RECV_BUFFER_SIZE, SEND_BUFFER_SIZE};
use crate::session::ClientNetSession;

/// 8-byte aligned scratch buffer holding the most recently decoded packet.
#[repr(C, align(8))]
pub struct AlignedPacketBuf {
    /// Raw packet storage guaranteed to start at an 8-byte aligned address.
    pub data: [u8; RECV_BUFFER_SIZE],
}

impl Default for AlignedPacketBuf {
    fn default() -> Self {
        Self {
            data: [0u8; RECV_BUFFER_SIZE],
        }
    }
}

/// Wire error code reported by `CPSock::ReadMessage` (`*ErrorCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum ReadErrorCode {
    /// Frame decoded cleanly (`*ErrorCode = 0`).
    None = 0,
    /// Decrypted payload checksum differed from header checksum (`*ErrorCode = 1`).
    ChecksumMismatch = 1,
    /// Invalid `INIT_CODE` or malformed packet `Size` (`*ErrorCode = 2`).
    InvalidFrame = 2,
    /// `RecvQueue` keyword check failed (`*ErrorCode = 3`).
    KeywordMismatch = 3,
}

/// Outcome of a single [`crate::session::ClientNetSession::read_message`] call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadOutcome {
    /// Length in bytes of the decoded packet stored in `last_message()`.
    pub len: usize,
    /// Legacy `*ErrorCode` (`0` or `1` when a frame is returned).
    pub error_code: ReadErrorCode,
    /// Legacy `*ErrorType` (`0` on clean frame, `Size` on checksum mismatch).
    pub error_type: i32,
}

/// Fatal framing error that aborts frame extraction (`ReadMessage` returns `NULL`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadReject {
    /// Legacy `*ErrorCode` (`2` or `3`).
    pub error_code: ReadErrorCode,
    /// Offending `InitCode` or header `Size` written to `*ErrorType`.
    pub error_type: i32,
}

impl ClientNetSession {
    /// Appends raw unencrypted bytes into `send_buf` (`CPSock::AddMessage2`).
    ///
    /// # Errors
    ///
    /// Returns [`NetError::Disconnected`], [`NetError::PacketTooSmall`], or [`NetError::BufferOverflow`].
    #[inline]
    pub fn add_raw_message(&mut self, msg: &[u8]) -> Result<(), NetError> {
        if !self.connected {
            return Err(NetError::Disconnected);
        }
        if msg.len() < HEADER_SIZE {
            return Err(NetError::PacketTooSmall {
                needed: HEADER_SIZE,
                available: msg.len(),
            });
        }
        let end = self.send_pos.saturating_add(msg.len());
        if end > SEND_BUFFER_SIZE {
            return Err(NetError::BufferOverflow {
                attempted: end,
                capacity: SEND_BUFFER_SIZE,
            });
        }
        self.send_buf[self.send_pos..end].copy_from_slice(msg);
        self.send_pos = end;
        Ok(())
    }

    /// Extracts an unencrypted frame into the 8-byte aligned buffer (`CPSock::ReadMessage2`),
    /// fixing the legacy infinite-loop and heap-overread bug on malformed `Size` headers.
    ///
    /// # Errors
    ///
    /// Returns [`ReadReject`] when the 16-bit header `Size` is `< 12` or `>= RECV_BUFFER_SIZE`.
    pub fn read_raw_message(&mut self) -> Result<Option<usize>, ReadReject> {
        if self.proc_pos >= self.recv_pos {
            self.recv_pos = 0;
            self.proc_pos = 0;
            return Ok(None);
        }
        let avail = self.recv_pos - self.proc_pos;
        if avail < HEADER_SIZE {
            return Ok(None);
        }
        let size = usize::from(u16::from_le_bytes([
            self.recv_buf[self.proc_pos],
            self.recv_buf[self.proc_pos + 1],
        ]));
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
        self.aligned_out.data[..size].copy_from_slice(&self.recv_buf[self.proc_pos..self.proc_pos + size]);
        self.proc_pos += size;
        if self.recv_pos <= self.proc_pos {
            self.recv_pos = 0;
            self.proc_pos = 0;
        }
        self.last_msg_len = size;
        Ok(Some(size))
    }
}
