//! # `tmsrv-core` — 100% Safe Rust Deterministic Domain Kernel for `derust` TMSrv
//!
//! Ported from `server/common/{Basedef,BaseCombat,BaseLoaders,RateLimit}` and
//! `server/tmsrv/{core/{ServerMetrics,Rejects},net/{NetGuard,GetFunc,ProcessClientMessage}}`
//! under `#![forbid(unsafe_code)]`, eliminating raw pointer arithmetic bugs, integer
//! divide-by-zero crashes, out-of-bounds table reads/writes, and process-global state.
//!
//! ## Quick Example
//!
//! ```rust
//! use dbsrv_core::prng::W2Rng;
//! use tmsrv_core::combat::get_damage;
//! use tmsrv_core::world::get_village;
//!
//! let mut rng = W2Rng::new(42);
//! assert!(get_damage(600, 300, 12, &mut rng) > 0);
//! assert_eq!(get_village(2100, 2100), 0);
//! ```

#![forbid(unsafe_code)]

pub mod combat;
pub mod combine;
pub mod dispatch;
pub mod entities;
pub mod items;
pub mod loaders;
pub mod metrics;
pub mod netguard;
pub mod packets;
pub mod scores;
pub mod strings;
pub mod systems;
pub mod tables;
pub mod workload;
pub mod workload_slice10;
mod workload_slice10_data;
mod workload_slice10_setup;
mod workload_slice10_sink;
pub mod workload_slice11;
mod workload_slice11_data;
mod workload_slice11_setup;
mod workload_slice11_sink;
pub mod workload_slice12;
mod workload_slice12_data;
mod workload_slice12_setup;
mod workload_slice12_sink;
pub mod workload_slice13;
mod workload_slice13_data;
mod workload_slice13_setup;
mod workload_slice13_sink;
pub mod workload_slice14;
pub mod workload_slice14_data;
mod workload_slice14_setup;
mod workload_slice14_sink;
pub mod workload_slice15;
pub mod workload_slice15_data;
mod workload_slice15_setup;
mod workload_slice15_sink;
pub mod workload_slice16;
pub mod workload_slice16_data;
mod workload_slice16_setup;
mod workload_slice16_sink;
pub mod workload_slice17;
pub mod workload_slice17_data;
mod workload_slice17_setup;
mod workload_slice17_sink;
pub mod workload_slice18;
pub mod workload_slice18_data;
mod workload_slice18_setup;
mod workload_slice18_sink;
pub mod workload_slice19;
pub mod workload_slice19_data;
mod workload_slice19_setup;
mod workload_slice19_sink;
pub mod workload_slice2;
pub mod workload_slice20;
pub mod workload_slice20_data;
mod workload_slice20_setup;
mod workload_slice20_sink;
pub mod workload_slice21;
pub mod workload_slice21_data;
mod workload_slice21_setup;
mod workload_slice21_sink;
pub mod workload_slice22;
pub mod workload_slice22_data;
mod workload_slice22_setup;
mod workload_slice22_sink;
pub mod workload_slice23;
pub mod workload_slice23_data;
mod workload_slice23_setup;
mod workload_slice23_sink;
pub mod workload_slice24;
pub mod workload_slice24_data;
mod workload_slice24_setup;
mod workload_slice24_sink;
pub mod workload_slice25;
pub mod workload_slice25_data;
mod workload_slice25_setup;
mod workload_slice25_sink;
pub mod workload_slice26;
pub mod workload_slice26_data;
mod workload_slice26_setup;
mod workload_slice26_sink;
pub mod workload_slice3;
pub mod workload_slice4;
mod workload_slice4_setup;
pub mod workload_slice5;
mod workload_slice5_setup;
pub mod workload_slice6;
mod workload_slice6_setup;
pub mod workload_slice7;
mod workload_slice7_setup;
mod workload_slice7_sink;
pub mod workload_slice8;
mod workload_slice8_data;
mod workload_slice8_setup;
mod workload_slice8_sink;
pub mod workload_slice9;
mod workload_slice9_data;
mod workload_slice9_setup;
mod workload_slice9_sink;
pub mod world;
