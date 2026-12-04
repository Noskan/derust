//! Registry of all 9 game-data sweeps (`docs/TESTES.md`, T3).

mod mixlist;
mod sw_combine;
mod sw_items;
mod sw_levels;
mod sw_map;
mod sw_monsters;
mod sw_quests;
mod sw_refine;
mod sw_shops;
mod sw_skills;

use crate::harness::ScenarioEnv;

/// Registered sweep entry (`name`, `source_file`, `run` function).
pub struct SweepEntry {
    pub name: &'static str,
    pub file: &'static str,
    pub run: fn(&mut ScenarioEnv) -> Result<(), String>,
}

/// Complete catalog of game-data sweeps matching `tests/scenario/sw_*.cpp`.
pub const ALL_SWEEPS: &[SweepEntry] = &[
    SweepEntry {
        name: "combine",
        file: "sw_combine.rs",
        run: sw_combine::run,
    },
    SweepEntry {
        name: "items",
        file: "sw_items.rs",
        run: sw_items::run,
    },
    SweepEntry {
        name: "levels",
        file: "sw_levels.rs",
        run: sw_levels::run,
    },
    SweepEntry {
        name: "map",
        file: "sw_map.rs",
        run: sw_map::run,
    },
    SweepEntry {
        name: "monsters",
        file: "sw_monsters.rs",
        run: sw_monsters::run,
    },
    SweepEntry {
        name: "quests",
        file: "sw_quests.rs",
        run: sw_quests::run,
    },
    SweepEntry {
        name: "refine",
        file: "sw_refine.rs",
        run: sw_refine::run,
    },
    SweepEntry {
        name: "shops",
        file: "sw_shops.rs",
        run: sw_shops::run,
    },
    SweepEntry {
        name: "skills",
        file: "sw_skills.rs",
        run: sw_skills::run,
    },
];
