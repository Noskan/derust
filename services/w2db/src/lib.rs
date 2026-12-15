//! w2db: camada de persistência PostgreSQL do derust (embutida no DBSrv e no w2gm) e CLI
//! operacional (`migrate`, `check`, `import`, `export`, `invite`, `recover-pending`, `prune`).

#![forbid(unsafe_code)]

pub mod admin;
pub mod auth;
pub mod check;
pub mod discord;
pub mod legacy;
pub mod market;
pub mod metrics;
pub mod model;
pub mod portal;
pub mod store;
pub mod transfer;
