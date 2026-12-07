//! Stackable item amount queries, consumption, and carry auto-stacking (`BaseItem.cpp`).

use dbsrv_core::protocol::types::Item;

use crate::tables::MAX_CARRY;
use crate::tables::effects::{EF_AMOUNT, EF_UNIQUE};

use super::inventory::next_carry;
use super::{change_or_add_effect_value, clear_item, remove_effect};

/// Reads stacked count from `EF_AMOUNT` (`0` if absent) (`BaseItem.cpp:1033`).
#[must_use]
#[inline]
pub fn get_item_amount(item: &Item) -> i32 {
    for ef in &item.effects {
        if ef.effect == EF_AMOUNT {
            return i32::from(ef.value);
        }
    }
    0
}

/// Updates stacked count in `EF_AMOUNT`, stripping `EF_UNIQUE` from powders/amagos (`BaseItem.cpp:1051`).
pub fn set_item_amount(item: &mut Item, amount: i32) {
    if matches!(item.index, 412 | 413 | 419 | 420 | 2390..=2418) {
        remove_effect(item, EF_UNIQUE);
    }
    change_or_add_effect_value(item, EF_AMOUNT, amount as u8);
}

/// Returns `true` for quest drop items that auto-stack in carry (`BaseItem.cpp:1065`).
#[must_use]
#[inline]
pub const fn is_quest_stack_item(index: i16) -> bool {
    matches!(index, 4038..=4042 | 4117..=4122 | 4127)
}

/// Returns `true` for all stackable items (powders, amagos, quest items) (`BaseItem.cpp:1080`).
#[must_use]
#[inline]
pub const fn is_stackable_item(index: i16) -> bool {
    matches!(index, 412 | 413 | 419 | 420 | 2390..=2419) || is_quest_stack_item(index)
}

/// Consumes `count` units from a stackable slot, clearing it when exhausted (`BaseItem.cpp:1092`).
pub fn consume_item_amount(item: &mut Item, mut count: i32) {
    if item.index <= 0 {
        return;
    }
    if count <= 0 {
        count = 1;
    }
    let amount = get_item_amount(item);
    if amount > count {
        set_item_amount(item, amount - count);
    } else {
        clear_item(item);
    }
}

/// Stacks `item` into usable `carry` slots (`<= 120` per slot) and records modified slot indices.
///
/// Returns `None` if total free capacity cannot fit `item`'s quantity (`BaseItem.cpp:1108`).
pub fn stack_item_in_carry(
    carry: &mut [Item; MAX_CARRY],
    item: &Item,
    modified_slots: &mut Vec<usize>,
) -> Option<usize> {
    if item.index <= 0 {
        return None;
    }
    let add_amount = get_item_amount(item).max(1);
    let mut capacity = 0i32;
    let usable_end = MAX_CARRY - 4;

    let mut pos = 0usize;
    while pos < usable_end {
        if carry[pos].index == item.index {
            let cur = get_item_amount(&carry[pos]).max(1);
            if cur < 120 {
                capacity += 120 - cur;
            }
        } else if carry[pos].index == 0 {
            capacity += 120;
        }
        pos = next_carry(carry, pos);
    }
    if capacity < add_amount {
        return None;
    }

    let mut remaining = add_amount;
    let mut modified = 0usize;

    let mut pos = 0usize;
    while pos < usable_end && remaining > 0 {
        if carry[pos].index == item.index {
            let cur = get_item_amount(&carry[pos]).max(1);
            if cur < 120 {
                let take = remaining.min(120 - cur);
                remove_effect(&mut carry[pos], EF_UNIQUE);
                set_item_amount(&mut carry[pos], cur + take);
                modified_slots.push(pos);
                modified += 1;
                remaining -= take;
            }
        }
        pos = next_carry(carry, pos);
    }

    let mut pos = 0usize;
    while pos < usable_end && remaining > 0 {
        if carry[pos].index == 0 {
            let take = remaining.min(120);
            let mut slot_item = *item;
            if take > 1 || get_item_amount(&slot_item) > 0 {
                remove_effect(&mut slot_item, EF_UNIQUE);
                set_item_amount(&mut slot_item, take);
            }
            carry[pos] = slot_item;
            modified_slots.push(pos);
            modified += 1;
            remaining -= take;
        }
        pos = next_carry(carry, pos);
    }
    Some(modified)
}
