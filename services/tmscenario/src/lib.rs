//! Safe Rust in-process `TMSrv` scenario & game-data sweep harness (`tests/scenario/`).
#![forbid(unsafe_code)]

pub mod fake_db;
pub mod harness;
pub mod packet;
pub mod packet_sc;
pub mod runner;
pub mod scenarios;
pub mod sweeps;
