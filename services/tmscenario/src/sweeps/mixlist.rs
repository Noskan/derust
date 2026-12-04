//! Binary `Mixlist.bin` parser, representative equipment pool builder, and recipe slot shaping.

use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use dbsrv_core::protocol::account_codec::decode_item;
use dbsrv_core::protocol::types::Item;
use tmsrv_core::items::ability::{get_item_ability, get_static_item_ability};
use tmsrv_core::items::sanc::get_item_sanc;
use tmsrv_core::tables::MAX_ITEMLIST;
use tmsrv_core::tables::effects::{EF_CLASS, EF_ITEMLEVEL, EF_ITEMTYPE, EF_MOBTYPE, EF_NOSANC};

use crate::harness::{ScenarioEnv, make_item};

pub const RECIPES: usize = 200;
pub const RECIPE_SIZE: usize = 2664;
pub const GRIDS: usize = 200;
pub const GRID_SIZE: usize = 64;

#[derive(Clone, Copy, Default)]
pub struct Need {
    pub access: i32,
    pub index: i32,
}

#[derive(Clone)]
pub struct Recipe {
    pub idx: i32,
    pub head: u32,
    pub x: i32,
    pub y: i32,
    pub result: i16,
    pub msg: u16,
    pub needs: [Need; 8],
}

#[derive(Clone, Default)]
pub struct Grid {
    pub volume: u32,
    pub item: Item,
    pub alt: Vec<i32>,
}

#[derive(Clone)]
pub struct Slot {
    pub options: Vec<Item>,
    pub generic: Item,
    pub any: bool,
    pub dim: usize,
}

fn rd_i16(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}
fn rd_u16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn rd_i32(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn rd_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn resolve_mixlist_path(env: &ScenarioEnv) -> Option<PathBuf> {
    if let Some(p) = &env.mixlist_path
        && p.is_file()
    {
        return Some(p.clone());
    }
    let sibling = env.tree.join("../client-mixlist/Mixlist.bin");
    if sibling.is_file() {
        return Some(sibling);
    }
    let fallback = PathBuf::from("build/linux/client-mixlist/Mixlist.bin");
    if fallback.is_file() {
        return Some(fallback);
    }
    None
}

pub fn read_mixlist(env: &ScenarioEnv) -> Result<(Vec<Recipe>, Vec<Grid>), String> {
    let path = resolve_mixlist_path(env).ok_or_else(|| {
        "Mixlist.bin não encontrado (passe --mixlist ou gere com tools/global_client_data.py mixlist)".to_owned()
    })?;
    let b = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let want = RECIPES * RECIPE_SIZE + GRIDS * GRID_SIZE;
    if b.len() != want {
        return Err(format!("{}: {} bytes, esperava {want}", path.display(), b.len()));
    }

    let mut grids = vec![Grid::default(); GRIDS];
    for (i, g) in grids.iter_mut().enumerate() {
        let o = RECIPES * RECIPE_SIZE + i * GRID_SIZE;
        g.volume = rd_u32(&b, o + 8);
        g.item = decode_item(&b[o + 12..o + 20]);
        for k in 0..6 {
            let a = rd_u32(&b, o + 24 + 4 * k) as usize;
            if a > 0 && a < MAX_ITEMLIST && !g.alt.contains(&(a as i32)) {
                g.alt.push(a as i32);
            }
        }
    }

    let mut recipes = Vec::new();
    for i in 0..RECIPES {
        let o = i * RECIPE_SIZE;
        if b[o + 4..o + RECIPE_SIZE].iter().all(|&x| x == 0) {
            continue;
        }
        let mut needs = [Need::default(); 8];
        for (k, n) in needs.iter_mut().enumerate() {
            n.access = rd_i32(&b, o + 36 + 8 * k);
            n.index = rd_i32(&b, o + 40 + 8 * k);
        }
        recipes.push(Recipe {
            idx: rd_i32(&b, o),
            head: rd_u32(&b, o + 4),
            x: rd_i32(&b, o + 8),
            y: rd_i32(&b, o + 12),
            result: rd_i16(&b, o + 16),
            msg: rd_u16(&b, o + 34),
            needs,
        });
    }
    Ok((recipes, grids))
}

pub fn build_pool(env: &ScenarioEnv) -> Vec<i32> {
    let mut seen = BTreeSet::new();
    let mut pool = Vec::new();
    for i in 1..MAX_ITEMLIST {
        let Some(d) = env.world.item_list.get(i as i32) else {
            continue;
        };
        if d.name[0] == 0 || d.pos <= 1 || d.pos >= 16384 {
            continue;
        }
        let it = Item {
            index: i as i16,
            ..Item::empty()
        };
        if get_static_item_ability(&it, EF_NOSANC, &env.world.item_list) != 0 {
            continue;
        }
        let key = (
            d.pos,
            get_item_ability(&it, EF_MOBTYPE, &env.world.item_list),
            get_item_ability(&it, EF_ITEMTYPE, &env.world.item_list),
            get_item_ability(&it, EF_ITEMLEVEL, &env.world.item_list),
            d.grade,
            d.unique,
            get_item_ability(&it, EF_CLASS, &env.world.item_list),
        );
        if seen.insert(key) {
            pool.push(i as i32);
        }
    }
    pool
}

pub fn submenu(r: &Recipe) -> u32 {
    r.needs.iter().find(|n| n.access == 2).map_or(0, |n| n.index as u32)
}

pub fn shape(env: &ScenarioEnv, grids: &[Grid], r: &Recipe) -> (Vec<Slot>, String) {
    let mut slots = Vec::new();
    let mut desc = String::new();
    for (k, n) in r.needs.iter().enumerate() {
        if (n.access == 0 && n.index == 0) || n.access == 2 {
            continue;
        }
        let mut s = Slot {
            options: Vec::new(),
            generic: Item::empty(),
            any: false,
            dim: k,
        };
        let mut volume = 1usize;
        if n.access == 0 {
            s.options.push(make_item(n.index as i16, 0, 0, 0, 0, 0, 0));
            if !desc.is_empty() {
                desc.push_str(" + ");
            }
            desc.push_str(&env.item_name(n.index));
        } else if n.index > 0 && (n.index as usize) < GRIDS {
            let g = &grids[n.index as usize];
            volume = g.volume.max(1) as usize;
            let idxs: Vec<i32> = if g.item.index > 0 {
                vec![i32::from(g.item.index)]
            } else {
                g.alt.clone()
            };
            for &idx in &idxs {
                let mut it = g.item;
                it.index = idx as i16;
                s.options.push(it);
            }
            let sanc = get_item_sanc(&g.item);
            let mut what = if idxs.is_empty() {
                "equipamento".to_owned()
            } else {
                format!("{}{}", env.item_name(idxs[0]), if idxs.len() > 1 { "/..." } else { "" })
            };
            if sanc != 0 {
                what.push_str(&format!(" +{sanc}"));
            }
            if volume > 1 {
                what = format!("{volume}x {what}");
            }
            if !desc.is_empty() {
                desc.push_str(" + ");
            }
            desc.push_str(&what);
            if idxs.is_empty() {
                s.any = true;
                s.generic = g.item;
            }
        }
        for _ in 0..volume {
            slots.push(s.clone());
        }
    }
    (slots, desc)
}

pub const fn handler_name(msg: u16) -> &'static str {
    match msg & 0xFF {
        166 => "CombineItem",
        181 => "Ailyn",
        186 => "Agatha",
        192 => "Tiny",
        195 => "Lindy",
        196 => "Shany",
        210 => "Odin",
        211 => "Ehre",
        212 => "Extracao",
        225 => "Alquimia",
        226 => "Odin2",
        _ => "sem handler",
    }
}
