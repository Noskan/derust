//! World query utilities matching `Scenario.h` (`ClientClick`, `MobKey`, `FindMobs`, `ItemByName`).

use tmsrv_core::packets::builders::build_create_mob;
use tmsrv_core::tables::{MAX_ITEMLIST, MAX_MOB, MAX_USER, MOB_EMPTY};

use crate::harness::ScenarioEnv;
use crate::packet::latin1_cstr;

/// What the Win32 client (`TMFieldScene::MouseClick_NPC`) sends when clicking an NPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    None,
    Shop,
    Cargo,
    SkillMaster,
    Quest,
    Challenge,
    Panel,
}

/// Chebyshev distance matching `BASE_GetDistance` / `Harness.cpp::Distance`.
#[must_use]
pub fn distance(x1: i32, y1: i32, x2: i32, y2: i32) -> i32 {
    (x1 - x2).abs().max((y1 - y2).abs())
}

/// Cleans a mob/NPC name (`spaces`/`tabs`/`/` -> `_`, trailing spaces/`_` trimmed).
#[must_use]
pub fn clean_ident(raw: &str, trim_trailing: bool) -> String {
    let mut s = raw.to_owned();
    if trim_trailing {
        while s.ends_with(' ') || s.ends_with('_') {
            s.pop();
        }
    }
    s.chars()
        .map(|c| if matches!(c, ' ' | '\t' | '/') { '_' } else { c })
        .collect()
}

/// Stable mob key `<MobName>.<GenerateIndex>` matching `Harness.cpp::MobKey`.
#[must_use]
pub fn mob_key(env: &ScenarioEnv, mob: usize) -> String {
    let name = latin1_cstr(&env.world.mobs[mob].mob.mob_name);
    format!("{}.{}", clean_ident(&name, false), env.world.mobs[mob].generate_index)
}

impl ScenarioEnv {
    /// Returns the `(merchant_type & 0xF, head_index)` seen by clients via `MSG_CreateMob`.
    pub fn visible_npc(&mut self, npc: usize) -> (i32, i16) {
        let tick = self.sink.tick_ms();
        let br_state = self.world.world_state.br_state;
        let (msg, _) = build_create_mob(&mut self.world.mobs, npc, tick, br_state);
        let typ = i32::from(msg.score.merchant & 0xF);
        let head = self.world.mobs[npc].mob.equip[0].index;
        (typ, head)
    }

    /// Mirrors `Harness.cpp::ClientClick(int npc)` (exact client click routing table).
    pub fn client_click(&mut self, npc: usize) -> Click {
        let (typ, head) = self.visible_npc(npc);
        let tx = self.world.mobs[npc].target_x;
        let ty = self.world.mobs[npc].target_y;
        let rx = tx >> 7;
        let ry = ty >> 7;
        if typ == 1 {
            return Click::Shop;
        }
        if typ == 2 && head != 51 {
            return Click::Cargo;
        }
        if typ == 3 {
            return Click::SkillMaster;
        }
        if (2148..=2156).contains(&tx) && (2067..=2076).contains(&ty) && head == 51 && rx == 16 && ry == 16 {
            return Click::Panel;
        }
        if head == 67 && rx == 16 && ry == 16 {
            return Click::Panel;
        }
        if (head == 67 && ((rx == 13 && ry == 13) || (rx == 28 && ry == 24) || (typ == 8 && rx == 25 && ry == 13)))
            || (head == 54 && ry == 13 && (rx == 19 || rx == 25))
            || head == 55
            || head == 56
            || (head == 66 && rx == 25 && ry == 13)
            || head == 68
        {
            return Click::Panel;
        }
        if head == 57 {
            return Click::Panel;
        }
        if head == 63 && typ == 7 && rx == 16 && ry == 16 {
            return Click::Panel;
        }
        if typ == 4 || (8..=15).contains(&typ) {
            if typ == 9 && head == 51 {
                return Click::Panel;
            }
            return Click::Quest;
        }
        if (6..=8).contains(&typ) {
            return Click::Challenge;
        }
        Click::None
    }

    /// Finds an item's first index in `ItemList` by exact name.
    #[must_use]
    pub fn item_by_name(&self, name: &str) -> Option<usize> {
        for idx in 1..MAX_ITEMLIST {
            if let Some(it) = self.world.item_list.get(idx as i32)
                && latin1_cstr(&it.name) == name
            {
                return Some(idx);
            }
        }
        None
    }

    /// Returns item display name (or `"?"` when absent).
    #[must_use]
    pub fn item_name(&self, idx: i32) -> String {
        self.world
            .item_list
            .get(idx)
            .map_or_else(|| "?".to_owned(), |e| latin1_cstr(&e.name))
    }

    /// Returns living mobs matching `name` within `radius` (`< 0` = whole map), sorted by distance.
    #[must_use]
    pub fn find_mobs(&self, name: &str, x: i32, y: i32, radius: i32) -> Vec<usize> {
        let mut found = Vec::new();
        for (i, m) in self.world.mobs.iter().enumerate().take(MAX_MOB).skip(MAX_USER) {
            if m.mode == MOB_EMPTY || m.mob.current_score.hp <= 0 {
                continue;
            }
            if latin1_cstr(&m.mob.mob_name) != name {
                continue;
            }
            let d = distance(m.target_x, m.target_y, x, y);
            if radius >= 0 && d > radius {
                continue;
            }
            found.push((d, i));
        }
        found.sort_unstable();
        found.into_iter().map(|(_, i)| i).collect()
    }

    #[must_use]
    pub fn find_mob(&self, name: &str, x: i32, y: i32, radius: i32) -> Option<usize> {
        self.find_mobs(name, x, y, radius).into_iter().next()
    }

    /// Finds the nearest NPC (`merchant != 0`) with exact name.
    #[must_use]
    pub fn find_npc(&self, name: &str) -> Option<usize> {
        (MAX_USER..MAX_MOB).find(|&i| {
            let m = &self.world.mobs[i];
            m.mode != MOB_EMPTY && m.mob.merchant != 0 && latin1_cstr(&m.mob.mob_name) == name
        })
    }
}
