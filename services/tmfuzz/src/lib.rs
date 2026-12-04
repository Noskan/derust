//! Safe Rust fuzzing harness for `TMSrv` packet framing (`PacketFramer`) and client message sequences (`TmWorld`).
#![forbid(unsafe_code)]

pub mod client_target;
pub mod mutator;
pub mod rng;
pub mod runner;
pub mod sock_target;
