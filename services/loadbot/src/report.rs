//! `bots.json` report serializer matching the exact schema parsed by `tools/load_bots.py`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use dbsrv_core::protocol::types::Item;
use serde::Serialize;

use crate::bot::Bot;

/// 8-integer item tuple `[slot, index, ef0, ev0, ef1, ev1, ef2, ev2]`.
pub type ItemTuple = [i32; 8];

/// Per-bot post-logout inventory record verified against Postgres by `tools/load_bots.py`.
#[derive(Debug, Clone, Serialize)]
pub struct FinalBotRecord {
    pub account: String,
    pub name: String,
    pub coin: i32,
    pub carry: Vec<ItemTuple>,
    pub equip: Vec<ItemTuple>,
}

/// Top-level JSON report written by `loadbot run --report <path>`.
#[derive(Debug, Clone, Serialize)]
pub struct FleetReport {
    pub bots: usize,
    pub seconds: f64,
    pub seed: u64,
    pub count: BTreeMap<String, i64>,
    pub races: BTreeMap<String, i64>,
    pub refusals: BTreeMap<String, i64>,
    pub notes: Vec<String>,
    #[serde(rename = "final")]
    pub final_snapshots: Vec<FinalBotRecord>,
}

fn encode_items(items: &[Item]) -> Vec<ItemTuple> {
    items
        .iter()
        .enumerate()
        .filter(|(_, it)| it.index != 0)
        .map(|(slot, it)| {
            [
                slot as i32,
                i32::from(it.index),
                i32::from(it.effects[0].effect),
                i32::from(it.effects[0].value),
                i32::from(it.effects[1].effect),
                i32::from(it.effects[1].value),
                i32::from(it.effects[2].effect),
                i32::from(it.effects[2].value),
            ]
        })
        .collect()
}

/// Aggregates all bot counters and final snapshots into a [`FleetReport`].
#[must_use]
pub fn build_report(bots: &[Bot], seconds: f64, seed: u64) -> FleetReport {
    let mut count = BTreeMap::new();
    let mut races = BTreeMap::new();
    let mut refusals = BTreeMap::new();
    let mut notes = Vec::new();
    let mut final_snapshots = Vec::new();

    for b in bots {
        for (k, &v) in &b.stats.count {
            *count.entry(k.clone()).or_insert(0) += v;
        }
        for (k, &v) in &b.stats.races {
            *races.entry(k.clone()).or_insert(0) += v;
        }
        for (k, &v) in &b.stats.refusals {
            *refusals.entry(k.clone()).or_insert(0) += v;
        }
        for n in &b.stats.notes {
            if notes.len() < 300 {
                notes.push(n.clone());
            }
        }
        if let Some(snap) = &b.final_snapshot {
            final_snapshots.push(FinalBotRecord {
                account: b.plan.account.clone(),
                name: b.plan.name.clone(),
                coin: snap.coin,
                carry: encode_items(&snap.carry),
                equip: encode_items(&snap.equip),
            });
        }
    }

    let rounded_secs = (seconds * 10.0).round() / 10.0;
    FleetReport {
        bots: bots.len(),
        seconds: rounded_secs,
        seed,
        count,
        races,
        refusals,
        notes,
        final_snapshots,
    }
}

/// Serializes `report` to `path` (or stdout when `path` is `None`).
pub fn write_report(path: Option<&Path>, report: &FleetReport) -> Result<(), String> {
    let json = serde_json::to_string_pretty(report).map_err(|e| format!("erro JSON: {e}"))?;
    if let Some(p) = path {
        fs::write(p, format!("{json}\n")).map_err(|e| format!("não gravei {}: {e}", p.display()))
    } else {
        println!("{json}");
        Ok(())
    }
}
