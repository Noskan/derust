//! w2gm: portal público (landing, ranking, Conta Mestre Google, Turnstile), painel de GM e bot do
//! Discord do derust. Fala direto com o Postgres pela biblioteca do w2db. Ver docs/GM.md.

pub mod bot;
pub mod gmauth;
pub mod market_web;
pub mod oauth;
pub mod portal;
pub mod turnstile;
pub mod web;
