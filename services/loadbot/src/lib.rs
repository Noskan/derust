//! # `loadbot` — 100% Safe Rust B4 Load-Testing Bot Fleet
//!
//! Idiomatic Safe Rust replacement for `tests/loadbot/` preserving 1:1 CLI,
//! `bots.json` reporting, deterministic bot plans, account generation, and B4
//! gameplay/race coverage against `DBSrv` + `TMSrv` + `w2db`.

#![forbid(unsafe_code)]

pub mod accounts;
pub mod bot;
pub mod cli;
pub mod fleet;
pub mod net;
pub mod plan;
pub mod protocol;
pub mod report;
pub mod rng;
pub mod route;
pub mod world;
