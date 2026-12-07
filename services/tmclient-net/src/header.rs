//! Wire protocol constants, 12-byte `MSG_STANDARD` header codec, and keyword queue rotation.
//!
//! Models the wire constants from `client/src/net/CPSock.h` and fixes the signed-`char` integer
//! promotion defect in `CPSock::ReadMessage` (`~qKeyword != iKeyWord` at `CPSock.cpp:349`) while
//! preserving exact `SendQueue` wire compatibility with `TMSrv` (`SecretCode[16]` from
//! `MSG_CNFAccountLogin`).

use crate::NetError;

/// Capacity in bytes of the client receive buffer (`RECV_BUFFER_SIZE` in `CPSock.h`).
pub const RECV_BUFFER_SIZE: usize = 131_072;

/// Capacity in bytes of the client send buffer (`SEND_BUFFER_SIZE` in `CPSock.h`).
pub const SEND_BUFFER_SIZE: usize = 131_072;

/// Length of the per-session login keyword ring (`MAX_KEYWORD_QUEUE` in `CPSock.h`).
pub const MAX_KEYWORD_QUEUE: usize = 16;

/// 4-byte connection handshake magic (`0x1F11F311` / `521270033`, `INIT_CODE` in `CPSock.h`).
pub const INIT_CODE: u32 = 521_270_033;

/// Size in bytes of `MSG_STANDARD` (`Size`, `KeyWord`, `CheckSum`, `Type`, `ID`, `Tick`).
pub const HEADER_SIZE: usize = 12;

/// Byte offset where the WYD stream cipher starts encrypting/decrypting (`sizeof(int) == 4`).
pub const CIPHER_START_OFFSET: usize = 4;

/// Decoded representation of the 12-byte little-endian `MSG_STANDARD` packet header.
///
/// # Examples
///
/// ```rust
/// use tmclient_net::header::{HEADER_SIZE, PacketHeader};
///
/// let hdr = PacketHeader {
///     size: 52,
///     keyword: 0xA5,
///     checksum: 0x3C,
///     msg_type: 0x036C,
///     id: 1001,
///     tick: 987_654,
/// };
/// let mut raw = [0u8; HEADER_SIZE];
/// hdr.encode(&mut raw).unwrap();
/// assert_eq!(PacketHeader::decode(&raw).unwrap(), hdr);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PacketHeader {
    /// Total packet byte length on the wire (`12..RECV_BUFFER_SIZE`).
    pub size: u16,
    /// Cipher table selector (`iKeyWord`, `0..=255`).
    pub keyword: u8,
    /// Rolling byte-sum delta `(sum_cipher.wrapping_sub(sum_plain))`.
    pub checksum: u8,
    /// Packet opcode (`MSG_STANDARD::Type`).
    pub msg_type: u16,
    /// Entity / client slot identifier (`MSG_STANDARD::ID`).
    pub id: u16,
    /// Sender millisecond timestamp (`MSG_STANDARD::Tick`).
    pub tick: u32,
}

impl PacketHeader {
    /// Parses a 12-byte `MSG_STANDARD` header from the front of `buf`.
    ///
    /// # Errors
    ///
    /// Returns [`NetError::PacketTooSmall`] when `buf.len() < HEADER_SIZE`.
    #[inline]
    pub fn decode(buf: &[u8]) -> Result<Self, NetError> {
        if buf.len() < HEADER_SIZE {
            return Err(NetError::PacketTooSmall {
                needed: HEADER_SIZE,
                available: buf.len(),
            });
        }
        Ok(Self {
            size: u16::from_le_bytes([buf[0], buf[1]]),
            keyword: buf[2],
            checksum: buf[3],
            msg_type: u16::from_le_bytes([buf[4], buf[5]]),
            id: u16::from_le_bytes([buf[6], buf[7]]),
            tick: u32::from_le_bytes([buf[8], buf[9], buf[10], buf[11]]),
        })
    }

    /// Serializes this 12-byte `MSG_STANDARD` header into the front of `buf`.
    ///
    /// # Errors
    ///
    /// Returns [`NetError::PacketTooSmall`] when `buf.len() < HEADER_SIZE`.
    #[inline]
    pub fn encode(&self, buf: &mut [u8]) -> Result<(), NetError> {
        if buf.len() < HEADER_SIZE {
            return Err(NetError::PacketTooSmall {
                needed: HEADER_SIZE,
                available: buf.len(),
            });
        }
        buf[0..2].copy_from_slice(&self.size.to_le_bytes());
        buf[2] = self.keyword;
        buf[3] = self.checksum;
        buf[4..6].copy_from_slice(&self.msg_type.to_le_bytes());
        buf[6..8].copy_from_slice(&self.id.to_le_bytes());
        buf[8..12].copy_from_slice(&self.tick.to_le_bytes());
        Ok(())
    }
}

/// Computes the next outgoing `SendQueue` keyword if active (`SendQueue[0] != 0` and `count <= 15`).
///
/// Mirrors `CPSock::AddMessage(char*, int)` (`CPSock.cpp:426-464`):
/// - For the first 16 packets after `MSG_CNFAccountLogin` populates `SendQueue` with `SecretCode`,
///   returns `Some(send_queue[count] ^ 0xFF)` and increments `send_count`.
/// - Once `send_count > 15` (or when `send_queue[0] == 0`), returns `None` so the caller selects a
///   fresh pseudo-random keyword (`rand() % 256`), matching the live wire protocol expected by
///   `TMSrv`.
///
/// # Examples
///
/// ```rust
/// use tmclient_net::header::next_send_queue_keyword;
///
/// let mut q = [0u8; 16];
/// q[0] = 0x12;
/// let mut count = 0;
/// assert_eq!(next_send_queue_keyword(&q, &mut count), Some(0x12 ^ 0xFF));
/// assert_eq!(count, 1);
/// ```
#[inline]
pub fn next_send_queue_keyword(send_queue: &[u8; MAX_KEYWORD_QUEUE], send_count: &mut i32) -> Option<u8> {
    if send_queue[0] == 0 {
        return None;
    }
    if *send_count >= 0 && (*send_count as usize) < MAX_KEYWORD_QUEUE {
        let idx = *send_count as usize;
        *send_count += 1;
        // Note: in C++ (`char SendQueue[16]`), `SendQueue[idx] ^ 0xFF` produces a non-zero `int`
        // even when `SendQueue[idx] == 0xFF` (`-1 ^ 0xFF == -256`), which truncates to `u8 = 0`
        // without calling `rand()`. Returning `Some(0)` preserves that exact behavior!
        Some(send_queue[idx] ^ 0xFF)
    } else {
        None
    }
}

/// Validates the incoming packet `iKeyWord` when `RecvQueue` keyword verification is active.
///
/// Fixes the legacy signed-`char` integer promotion bug (`~qKeyword != iKeyWord` in
/// `CPSock.cpp:349`) by performing bitwise inversion in `u8` (`!q_keyword == header_keyword`).
///
/// # Examples
///
/// ```rust
/// use tmclient_net::header::verify_recv_queue_keyword;
///
/// let mut rq = [0u8; 16];
/// rq[0] = 0x05; // ~0x05 in u8 is 0xFA (>= 0x80, which legacy signed char broke!)
/// let mut count = 0;
/// assert!(verify_recv_queue_keyword(&rq, &mut count, &[0; 4], 0xFA));
/// assert_eq!(count, 1);
/// ```
#[inline]
pub fn verify_recv_queue_keyword(
    recv_queue: &[u8; MAX_KEYWORD_QUEUE],
    recv_count: &mut i32,
    encode_bytes: &[u8; 4],
    header_keyword: u8,
) -> bool {
    if recv_queue[0] == 0 {
        return true;
    }
    let q_keyword: u8 = if *recv_count >= 0 && (*recv_count as usize) < MAX_KEYWORD_QUEUE {
        let idx = *recv_count as usize;
        *recv_count += 1;
        recv_queue[idx]
    } else {
        let mut tb = encode_bytes[0];
        if tb == 0 {
            tb = encode_bytes[3];
        }
        if tb == 0 {
            tb = 13;
        }
        let prod = encode_bytes[1].wrapping_mul(tb);
        let sum = encode_bytes[2].wrapping_add(encode_bytes[3]);
        if sum == prod {
            encode_bytes[0]
        } else {
            sum.wrapping_sub(prod)
        }
    };

    (!q_keyword) == header_keyword
}
