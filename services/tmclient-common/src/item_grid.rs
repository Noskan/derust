//! Inventory carry bags, cargo vault `14x9` grid placement, and trade simulator (`BaseItem.cpp`).
//!
//! Replaces the C++ `CargoGrid[ty][9 * yy + tx + xx]` 2D row-overflow undefined behavior
//! with a flat, bounds-checked `[u8; 14 * 9]` array while preserving 100% identical
//! placement and trade-sorting semantics.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::item_grid::can_carry;
//! use tmclient_common::types::{Item, MAX_CARRY};
//!
//! let mut carry = [Item::empty(); MAX_CARRY];
//! assert_eq!(can_carry(&carry, 10), 1);
//! assert_eq!(can_carry(&carry, 35), 0);
//! carry[60].index = 3467; // Wanderer's Bag 1
//! assert_eq!(can_carry(&carry, 35), 1);
//! ```

use crate::effects::EF_GRID;
use crate::item_ability::{get_item_ability, get_item_ability_src};
use crate::item_sanc::clear_item;
use crate::item_soa::ItemTableSoA;
use crate::raw_view::RawItemListView;
use crate::tables::ITEM_GRID;
use crate::types::{Item, ItemListEntry, MAX_CARGO, MAX_CARRY, MAX_TRADE, MAX_VISIBLE_CARRY};

/// Checks whether carry slot `pos` (`0..64`) is unlocked by Wanderer's Bags (`3467`) (`BASE_CanCarry`).
#[inline]
pub fn can_carry(carry: &[Item; MAX_CARRY], pos: i32) -> i32 {
    if pos < 30 {
        return 1;
    }
    if pos / 15 == 2 && carry[60].index != 3467 {
        return 0;
    }
    if pos / 15 != 3 || carry[61].index == 3467 {
        return 1;
    }
    0
}

/// Sorts up to `15` trade items in descending order of ability `ty` (`BASE_SortTradeItem`).
pub fn sort_trade_items_with<F>(items_trade: &mut [Item; MAX_TRADE], mut eval_ability: F)
where
    F: FnMut(&Item, i8) -> i32,
{
    let mut buffer = [0i32; MAX_TRADE];
    for i in 0..MAX_TRADE {
        if items_trade[i].index != 0 {
            buffer[i] = eval_ability(&items_trade[i], 0);
        } else {
            buffer[i] = -1;
        }
    }

    let mut temp = [Item::empty(); MAX_TRADE];
    for out_slot in &mut temp {
        let mut max_idx = 0usize;
        let mut max_val = -1i32;
        for (j, &val) in buffer.iter().enumerate() {
            if val > max_val {
                max_idx = j;
                max_val = val;
            }
        }
        if max_val == -1 {
            break;
        }
        buffer[max_idx] = -1;
        *out_slot = items_trade[max_idx];
    }

    *items_trade = temp;
}

/// AoS `BASE_SortTradeItem`.
pub fn sort_trade_items(items: &[ItemListEntry], trade: &mut [Item; MAX_TRADE], ty: i32) {
    let ty_i8 = ty as i8;
    sort_trade_items_with(trade, |it, _| get_item_ability(items, it, ty_i8));
}

/// SoA `BASE_SortTradeItem`.
pub fn sort_trade_items_soa(soa: &ItemTableSoA, trade: &mut [Item; MAX_TRADE], ty: i32) {
    let ty_i8 = ty as i8;
    sort_trade_items_with(trade, |it, _| soa.get_item_ability(it, ty_i8));
}

fn can_trade_inner<F>(
    dest: &mut [Item; MAX_CARRY],
    carry: &[Item; MAX_CARRY],
    my_trade: &[i8; MAX_TRADE],
    opponent_trade: &[Item; MAX_TRADE],
    mut eval_grid: F,
) -> i32
where
    F: FnMut(&Item) -> i32,
{
    let mut opp_temp = *opponent_trade;
    *dest = *carry;

    for &slot in my_trade {
        let pos = (slot as u8) as usize;
        if pos < MAX_CARRY {
            clear_item(&mut dest[pos]);
        }
    }

    sort_trade_items_with(&mut opp_temp, |it, _| eval_grid(it));

    for opp_item in &opp_temp {
        if opp_item.index == 0 {
            continue;
        }
        let mut placed = false;
        for j in 0..MAX_VISIBLE_CARRY {
            if dest[j].index == 0 && can_carry(dest, j as i32) != 0 {
                dest[j] = *opp_item;
                placed = true;
                break;
            }
        }
        if !placed {
            return 0;
        }
    }

    1
}

/// AoS `BASE_CanTrade`.
pub fn can_trade(
    items: &[ItemListEntry],
    dest: &mut [Item; MAX_CARRY],
    carry: &[Item; MAX_CARRY],
    my_trade: &[i8; MAX_TRADE],
    opponent_trade: &[Item; MAX_TRADE],
) -> i32 {
    can_trade_inner(dest, carry, my_trade, opponent_trade, |it| {
        get_item_ability(items, it, EF_GRID)
    })
}

/// SoA `BASE_CanTrade`.
pub fn can_trade_soa(
    soa: &ItemTableSoA,
    dest: &mut [Item; MAX_CARRY],
    carry: &[Item; MAX_CARRY],
    my_trade: &[i8; MAX_TRADE],
    opponent_trade: &[Item; MAX_TRADE],
) -> i32 {
    can_trade_inner(dest, carry, my_trade, opponent_trade, |it| soa.get_item_grid(it))
}

fn can_cargo_inner<F>(item: &Item, cargo: &[Item; MAX_CARGO], dest_x: i32, dest_y: i32, mut eval_grid: F) -> i32
where
    F: FnMut(&Item) -> i32,
{
    let grid = eval_grid(item);
    let sour_idx = if (0..8).contains(&grid) { grid as usize } else { 0 };
    let sour_grid = ITEM_GRID[sour_idx];

    // Flat 1D 14x9 cargo occupancy map — eliminates C++ 2D row-bound UB!
    let mut cargo_grid = [0u8; 14 * 9];

    for (i, slot) in cargo.iter().enumerate() {
        if slot.index != 0 {
            let cgrid = eval_grid(slot);
            let c_idx = if (0..8).contains(&cgrid) { cgrid as usize } else { 0 };
            let temp_grid = ITEM_GRID[c_idx];
            let tx = (i % 9) as i32;
            let ty = (i / 9) as i32;

            for (yy, row) in temp_grid.iter().enumerate() {
                for (xx, &cell) in row.iter().enumerate() {
                    let gy = ty + yy as i32;
                    let gx = tx + xx as i32;
                    if cell == 1 && (0..14).contains(&gy) && (0..9).contains(&gx) {
                        cargo_grid[(gy as usize) * 9 + (gx as usize)] = 1;
                    }
                }
            }
        }
    }

    for (j, row) in sour_grid.iter().enumerate() {
        for (k, &cell) in row.iter().enumerate() {
            if cell == 1 {
                let gy = dest_y + j as i32;
                let gx = dest_x + k as i32;
                if !(0..14).contains(&gy) || !(0..9).contains(&gx) {
                    return 0;
                }
                if cargo_grid[(gy as usize) * 9 + (gx as usize)] == 1 {
                    return 0;
                }
            }
        }
    }

    1
}

/// AoS `BASE_CanCargo`.
pub fn can_cargo(items: &[ItemListEntry], item: &Item, cargo: &[Item; MAX_CARGO], dest_x: i32, dest_y: i32) -> i32 {
    can_cargo_inner(item, cargo, dest_x, dest_y, |it| get_item_ability(items, it, EF_GRID))
}

/// SoA `BASE_CanCargo`.
pub fn can_cargo_soa(soa: &ItemTableSoA, item: &Item, cargo: &[Item; MAX_CARGO], dest_x: i32, dest_y: i32) -> i32 {
    can_cargo_inner(item, cargo, dest_x, dest_y, |it| soa.get_item_grid(it))
}

/// Zero-copy `BASE_CanTrade` over [`RawItemListView`].
pub fn can_trade_raw(
    view: &RawItemListView<'_>,
    dest: &mut [Item; MAX_CARRY],
    carry: &[Item; MAX_CARRY],
    my_trade: &[i8; MAX_TRADE],
    opponent_trade: &[Item; MAX_TRADE],
) -> i32 {
    can_trade_inner(dest, carry, my_trade, opponent_trade, |it| {
        get_item_ability_src(view, it, EF_GRID)
    })
}

/// Zero-copy `BASE_CanCargo` over [`RawItemListView`].
pub fn can_cargo_raw(
    view: &RawItemListView<'_>,
    item: &Item,
    cargo: &[Item; MAX_CARGO],
    dest_x: i32,
    dest_y: i32,
) -> i32 {
    can_cargo_inner(item, cargo, dest_x, dest_y, |it| {
        get_item_ability_src(view, it, EF_GRID)
    })
}
