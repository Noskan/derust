//! Safe Rust in-process scenario and game-data sweep harness against production `tmsrv::world::TmWorld`.
#![forbid(unsafe_code)]

pub mod fake_db;
pub mod harness;
pub mod packet;
pub mod runner;
pub mod sweeps;
