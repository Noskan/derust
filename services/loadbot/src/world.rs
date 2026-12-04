//! Read-only world snapshot loaded from a server game-tree without `chdir()` or globals.

#[path = "world_load.rs"]
mod load;

use std::fs;
use std::path::Path;

use tmsrv_core::loaders::config::GameConfig;
use tmsrv_core::loaders::language::{LanguageTable, load_mobname_bytes};
use tmsrv_core::strings::EnglishTable;
use tmsrv_core::tables::effects::EffectTable;
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::world_event_tables::DEFAULT_GUILD_ZONES;
use tmsrv_core::tables::{MAX_GRIDX, MAX_GRIDY};
use tmsrv_core::world::attribute_io::attribute_map_from_bytes;
use tmsrv_core::world::terrain::{AttributeMap, HeightMap};

use load::{
    build_blocked_grids, build_refusal_patterns, load_npc_generators, read_common_or_run, select_canonical_items,
};

pub(crate) const CELL_SIZE: i32 = 4;
pub(crate) const CELLS_PER_AXIS: usize = MAX_GRIDX / (CELL_SIZE as usize);

const CITY_NAMES: [&str; 5] = ["Armia", "Azran", "Erion", "Nippleheim", "Noatum"];

/// Monster generator spawn point from `NPCGener.txt`.
#[derive(Debug, Clone)]
pub struct Spot {
    pub x: i32,
    pub y: i32,
    pub level: i32,
    pub mob: String,
}

/// Merchant NPC shop (`Merchant == 1`).
#[derive(Debug, Clone)]
pub struct Shop {
    pub x: i32,
    pub y: i32,
    pub name: String,
    pub city: Option<usize>,
    pub items: Vec<(usize, i16)>,
}

/// Town zone metadata derived from `DEFAULT_GUILD_ZONES`.
#[derive(Debug, Clone)]
pub struct City {
    pub name: String,
    pub start_x: i32,
    pub start_y: i32,
    pub x1: i32,
    pub y1: i32,
    pub x2: i32,
    pub y2: i32,
}

/// Longest literal substring of a `_NN_` refusal message for panel matching.
#[derive(Debug, Clone)]
pub struct RefusalPattern {
    pub literal: String,
    pub name: &'static str,
}

/// Immutable world query snapshot shared across all bots.
#[derive(Debug, Clone)]
pub struct World {
    pub spots: Vec<Spot>,
    pub shops: Vec<Shop>,
    pub cities: Vec<City>,
    pub free_exp: i32,
    pub potion: i16,
    pub return_scroll: i16,
    pub plain_weapon: i16,
    pub junk: i16,
    pub item_list: ItemList,
    pub heights: HeightMap,
    pub refusals: Vec<RefusalPattern>,
    huntable: Vec<String>,
    pub(crate) blocked_low: Vec<bool>,
    pub(crate) blocked_high: Vec<bool>,
}

/// Decodes a NUL-terminated Latin-1 byte slice into UTF-8 `String`.
#[must_use]
pub fn latin1_cstr(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    raw[..end].iter().map(|&b| char::from(b)).collect()
}

/// Decodes a NUL-terminated mob name replacing underscores with spaces.
#[must_use]
pub fn clean_mob_name(raw: &[u8]) -> String {
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    raw[..end]
        .iter()
        .map(|&b| if b == b'_' { ' ' } else { char::from(b) })
        .collect()
}

pub(crate) fn city_at_slice(cities: &[City], x: i32, y: i32) -> Option<usize> {
    cities
        .iter()
        .position(|c| x >= c.x1 && x <= c.x2 && y >= c.y1 && y <= c.y2)
}

impl World {
    /// Loads the game-tree (`<tree>/Common` and `<tree>/TMSRV/Run`) without changing cwd.
    pub fn load(tree: &Path) -> Result<Self, String> {
        let common = tree.join("Common");
        let run = tree.join("TMSRV").join("Run");
        if !run.is_dir() {
            return Err(format!("não achei {}", run.display()));
        }

        let effects = read_common_or_run(&common, &run, "ItemEffect.h")
            .map(|b| EffectTable::parse_header(&String::from_utf8_lossy(&b)))
            .unwrap_or_default();

        let item_csv = read_common_or_run(&common, &run, "itemlist.csv")
            .ok_or_else(|| format!("faltou itemlist.csv em {}", tree.display()))?;
        let mut item_list = ItemList::new();
        item_list.apply_csv(&String::from_utf8_lossy(&item_csv), &effects);
        if let Some(extra) = read_common_or_run(&common, &run, "extraitem.csv") {
            item_list.apply_csv(&String::from_utf8_lossy(&extra), &effects);
        }

        let mut english = EnglishTable::new();
        if let Some(mobname) = read_common_or_run(&common, &run, "MobName.txt") {
            load_mobname_bytes(&mut english, &mobname, 0);
        }

        let lang = read_common_or_run(&common, &run, "strdef.txt")
            .or_else(|| fs::read(run.join("Language.txt")).ok())
            .map(|b| LanguageTable::from_txt_bytes(&b))
            .unwrap_or_default();
        let refusals = build_refusal_patterns(&lang);

        let game_cfg = fs::read(run.join("gameconfig.txt"))
            .ok()
            .and_then(|b| GameConfig::from_bytes(&b).ok())
            .unwrap_or_else(GameConfig::default_legacy);
        let free_exp = game_cfg.free_exp;

        let attr: AttributeMap = read_common_or_run(&common, &run, "AttributeMap.dat")
            .map(|b| attribute_map_from_bytes(&b))
            .unwrap_or_default();
        let hm_raw =
            fs::read(run.join("heightmap.dat")).map_err(|_| format!("faltou heightmap.dat em {}", run.display()))?;
        let expected_hm = MAX_GRIDX * MAX_GRIDY;
        if hm_raw.len() < expected_hm {
            return Err("heightmap.dat curto demais".to_owned());
        }
        let mut heights = HeightMap::new(0, 0, MAX_GRIDX as i32, MAX_GRIDY as i32);
        for (dst, &b) in heights.cells_mut().iter_mut().zip(hm_raw.iter().take(expected_hm)) {
            *dst = b as i8;
        }
        heights.apply_attribute(&attr, MAX_GRIDX as i32);

        let cities: Vec<City> = DEFAULT_GUILD_ZONES
            .iter()
            .enumerate()
            .map(|(i, z)| City {
                name: CITY_NAMES
                    .get(i)
                    .map_or_else(|| format!("cidade{i}"), |&s| s.to_owned()),
                start_x: z.start_x,
                start_y: z.start_y,
                x1: z.vx1,
                y1: z.vy1,
                x2: z.vx2,
                y2: z.vy2,
            })
            .collect();

        let (shops, spots, huntable) = load_npc_generators(&run, &english, &cities);
        let (potion, return_scroll, plain_weapon, junk) = select_canonical_items(&item_list, &shops);
        let (blocked_low, blocked_high) = build_blocked_grids(&attr);

        if spots.is_empty() || shops.is_empty() || potion == 0 || return_scroll == 0 || plain_weapon == 0 || junk == 0 {
            return Err(format!(
                "faltou algo no mundo: {} áreas, {} lojas, poção {}, pergaminho {}, arma {}, avulso {}",
                spots.len(),
                shops.len(),
                potion,
                return_scroll,
                plain_weapon,
                junk
            ));
        }

        Ok(Self {
            spots,
            shops,
            cities,
            free_exp,
            potion,
            return_scroll,
            plain_weapon,
            junk,
            item_list,
            heights,
            refusals,
            huntable,
            blocked_low,
            blocked_high,
        })
    }

    /// Returns `true` when `name` matches a huntable monster template.
    #[must_use]
    pub fn huntable(&self, name: &str) -> bool {
        self.huntable.binary_search_by(|s| s.as_str().cmp(name)).is_ok()
    }

    /// Returns `true` when `(x, y)` is outside the map or inside a forbidden zone for `level`.
    #[must_use]
    pub fn forbidden(&self, x: i32, y: i32, level: i32) -> bool {
        if x < 0 || y < 0 || x >= MAX_GRIDX as i32 || y >= MAX_GRIDY as i32 {
            return true;
        }
        let table = if level >= self.free_exp {
            &self.blocked_high
        } else {
            &self.blocked_low
        };
        let cx = (x / CELL_SIZE) as usize;
        let cy = (y / CELL_SIZE) as usize;
        table[cy * CELLS_PER_AXIS + cx]
    }

    /// Returns the index of the nearest city shop selling `item` together with its carry slot.
    #[must_use]
    pub fn shop_selling(&self, item: i16, x: i32, y: i32) -> Option<(usize, usize)> {
        let mut best: Option<(usize, usize)> = None;
        let mut best_dist = i32::MAX;
        for (i, s) in self.shops.iter().enumerate() {
            if s.city.is_none() {
                continue;
            }
            for &(slot, idx) in &s.items {
                if idx != item {
                    continue;
                }
                let d = (s.x - x).abs().max((s.y - y).abs());
                if d < best_dist {
                    best_dist = d;
                    best = Some((i, slot));
                }
            }
        }
        best
    }

    /// Returns the city containing `(x, y)`, if any.
    #[must_use]
    pub fn city_at(&self, x: i32, y: i32) -> Option<usize> {
        city_at_slice(&self.cities, x, y)
    }

    /// Returns the display name of item `index` (empty string if absent).
    #[must_use]
    pub fn item_name(&self, index: i16) -> String {
        self.item_list
            .get(i32::from(index))
            .map_or_else(String::new, |e| latin1_cstr(e.name_bytes()))
    }

    /// Matches a server `MSG_MessagePanel` string against known `_NN_` refusal literals.
    #[must_use]
    pub fn match_refusal(&self, text: &str) -> Option<&'static str> {
        let mut best: Option<&RefusalPattern> = None;
        for pat in &self.refusals {
            if text.contains(pat.literal.as_str()) && best.is_none_or(|b| pat.literal.len() > b.literal.len()) {
                best = Some(pat);
            }
        }
        best.map(|p| p.name)
    }
}
