//! # `dbsrv-core` — 100% Safe Rust Core for `derust` DBSrv
//!
//! This crate implements the core persistence domain, wire framing & cryptography,
//! anti-dupe item serial inference, account session registry, grind ranking engine,
//! guild transfer tables, and Prometheus text metrics ported from `server/dbsrv/`
//! and `server/common/CPSock.cpp`.
//!
//! Every line in this crate compiles under `#![forbid(unsafe_code)]`, eliminating
//! raw pointer casts, unguarded buffer writes, sentinel collisions, and integer
//! truncations identified during the C++17 codebase audit.
//!
//! ## Quick Example
//!
//! ```rust
//! use dbsrv_core::prng::W2Rng;
//! use dbsrv_core::protocol::cipher::{decrypt_packet, encrypt_packet};
//!
//! let mut rng = W2Rng::new(1);
//! let mut plain = [0u8; 16];
//! plain[0..2].copy_from_slice(&16u16.to_le_bytes());
//! plain[4..6].copy_from_slice(&0x0803u16.to_le_bytes());
//! plain[12..16].copy_from_slice(&0xDEADBEEFu32.to_le_bytes());
//!
//! let mut wire = vec![0u8; 16];
//! let keyword = (rng.next_u16() % 256) as u8;
//! let encrypted = encrypt_packet(&mut plain, &mut wire, keyword, 42).unwrap();
//! let mut decrypted = vec![0u8; encrypted];
//! let checksum_ok = decrypt_packet(&wire[..encrypted], &mut decrypted).unwrap();
//! assert!(checksum_ok);
//! assert_eq!(&decrypted[12..16], &0xDEADBEEFu32.to_le_bytes());
//! ```

#![forbid(unsafe_code)]

pub mod guild;
pub mod prng;
pub mod protocol;
pub mod ranking;
pub mod serials;
pub mod sessions;
pub mod workload;
