//! Safe Rust drop-in `TMSrv` daemon built cleanly on top of `tmsrv-core` and `dbsrv-core`.
#![forbid(unsafe_code)]

pub mod runtime;
pub mod sink;
pub mod world;
