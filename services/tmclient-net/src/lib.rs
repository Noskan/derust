//! # `tmclient-net` — 100% Safe Rust Client Network Edge for `TMProject`
//!
//! Replaces the legacy C++17 `client/src/net/CPSock.{h,cpp}` packet framing, stream cipher,
//! keyword rotation, checksum validation, and ring-buffer management with a memory-safe
//! (`#![forbid(unsafe_code)]`), phase-aligned SIMD-accelerated engine.
//!
//! ## Architectural Guarantees
//!
//! 1. **Zero `unsafe` blocks**: Enforced at compile time via `#![forbid(unsafe_code)]`.
//! 2. **8-byte aligned packet delivery**: Decrypted packets are written into an `align(8)` buffer
//!    ([`session::AlignedPacketBuf`]), eliminating the unaligned `STRUCT_MOB` / `int64_t` Undefined
//!    Behavior present in `CPSock::ReadMessage` (`CPSock.cpp:371`).
//! 3. **Phase-aligned `4 × 512B` SoA keystream**: Exploits `256 % 4 == 0` so each `(pos0 & 3)`
//!    phase maps to a contiguous linear keystream slice, allowing LLVM to auto-vectorize packet
//!    encryption and decryption into SSE2/AVX2 `vpaddb` + `vpsadbw` instructions.
//!
//! ## Quick Example
//!
//! ```rust
//! use tmclient_net::header::{INIT_CODE, PacketHeader};
//! use tmclient_net::prng::W2Rng;
//! use tmclient_net::session::{ClientNetSession, ReadErrorCode};
//!
//! let mut rng = W2Rng::new(7);
//! let mut tx = ClientNetSession::new_connected();
//! let mut rx = ClientNetSession::new_uninitialized_connected();
//!
//! // Build a 20-byte plaintext WYD packet (12-byte header + 8-byte payload).
//! let mut plain = [0u8; 20];
//! PacketHeader {
//!     size: 20,
//!     keyword: 0,
//!     checksum: 0,
//!     msg_type: 0x020D,
//!     id: 1,
//!     tick: 0,
//! }
//! .encode(&mut plain)
//! .unwrap();
//! plain[12..20].copy_from_slice(b"DERUST77");
//!
//! tx.add_message(&mut plain, None, 12_345, &mut rng).unwrap();
//!
//! // Deliver 4-byte INIT_CODE handshake + encrypted packet bytes to receiver.
//! rx.append_recv(&INIT_CODE.to_le_bytes()).unwrap();
//! rx.append_recv(tx.pending_send_bytes()).unwrap();
//!
//! let out = rx.read_message(&[0; 4]).unwrap().expect("complete frame");
//! assert_eq!(out.error_code, ReadErrorCode::None);
//! assert_eq!(&rx.last_message()[12..20], b"DERUST77");
//! ```

#![forbid(unsafe_code)]

use std::fmt;

pub mod cipher;
pub mod external;
pub mod header;
pub mod prng;
pub mod session;
pub mod types;
pub mod workload;

/// Domain errors returned by packet header, cipher, and buffer operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetError {
    /// Socket is not active (`Sock == 0` in legacy `CPSock`).
    Disconnected,
    /// Provided slice or wire `Size` is smaller than the 12-byte `MSG_STANDARD` header.
    PacketTooSmall {
        /// Minimum required byte length.
        needed: usize,
        /// Actual byte length supplied.
        available: usize,
    },
    /// Packet or chunk exceeds the `131_072`-byte buffer capacity.
    BufferOverflow {
        /// Attempted total byte count.
        attempted: usize,
        /// Maximum buffer capacity in bytes.
        capacity: usize,
    },
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Disconnected => write!(f, "socket is disconnected"),
            Self::PacketTooSmall { needed, available } => {
                write!(f, "packet too small: needed at least {needed} bytes, got {available}")
            }
            Self::BufferOverflow { attempted, capacity } => {
                write!(
                    f,
                    "buffer overflow: attempted {attempted} bytes, capacity is {capacity}"
                )
            }
        }
    }
}

impl std::error::Error for NetError {}
