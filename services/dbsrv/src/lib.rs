//! # `dbsrv` — 100% Safe Rust Drop-In `DBSrv` Daemon
//!
//! Replaces `server/dbsrv/` with an async `tokio` daemon layered directly on
//! [`dbsrv_core`] and [`w2db`] (PostgreSQL `PgPool`), maintaining wire binary parity
//! with `TMSrv` and `LoginClient` while compiling under `#![forbid(unsafe_code)]`.
//!
//! ## Quick Example
//!
//! ```rust
//! use dbsrv::wire::{MsgHeader, encode_signal, opcodes};
//!
//! let pkt = encode_signal(opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT, 7, &[]);
//! assert_eq!(pkt.len(), 12);
//! let hdr = MsgHeader::decode(&pkt).unwrap();
//! assert_eq!(hdr.kind, opcodes::DB_ACCOUNT_LOGIN_FAIL_ACCOUNT);
//! assert_eq!(hdr.id, 7);
//! ```

#![forbid(unsafe_code)]

pub mod runtime;
pub mod state;
pub mod storage;
pub mod wire;
pub mod workload;
