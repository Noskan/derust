//! # `dbsrv` — 100% Safe Rust Drop-In `DBSrv` Daemon
//!
//! Replaces `server/dbsrv/` with an async `tokio` + `tonic` daemon layered directly
//! on [`dbsrv_core`], maintaining wire binary parity with `TMSrv`, `LoginClient.exe`,
//! and `w2db` while compiling under `#![forbid(unsafe_code)]`.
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

/// Generated `w2db.v1` protobuf & `tonic` gRPC client bindings.
pub mod pb {
    tonic::include_proto!("w2db.v1");
}

pub mod runtime;
pub mod state;
pub mod storage;
pub mod wire;
pub mod workload;
