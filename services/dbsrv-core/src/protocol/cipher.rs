//! Symmetric stream cipher (`PKEYWORD`), header serialization, and branchless 4-lane encrypt/decrypt.
//!
//! Direct 100% Safe Rust replacement for `server/common/CPSock.cpp` (`pKeyWord`,
//! `AddMessage` cipher loop, and `ReadMessage` decipher loop) with compile-time precomputed
//! 4-lane key-stream tables enabling branchless 4-byte chunked execution.

use super::{HEADER_SIZE, MAX_MESSAGE_SIZE, ProtocolError};

/// Legacy 512-byte symmetric permutation/key table (`pKeyWord` in `CPSock.cpp`).
#[rustfmt::skip]
pub const PKEYWORD: [u8; 512] = [
    0x84, 0x87, 0x37, 0xd7, 0xea, 0x79, 0x91, 0x7d, 0x4b, 0x4b, 0x85, 0x7d, 0x87, 0x81, 0x91, 0x7c, 0x0f, 0x73, 0x91, 0x91, 0x87, 0x7d, 0x0d, 0x7d, 0x86, 0x8f, 0x73, 0x0f, 0xe1, 0xdd, 0x85, 0x7d,
    0x05, 0x7d, 0x85, 0x83, 0x87, 0x9c, 0x85, 0x33, 0x0d, 0xe2, 0x87, 0x19, 0x0f, 0x79, 0x85, 0x86, 0x37, 0x7d, 0xd7, 0xdd, 0xe9, 0x7d, 0xd7, 0x7d, 0x85, 0x79, 0x05, 0x7d, 0x0f, 0xe1, 0x87, 0x7e,
    0x23, 0x87, 0xf5, 0x79, 0x5f, 0xe3, 0x4b, 0x83, 0xa3, 0xa2, 0xae, 0x0e, 0x14, 0x7d, 0xde, 0x7e, 0x85, 0x7a, 0x85, 0xaf, 0xcd, 0x7d, 0x87, 0xa5, 0x87, 0x7d, 0xe1, 0x7d, 0x88, 0x7d, 0x15, 0x91,
    0x23, 0x7d, 0x87, 0x7c, 0x0d, 0x7a, 0x85, 0x87, 0x17, 0x7c, 0x85, 0x7d, 0xac, 0x80, 0xbb, 0x79, 0x84, 0x9b, 0x5b, 0xa5, 0xd7, 0x8f, 0x05, 0x0f, 0x85, 0x7e, 0x85, 0x80, 0x85, 0x98, 0xf5, 0x9d,
    0xa3, 0x1a, 0x0d, 0x19, 0x87, 0x7c, 0x85, 0x7d, 0x84, 0x7d, 0x85, 0x7e, 0xe7, 0x97, 0x0d, 0x0f, 0x85, 0x7b, 0xea, 0x7d, 0xad, 0x80, 0xad, 0x7d, 0xb7, 0xaf, 0x0d, 0x7d, 0xe9, 0x3d, 0x85, 0x7d,
    0x87, 0xb7, 0x23, 0x7d, 0xe7, 0xb7, 0xa3, 0x0c, 0x87, 0x7e, 0x85, 0xa5, 0x7d, 0x76, 0x35, 0xb9, 0x0d, 0x6f, 0x23, 0x7d, 0x87, 0x9b, 0x85, 0x0c, 0xe1, 0xa1, 0x0d, 0x7f, 0x87, 0x7d, 0x84, 0x7a,
    0x84, 0x7b, 0xe1, 0x86, 0xe8, 0x6f, 0xd1, 0x79, 0x85, 0x19, 0x53, 0x95, 0xc3, 0x47, 0x19, 0x7d, 0xe7, 0x0c, 0x37, 0x7c, 0x23, 0x7d, 0x85, 0x7d, 0x4b, 0x79, 0x21, 0xa5, 0x87, 0x7d, 0x19, 0x7d,
    0x0d, 0x7d, 0x15, 0x91, 0x23, 0x7d, 0x87, 0x7c, 0x85, 0x7a, 0x85, 0xaf, 0xcd, 0x7d, 0x87, 0x7d, 0xe9, 0x3d, 0x85, 0x7d, 0x15, 0x79, 0x85, 0x7d, 0xc1, 0x7b, 0xea, 0x7d, 0xb7, 0x7d, 0x85, 0x7d,
    0x85, 0x7d, 0x0d, 0x7d, 0xe9, 0x73, 0x85, 0x79, 0x05, 0x7d, 0xd7, 0x7d, 0x85, 0xe1, 0xb9, 0xe1, 0x0f, 0x65, 0x85, 0x86, 0x2d, 0x7d, 0xd7, 0xdd, 0xa3, 0x8e, 0xe6, 0x7d, 0xde, 0x7e, 0xae, 0x0e,
    0x0f, 0xe1, 0x89, 0x7e, 0x23, 0x7d, 0xf5, 0x79, 0x23, 0xe1, 0x4b, 0x83, 0x0c, 0x0f, 0x85, 0x7b, 0x85, 0x7e, 0x8f, 0x80, 0x85, 0x98, 0xf5, 0x7a, 0x85, 0x1a, 0x0d, 0xe1, 0x0f, 0x7c, 0x89, 0x0c,
    0x85, 0x0b, 0x23, 0x69, 0x87, 0x7b, 0x23, 0x0c, 0x1f, 0xb7, 0x21, 0x7a, 0x88, 0x7e, 0x8f, 0xa5, 0x7d, 0x80, 0xb7, 0xb9, 0x18, 0xbf, 0x4b, 0x19, 0x85, 0xa5, 0x91, 0x80, 0x87, 0x81, 0x87, 0x7c,
    0x0f, 0x73, 0x91, 0x91, 0x84, 0x87, 0x37, 0xd7, 0x86, 0x79, 0xe1, 0xdd, 0x85, 0x7a, 0x73, 0x9b, 0x05, 0x7d, 0x0d, 0x83, 0x87, 0x9c, 0x85, 0x33, 0x87, 0x7d, 0x85, 0x0f, 0x87, 0x7d, 0x0d, 0x7d,
    0xf6, 0x7e, 0x87, 0x7d, 0x88, 0x19, 0x89, 0xf5, 0xd1, 0xdd, 0x85, 0x7d, 0x8b, 0xc3, 0xea, 0x7a, 0xd7, 0xb0, 0x0d, 0x7d, 0x87, 0xa5, 0x87, 0x7c, 0x73, 0x7e, 0x7d, 0x86, 0x87, 0x23, 0x85, 0x10,
    0xd7, 0xdf, 0xed, 0xa5, 0xe1, 0x7a, 0x85, 0x23, 0xea, 0x7e, 0x85, 0x98, 0xad, 0x79, 0x86, 0x7d, 0x85, 0x7d, 0xd7, 0x7d, 0xe1, 0x7a, 0xf5, 0x7d, 0x85, 0xb0, 0x2b, 0x37, 0xe1, 0x7a, 0x87, 0x79,
    0x84, 0x7d, 0x73, 0x73, 0x87, 0x7d, 0x23, 0x7d, 0xe9, 0x7d, 0x85, 0x7e, 0x02, 0x7d, 0xdd, 0x2d, 0x87, 0x79, 0xe7, 0x79, 0xad, 0x7c, 0x23, 0xda, 0x87, 0x0d, 0x0d, 0x7b, 0xe7, 0x79, 0x9b, 0x7d,
    0xd7, 0x8f, 0x05, 0x7d, 0x0d, 0x34, 0x8f, 0x7d, 0xad, 0x87, 0xe9, 0x7c, 0x85, 0x80, 0x85, 0x79, 0x8a, 0xc3, 0xe7, 0xa5, 0xe8, 0x6b, 0x0d, 0x74, 0x10, 0x73, 0x33, 0x17, 0x0d, 0x37, 0x21, 0x19,
];

/// Compile-time 4-lane key-stream deltas eliminating per-byte shift/modulo branches.
const KEY_DELTAS: [[u8; 4]; 256] = {
    let mut table = [[0u8; 4]; 256];
    let mut r = 0usize;
    while r < 256 {
        let t = PKEYWORD[r * 2 + 1];
        table[r] = [
            t.wrapping_shl(1),
            (t >> 3).wrapping_neg(),
            t.wrapping_shl(2),
            (t >> 5).wrapping_neg(),
        ];
        r += 1;
    }
    table
};

/// Fixed 12-byte packet header matching `HEADER` in `CPSock.h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PacketHeader {
    /// Total wire packet size including the 12-byte header.
    pub size: u16,
    /// Key index (`0..=255`) into [`PKEYWORD`].
    pub keyword: u8,
    /// Difference checksum `(sum_cipher - sum_plain) & 0xFF`.
    pub checksum: u8,
    /// Packet opcode (`_MSG_*`, e.g. `0x0803`).
    pub msg_type: u16,
    /// Sender/target entity slot ID.
    pub id: u16,
    /// Sender millisecond tick counter (`CurrentTime`).
    pub client_tick: u32,
}

impl PacketHeader {
    /// Decodes a [`PacketHeader`] from the first [`HEADER_SIZE`] bytes of `src`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::BufferTooSmall`] if `src.len() < HEADER_SIZE`.
    pub fn decode(src: &[u8]) -> Result<Self, ProtocolError> {
        if src.len() < HEADER_SIZE {
            return Err(ProtocolError::BufferTooSmall {
                needed: HEADER_SIZE,
                available: src.len(),
            });
        }
        Ok(Self {
            size: u16::from_le_bytes([src[0], src[1]]),
            keyword: src[2],
            checksum: src[3],
            msg_type: u16::from_le_bytes([src[4], src[5]]),
            id: u16::from_le_bytes([src[6], src[7]]),
            client_tick: u32::from_le_bytes([src[8], src[9], src[10], src[11]]),
        })
    }

    /// Writes the 12-byte header into the start of `dst`.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::BufferTooSmall`] if `dst.len() < HEADER_SIZE`.
    pub fn encode(&self, dst: &mut [u8]) -> Result<(), ProtocolError> {
        if dst.len() < HEADER_SIZE {
            return Err(ProtocolError::BufferTooSmall {
                needed: HEADER_SIZE,
                available: dst.len(),
            });
        }
        dst[0..2].copy_from_slice(&self.size.to_le_bytes());
        dst[2] = self.keyword;
        dst[3] = self.checksum;
        dst[4..6].copy_from_slice(&self.msg_type.to_le_bytes());
        dst[6..8].copy_from_slice(&self.id.to_le_bytes());
        dst[8..12].copy_from_slice(&self.client_tick.to_le_bytes());
        Ok(())
    }
}

/// Encrypts a plaintext packet (`plain`) into `out` via branchless 4-lane SIMD-friendly chunking.
///
/// Mirrors `CPSock::AddMessage` bit-for-bit, returning the encoded wire size on success.
///
/// # Examples
///
/// ```rust
/// use dbsrv_core::protocol::cipher::{decrypt_packet, encrypt_packet};
///
/// let mut plain = [0u8; 20];
/// plain[4..6].copy_from_slice(&0x0807u16.to_le_bytes());
/// plain[12..20].copy_from_slice(b"DERUST01");
/// let mut wire = [0u8; 20];
/// encrypt_packet(&mut plain, &mut wire, 7, 1234).unwrap();
/// let mut out = [0u8; 20];
/// assert!(decrypt_packet(&wire, &mut out).unwrap());
/// assert_eq!(&out[12..20], b"DERUST01");
/// ```
///
/// # Errors
///
/// Returns [`ProtocolError::InvalidPacketSize`] if `plain.len()` is not in [`HEADER_SIZE`]..=[`MAX_MESSAGE_SIZE`],
/// or [`ProtocolError::BufferTooSmall`] if `out.len() < plain.len()`.
pub fn encrypt_packet(
    plain: &mut [u8],
    out: &mut [u8],
    keyword_index: u8,
    client_tick: u32,
) -> Result<usize, ProtocolError> {
    let size = plain.len();
    if !(HEADER_SIZE..=MAX_MESSAGE_SIZE).contains(&size) {
        return Err(ProtocolError::InvalidPacketSize(size));
    }
    if out.len() < size {
        return Err(ProtocolError::BufferTooSmall {
            needed: size,
            available: out.len(),
        });
    }

    plain[0..2].copy_from_slice(&(size as u16).to_le_bytes());
    plain[2] = keyword_index;
    plain[3] = 0;
    plain[8..12].copy_from_slice(&client_tick.to_le_bytes());

    let mut pos = usize::from(PKEYWORD[usize::from(keyword_index) * 2]);
    let mut sum1: u8 = 0;
    let mut sum2: u8 = 0;

    let (chunks, tail) = plain[4..size].as_chunks::<4>();
    let (out_chunks, out_tail) = out[4..size].as_chunks_mut::<4>();
    for (p4, o4) in chunks.iter().zip(out_chunks.iter_mut()) {
        let base = pos & 0xFF;
        let d0 = KEY_DELTAS[base][0];
        let d1 = KEY_DELTAS[(base + 1) & 0xFF][1];
        let d2 = KEY_DELTAS[(base + 2) & 0xFF][2];
        let d3 = KEY_DELTAS[(base + 3) & 0xFF][3];
        let e0 = p4[0].wrapping_add(d0);
        let e1 = p4[1].wrapping_add(d1);
        let e2 = p4[2].wrapping_add(d2);
        let e3 = p4[3].wrapping_add(d3);
        *o4 = [e0, e1, e2, e3];
        sum1 = sum1
            .wrapping_add(p4[0])
            .wrapping_add(p4[1])
            .wrapping_add(p4[2])
            .wrapping_add(p4[3]);
        sum2 = sum2.wrapping_add(e0).wrapping_add(e1).wrapping_add(e2).wrapping_add(e3);
        pos += 4;
    }

    for (lane, (&p, o)) in tail.iter().zip(out_tail.iter_mut()).enumerate() {
        let enc = p.wrapping_add(KEY_DELTAS[pos & 0xFF][lane]);
        *o = enc;
        sum1 = sum1.wrapping_add(p);
        sum2 = sum2.wrapping_add(enc);
        pos += 1;
    }

    let checksum = sum2.wrapping_sub(sum1);
    plain[3] = checksum;
    out[0..4].copy_from_slice(&plain[0..4]);
    Ok(size)
}

/// Decrypts a single wire packet (`wire`) into `out`, returning `Ok(true)` if the checksum matched.
///
/// # Errors
///
/// Returns [`ProtocolError::InvalidPacketSize`] if `wire.len()` is outside [`HEADER_SIZE`]..=[`MAX_MESSAGE_SIZE`],
/// or [`ProtocolError::BufferTooSmall`] if `out.len() < wire.len()`.
pub fn decrypt_packet(wire: &[u8], out: &mut [u8]) -> Result<bool, ProtocolError> {
    let size = wire.len();
    if !(HEADER_SIZE..=MAX_MESSAGE_SIZE).contains(&size) {
        return Err(ProtocolError::InvalidPacketSize(size));
    }
    if out.len() < size {
        return Err(ProtocolError::BufferTooSmall {
            needed: size,
            available: out.len(),
        });
    }

    let i_keyword = wire[2];
    let want_checksum = wire[3];
    let mut pos = usize::from(PKEYWORD[usize::from(i_keyword) * 2]);
    out[0..4].copy_from_slice(&wire[0..4]);

    let mut sum1: u8 = 0;
    let mut sum2: u8 = 0;

    let (chunks, tail) = wire[4..size].as_chunks::<4>();
    let (out_chunks, out_tail) = out[4..size].as_chunks_mut::<4>();
    for (c4, o4) in chunks.iter().zip(out_chunks.iter_mut()) {
        let base = pos & 0xFF;
        let d0 = KEY_DELTAS[base][0];
        let d1 = KEY_DELTAS[(base + 1) & 0xFF][1];
        let d2 = KEY_DELTAS[(base + 2) & 0xFF][2];
        let d3 = KEY_DELTAS[(base + 3) & 0xFF][3];
        let p0 = c4[0].wrapping_sub(d0);
        let p1 = c4[1].wrapping_sub(d1);
        let p2 = c4[2].wrapping_sub(d2);
        let p3 = c4[3].wrapping_sub(d3);
        *o4 = [p0, p1, p2, p3];
        sum2 = sum2
            .wrapping_add(c4[0])
            .wrapping_add(c4[1])
            .wrapping_add(c4[2])
            .wrapping_add(c4[3]);
        sum1 = sum1.wrapping_add(p0).wrapping_add(p1).wrapping_add(p2).wrapping_add(p3);
        pos += 4;
    }

    for (lane, (&c, o)) in tail.iter().zip(out_tail.iter_mut()).enumerate() {
        let dec = c.wrapping_sub(KEY_DELTAS[pos & 0xFF][lane]);
        *o = dec;
        sum2 = sum2.wrapping_add(c);
        sum1 = sum1.wrapping_add(dec);
        pos += 1;
    }

    Ok(sum2.wrapping_sub(sum1) == want_checksum)
}
