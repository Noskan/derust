//! Helper loaders for `NPCGener.txt`, canonical shop items, refusal literals, and blocked zones.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use dbsrv_core::protocol::account_types::Mob;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::{get_item_ability, get_static_item_ability};
use tmsrv_core::loaders::language::LanguageTable;
use tmsrv_core::loaders::npc_gen::parse_npc_gener_bytes;
use tmsrv_core::loaders::read_mob_bytes;
use tmsrv_core::metrics::messages::tm_message_name;
use tmsrv_core::metrics::outcomes::tm_message_is_refusal;
use tmsrv_core::strings::EnglishTable;
use tmsrv_core::tables::effects::{EF_AMOUNT, EF_ITEMLEVEL, EF_MOBTYPE, EF_NOSANC, EF_VOLATILE};
use tmsrv_core::tables::item_list::ItemList;
use tmsrv_core::tables::spawn_tables::CASTLE_QUEST_POSITION;
use tmsrv_core::tables::{MAX_CARRY, MAX_GRIDX, MAX_GRIDY, MAX_ITEMLIST, MAX_STRING};
use tmsrv_core::world::terrain::AttributeMap;

use super::{CELL_SIZE, CELLS_PER_AXIS, City, RefusalPattern, Shop, Spot, city_at_slice, clean_mob_name, latin1_cstr};

pub(crate) fn read_common_or_run(common: &Path, run: &Path, rel: &str) -> Option<Vec<u8>> {
    fs::read(common.join(rel)).ok().or_else(|| fs::read(run.join(rel)).ok())
}

fn in_castle_room(x: i32, y: i32) -> bool {
    CASTLE_QUEST_POSITION
        .iter()
        .any(|r| x >= r[0] && y >= r[1] && x <= r[2] && y <= r[3])
}

pub(crate) fn build_blocked_grids(attr: &AttributeMap) -> (Vec<bool>, Vec<bool>) {
    let total_cells = CELLS_PER_AXIS * CELLS_PER_AXIS;
    let mut blocked_low = vec![false; total_cells];
    let mut blocked_high = vec![false; total_cells];
    for cy in 0..CELLS_PER_AXIS {
        for cx in 0..CELLS_PER_AXIS {
            let wx = (cx as i32) * CELL_SIZE;
            let wy = (cy as i32) * CELL_SIZE;
            let a = attr.get_world(wx, wy);
            let mut castle = false;
            'room: for dy in 0..CELL_SIZE {
                for dx in 0..CELL_SIZE {
                    if in_castle_room(wx + dx, wy + dy) {
                        castle = true;
                        break 'room;
                    }
                }
            }
            let idx = cy * CELLS_PER_AXIS + cx;
            blocked_low[idx] = (a & 0x20) != 0 || castle;
            blocked_high[idx] = (a & 0x20) != 0 || (a & 0x80) != 0 || castle;
        }
    }
    (blocked_low, blocked_high)
}

pub(crate) fn build_refusal_patterns(lang: &LanguageTable) -> Vec<RefusalPattern> {
    let mut out = Vec::new();
    for id in 0..MAX_STRING {
        let Some(name) = tm_message_name(id as i32) else {
            continue;
        };
        if !tm_message_is_refusal(id as i32) {
            continue;
        }
        let Some(raw) = lang.get_raw(id as i32) else {
            continue;
        };
        let text = latin1_cstr(raw);
        let bytes = text.as_bytes();
        let mut best = String::new();
        let mut piece = String::new();
        let mut i = 0usize;
        while i <= bytes.len() {
            if i < bytes.len() && bytes[i] != b'%' {
                let ch = text[i..].chars().next().unwrap_or(' ');
                piece.push(ch);
                i += ch.len_utf8();
                continue;
            }
            if piece.len() > best.len() {
                best = std::mem::take(&mut piece);
            } else {
                piece.clear();
            }
            if i < bytes.len() {
                i += 1;
                while i < bytes.len() && !bytes[i].is_ascii_alphabetic() && bytes[i] != b'%' {
                    i += 1;
                }
            }
            i += 1;
        }
        if best.len() >= 4 {
            out.push(RefusalPattern { literal: best, name });
        }
    }
    out
}

pub(crate) fn load_npc_generators(
    run: &Path,
    english: &EnglishTable,
    cities: &[City],
) -> (Vec<Shop>, Vec<Spot>, Vec<String>) {
    let raw = fs::read(run.join("NPCGener.txt")).unwrap_or_default();
    let entries = parse_npc_gener_bytes(&raw, false);
    let npc_dir = run.join("npc");
    let mut cache: HashMap<String, Option<Mob>> = HashMap::new();
    let mut shops = Vec::new();
    let mut spots = Vec::new();
    let mut huntable = Vec::new();

    for g in &entries {
        let x = g.segment_list_x[0];
        let y = g.segment_list_y[0];
        if x <= 0 || y <= 0 || x >= MAX_GRIDX as i32 || y >= MAX_GRIDY as i32 {
            continue;
        }
        let key = latin1_cstr(&g.leader_name);
        if key.is_empty() || key.contains('/') || key.contains('\\') || key.contains("..") {
            continue;
        }
        let mob = cache.entry(key.clone()).or_insert_with(|| {
            let bytes = fs::read(npc_dir.join(&key)).ok()?;
            read_mob_bytes(&bytes, key.as_bytes(), Some(english))
        });
        let Some(m) = mob.as_ref() else {
            continue;
        };
        if m.mob_name[0] == 0 {
            continue;
        }
        if m.merchant == 1 {
            let mut items = Vec::new();
            for (k, slot) in m.carry.iter().enumerate().take(MAX_CARRY) {
                if slot.index > 0 && (slot.index as usize) < MAX_ITEMLIST {
                    items.push((k, slot.index));
                }
            }
            if !items.is_empty() {
                shops.push(Shop {
                    x,
                    y,
                    name: clean_mob_name(&m.mob_name),
                    city: city_at_slice(cities, x, y),
                    items,
                });
            }
            continue;
        }
        let is_monster = m.merchant == 0
            && matches!(m.clan, 1 | 2 | 4 | 5)
            && m.current_score.hp > 0
            && m.current_score.level > 0
            && (m.current_score.merchant & 0xF) == 0;
        if !is_monster {
            continue;
        }
        let name = clean_mob_name(&m.mob_name);
        spots.push(Spot {
            x,
            y,
            level: i32::from(m.current_score.level),
            mob: name.clone(),
        });
        if !huntable.contains(&name) {
            huntable.push(name);
        }
    }
    huntable.sort();
    (shops, spots, huntable)
}

pub(crate) fn select_canonical_items(item_list: &ItemList, shops: &[Shop]) -> (i16, i16, i16, i16) {
    let mut sold = vec![false; MAX_ITEMLIST];
    for s in shops {
        if s.city.is_some() {
            for &(_, idx) in &s.items {
                if idx > 0 && (idx as usize) < MAX_ITEMLIST {
                    sold[idx as usize] = true;
                }
            }
        }
    }

    let mut potion = 0i16;
    let mut return_scroll = 0i16;
    let mut plain_weapon = 0i16;
    let mut junk = 0i16;
    let mut best_potion = i32::MAX;
    let mut best_junk = i32::MAX;

    for (idx, &is_sold) in sold.iter().enumerate().take(MAX_ITEMLIST).skip(1) {
        let Some(it) = item_list.get(idx as i32) else {
            continue;
        };
        let mut vol = 0i16;
        let mut stack = false;
        for e in &it.effects {
            if e.effect == i16::from(EF_VOLATILE) {
                vol = e.value;
            }
            if e.effect == i16::from(EF_AMOUNT) {
                stack = true;
            }
        }
        if vol == 11 && return_scroll == 0 {
            return_scroll = idx as i16;
        }
        if !is_sold || it.price <= 0 {
            continue;
        }
        if vol == 1 && it.price < best_potion {
            best_potion = it.price;
            potion = idx as i16;
        }
        let armor = matches!(it.pos, 2 | 4 | 8 | 16 | 32);
        if vol == 0 && !stack && armor && it.req_lvl <= 1 && it.price >= 4 && it.price < best_junk {
            best_junk = it.price;
            junk = idx as i16;
        }
    }

    for idx in 1..MAX_ITEMLIST {
        let Some(d) = item_list.get(idx as i32) else {
            continue;
        };
        if d.name[0] == 0 || d.pos != 64 || d.req_lvl > 100 {
            continue;
        }
        let probe = Item::new(idx as i16, Default::default());
        if get_item_ability(&probe, EF_ITEMLEVEL, item_list) != 0
            || get_static_item_ability(&probe, EF_NOSANC, item_list) != 0
            || get_item_ability(&probe, EF_MOBTYPE, item_list) != 0
        {
            continue;
        }
        plain_weapon = idx as i16;
        break;
    }

    (potion, return_scroll, plain_weapon, junk)
}
