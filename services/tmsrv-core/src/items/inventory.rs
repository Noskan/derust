//! Inventory, storage cargo, trade validation, and gate heightmap masks (`BaseItem.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::tables::effects::EF_GRID;
use crate::tables::ground_mask::GROUND_MASK;
use crate::tables::item_list::ItemList;
use crate::tables::item_tables::ITEM_GRID;
use crate::tables::{CARGOGRIDX, CARGOGRIDY, CARRYGRIDX, CARRYGRIDY, MAX_CARGO, MAX_CARRY, MAX_GROUNDMASK, MAX_TRADE};
use crate::world::terrain::HeightMap;

use super::ability::get_item_ability;
use super::clear_item;

#[inline]
fn item_grid_index(item: &Item, list: &ItemList) -> usize {
    let grid = get_item_ability(item, EF_GRID, list);
    if (0..8).contains(&grid) { grid as usize } else { 0 }
}

/// Checks whether `item` fits at `(dest_x, dest_y)` inside `carry` (`BaseItem.cpp::BASE_CanCarry`).
///
/// Returns `Ok(())` on success, `Err(-1)` if out of grid bounds, or `Err(slot_1based)` on collision.
pub fn can_carry(item: &Item, carry: &[Item; MAX_CARRY], dest_x: i32, dest_y: i32, list: &ItemList) -> Result<(), i32> {
    let sour_grid = ITEM_GRID[item_grid_index(item, list)];
    let mut carry_grid = [0u8; MAX_CARRY];

    for (i, slot) in carry.iter().enumerate() {
        if slot.index == 0 {
            continue;
        }
        let temp_grid = ITEM_GRID[item_grid_index(slot, list)];
        let tx = (i % CARRYGRIDX) as i32;
        let ty = (i / CARRYGRIDX) as i32;
        for (yy, row) in temp_grid.iter().enumerate() {
            for (xx, &cell) in row.iter().enumerate() {
                if cell == 0 {
                    continue;
                }
                let cy = ty + yy as i32;
                let cx = tx + xx as i32;
                if cy >= 0 && cx >= 0 && (cy as usize) < CARRYGRIDY && (cx as usize) < CARRYGRIDX {
                    carry_grid[(cy as usize) * CARRYGRIDX + (cx as usize)] = (i + 1) as u8;
                }
            }
        }
    }

    for (yy, row) in sour_grid.iter().enumerate() {
        for (xx, &cell) in row.iter().enumerate() {
            if cell == 0 {
                continue;
            }
            let cy = dest_y + yy as i32;
            let cx = dest_x + xx as i32;
            if cy < 0 || cx < 0 || (cy as usize) >= CARRYGRIDY || (cx as usize) >= CARRYGRIDX {
                return Err(-1);
            }
            let occ = carry_grid[(cy as usize) * CARRYGRIDX + (cx as usize)];
            if occ != 0 {
                return Err(i32::from(occ));
            }
        }
    }
    Ok(())
}

/// Checks whether `item` fits at `(dest_x, dest_y)` inside `cargo` (`BaseItem.cpp::BASE_CanCargo`).
#[must_use]
pub fn can_cargo(item: &Item, cargo: &[Item; MAX_CARGO], dest_x: i32, dest_y: i32, list: &ItemList) -> bool {
    let sour_grid = ITEM_GRID[item_grid_index(item, list)];
    let mut cargo_grid = [[0u8; CARGOGRIDX]; CARGOGRIDY];

    for (i, slot) in cargo.iter().enumerate() {
        if slot.index == 0 {
            continue;
        }
        let temp_grid = ITEM_GRID[item_grid_index(slot, list)];
        let tx = (i % CARGOGRIDX) as i32;
        let ty = (i / CARGOGRIDX) as i32;
        for (yy, row) in temp_grid.iter().enumerate() {
            for (xx, &cell) in row.iter().enumerate() {
                if cell == 1 {
                    let cy = ty + yy as i32;
                    let cx = tx + xx as i32;
                    if cy >= 0 && cx >= 0 && (cy as usize) < CARGOGRIDY && (cx as usize) < CARGOGRIDX {
                        cargo_grid[cy as usize][cx as usize] = 1;
                    }
                }
            }
        }
    }

    for (j, row) in sour_grid.iter().enumerate() {
        for (k, &cell) in row.iter().enumerate() {
            if cell != 1 {
                continue;
            }
            let cy = dest_y + j as i32;
            let cx = dest_x + k as i32;
            if cy < 0 || cx < 0 || (cy as usize) >= CARGOGRIDY || (cx as usize) >= CARGOGRIDX {
                return false;
            }
            if cargo_grid[cy as usize][cx as usize] == 1 {
                return false;
            }
        }
    }
    true
}

/// Returns `true` if `pos` is unlocked considering bag items at `carry[60]` and `carry[61]` (`BaseItem.cpp:1568`).
#[must_use]
#[inline]
pub fn can_carry_slot(carry: &[Item; MAX_CARRY], pos: usize) -> bool {
    if pos < 30 {
        return true;
    }
    if pos / 15 == 2 && carry[60].index != 3467 {
        return false;
    }
    pos / 15 != 3 || carry[61].index == 3467
}

/// Returns `true` if `pos` (`0..60`) is a visible and unlocked inventory slot (`BaseItem.cpp:1584`).
#[must_use]
#[inline]
pub fn carry_usable(carry: &[Item; MAX_CARRY], pos: i32) -> bool {
    pos >= 0 && (pos as usize) < MAX_CARRY - 4 && can_carry_slot(carry, pos as usize)
}

/// Advances to the next unlocked inventory slot after `pos` (`BaseItem.cpp:1591`).
#[must_use]
pub fn next_carry(carry: &[Item; MAX_CARRY], mut pos: usize) -> usize {
    loop {
        pos += 1;
        if pos >= MAX_CARRY - 4 || can_carry_slot(carry, pos) {
            break;
        }
    }
    pos
}

/// Sorts non-empty trade items in descending order of `eff_type` (`BaseItem.cpp:1516`).
pub fn sort_trade_item(items: &mut [Item; MAX_TRADE], eff_type: u8, list: &ItemList) {
    let mut scores = [-1i32; MAX_TRADE];
    for (i, it) in items.iter().enumerate() {
        if it.index != 0 {
            scores[i] = get_item_ability(it, eff_type, list);
        }
    }
    let mut temp = [Item::empty(); MAX_TRADE];
    for dst in &mut temp {
        let mut max_idx = 0usize;
        let mut max_val = -1i32;
        for (j, &sc) in scores.iter().enumerate() {
            if sc > max_val {
                max_idx = j;
                max_val = sc;
            }
        }
        if max_val == -1 {
            break;
        }
        scores[max_idx] = -1;
        *dst = items[max_idx];
    }
    *items = temp;
}

/// Validates whether a player trade fits after freeing `my_trade` slots and placing `opponent_trade` (`BaseItem.cpp:1600`).
pub fn can_trade(
    dest: &mut [Item; MAX_CARRY],
    carry: &[Item; MAX_CARRY],
    my_trade: &[u8; MAX_TRADE],
    opponent_trade: &[Item; MAX_TRADE],
    list: &ItemList,
) -> bool {
    let mut opp_temp = *opponent_trade;
    *dest = *carry;
    for &raw_pos in my_trade {
        let pos = usize::from(raw_pos);
        if pos < MAX_CARRY {
            clear_item(&mut dest[pos]);
        }
    }
    sort_trade_item(&mut opp_temp, EF_GRID, list);

    for opp in &opp_temp {
        if opp.index == 0 {
            continue;
        }
        let mut placed = false;
        for slot in 0..(MAX_CARRY - 4) {
            if dest[slot].index == 0 && can_carry_slot(dest, slot) {
                dest[slot] = *opp;
                placed = true;
                break;
            }
        }
        if !placed {
            return false;
        }
    }
    true
}

/// Safely applies gate/door delta mask to `hm`, returning the last written cell value (`BaseItem.cpp:1644`).
pub fn update_item(
    mask_idx: i32,
    current_state: i32,
    next_state: i32,
    xx: i32,
    yy: i32,
    hm: &mut HeightMap,
    rotate: usize,
) -> Option<i32> {
    if mask_idx < 0 || (mask_idx as usize) >= MAX_GROUNDMASK || rotate >= 4 {
        return None;
    }
    let mut delta = 0i32;
    if current_state == 1 && (next_state == 2 || next_state == 3) {
        delta = 1;
    }
    if next_state == 1 && (current_state == 2 || current_state == 3) {
        delta = -1;
    }
    if delta == 0 {
        return None;
    }

    let mut out_height = 0i32;
    let w = hm.width;
    let h = hm.height;
    let ox = hm.pos_x;
    let oy = hm.pos_y;
    let cells = hm.cells_mut();

    for (y, mask_row) in GROUND_MASK[mask_idx as usize][rotate].iter().enumerate() {
        for (x, &cell_val) in mask_row.iter().enumerate() {
            let mut val = cell_val;
            if val == 0 {
                continue;
            }
            let xp = xx + (x as i32) - 2;
            let yp = yy + (y as i32) - 2;
            let lx = xp - ox;
            let ly = yp - oy;
            if lx < 1 || ly < 1 || lx > w - 2 || ly > h - 2 {
                break;
            }
            val *= delta;
            let idx = (ly as usize) * (w as usize) + (lx as usize);
            let clamped = (val + i32::from(cells[idx])).clamp(0, 255);
            out_height = clamped;
            cells[idx] = clamped as i8;
        }
    }
    Some(out_height)
}

/// Safely writes constant `height` into gate/door mask footprint (`BaseItem.cpp:1695`).
pub fn update_item2(mask_idx: i32, xx: i32, yy: i32, hm: &mut HeightMap, rotate: usize, height: i8) -> bool {
    if mask_idx < 0 || (mask_idx as usize) >= MAX_GROUNDMASK || rotate >= 4 {
        return false;
    }
    let w = hm.width;
    let h = hm.height;
    let ox = hm.pos_x;
    let oy = hm.pos_y;
    let cells = hm.cells_mut();

    for (y, mask_row) in GROUND_MASK[mask_idx as usize][rotate].iter().enumerate() {
        for (x, &cell_val) in mask_row.iter().enumerate() {
            let xp = xx + (x as i32) - 2;
            let yp = yy + (y as i32) - 2;
            let lx = xp - ox;
            let ly = yp - oy;
            if lx < 1 || ly < 1 || lx > w - 2 || ly > h - 2 {
                break;
            }
            if cell_val != 0 {
                cells[(ly as usize) * (w as usize) + (lx as usize)] = height;
            }
        }
    }
    true
}
