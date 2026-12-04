//! Public and internal value types shared across the bot state machine.

use std::collections::BTreeMap;
use std::net::Ipv4Addr;

use dbsrv_core::protocol::types::Item;
use tmsrv_core::tables::{MAX_CARRY, MAX_EQUIP};

/// Connection and runtime options shared across the bot fleet.
#[derive(Debug, Clone)]
pub struct BotOptions {
    pub host: Ipv4Addr,
    pub port: u16,
    pub races: bool,
    pub source_net: bool,
    pub verbose: bool,
}

/// Per-bot action, race, refusal, and diagnostic note counters.
#[derive(Debug, Default)]
pub struct BotStats {
    pub count: BTreeMap<String, i64>,
    pub races: BTreeMap<String, i64>,
    pub refusals: BTreeMap<String, i64>,
    pub notes: Vec<String>,
}

impl BotStats {
    pub fn inc(&mut self, key: &str) {
        *self.count.entry(key.to_owned()).or_insert(0) += 1;
    }

    pub fn inc_race(&mut self, key: &str) {
        *self.races.entry(key.to_owned()).or_insert(0) += 1;
    }

    pub fn note(&mut self, msg: String) {
        if self.notes.len() < 40 {
            self.notes.push(msg);
        }
    }
}

/// Visible entity (`CreateMob`) tracked in the bot's viewport.
#[derive(Debug, Clone, Default)]
pub struct SeenMob {
    pub x: i32,
    pub y: i32,
    pub name: String,
    pub hp: i32,
    pub max_hp: i32,
    pub level: i32,
}

/// Visible ground item (`CreateItem`) tracked in the bot's viewport.
#[derive(Debug, Clone, Copy, Default)]
pub struct GroundItem {
    pub x: i32,
    pub y: i32,
    pub item: Item,
}

/// Final post-logout inventory snapshot verified against Postgres by `tools/load_bots.py`.
#[derive(Debug, Clone)]
pub struct FinalSnapshot {
    pub carry: [Item; MAX_CARRY],
    pub equip: [Item; MAX_EQUIP],
    pub coin: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Offline,
    Connecting,
    WaitAccount,
    WaitSecure,
    WaitChar,
    Playing,
    WaitLogout,
    SelChar,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    None,
    Hunt,
    Shop,
    Drop,
    Combine,
    Refine,
    Scroll,
    Chat,
    Joint,
    Led,
}

impl Act {
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "nada",
            Self::Hunt => "caça",
            Self::Shop => "loja",
            Self::Drop => "chão",
            Self::Combine => "composição",
            Self::Refine => "refino",
            Self::Scroll => "pergaminho",
            Self::Chat => "chat",
            Self::Joint => "a dois (guia)",
            Self::Led => "a dois (guiado)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JointKind {
    Trade,
    TradeConfirmCancel,
    TradeDisconnect,
    Party,
    PickupRace,
}

impl JointKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Trade => "trade",
            Self::TradeConfirmCancel => "trade_confirm_cancel",
            Self::TradeDisconnect => "trade_disconnect",
            Self::Party => "party",
            Self::PickupRace => "pickup_race",
        }
    }
}

/// Lightweight read-only snapshot of a bot's buddy used during activity selection and chat.
#[derive(Debug, Clone)]
pub struct BuddyInfo {
    pub slot: usize,
    pub playing: bool,
    pub dead: bool,
    pub stopping: bool,
    pub is_led: bool,
    pub free_carry: usize,
    pub name: String,
}
