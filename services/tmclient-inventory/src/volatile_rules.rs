//! Drag-over volatile highlights, right-click eligibility, quickslot/split checks, and `CombineItem4` rules.

use tmclient_common::combat::is_skill;
use tmclient_common::effects::{EF_POS, EF_REFLEVEL, EF_TRANS, EF_VOLATILE, EF_WTYPE};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_equip::can_equip;
use tmclient_common::item_sanc::{get_item_amount, get_item_sanc, is_quest_stack_item};
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST, Mob};

use crate::grid_bits::{GridItemType, GridKind, InventoryGrid, check_pos, check_type};

/// Drag-over highlight color: valid equip/shop/ref-dust drop (`0x330000FF`).
pub const ENABLE_COLOR_BLUE: u32 = 0x3300_00FF;
/// Drag-over highlight color: valid volatile dust/gem drop (`0x3300FF00`).
pub const ENABLE_COLOR_GREEN: u32 = 0x3300_FF00;
/// Drag-over highlight color: rejected drop (`0x33FF0000`).
pub const ENABLE_COLOR_RED: u32 = 0x33FF_0000;

/// Evaluates `SGridControl::CanChangeItem` (`only_check == true` pure rule).
#[must_use]
pub fn can_change_item_check(
    target_grid: &InventoryGrid,
    dragged_item: &Item,
    dragged_src_type: i16,
    dragged_src_pos: i16,
    mob: &Mob,
    original_face: i32,
    items: &[ItemListEntry],
) -> bool {
    if is_skill(i32::from(dragged_item.index)) == 1 {
        return false;
    }
    let has_soul = (mob.learned_skill[0] & 0x4000_0000) != 0;
    let s_type = check_type(target_grid.item_type, target_grid.grid_kind);
    let s_pos = i32::from(check_pos(target_grid.item_type));

    if s_type == 0 {
        let n_item_type = get_item_ability(items, dragged_item, EF_POS);
        if target_grid.control_id == 65556 {
            if n_item_type == 128 {
                return can_equip(
                    items,
                    dragged_item,
                    &mob.current_score,
                    s_pos,
                    i32::from(mob.equip[0].index),
                    &mob.equip,
                    original_face,
                    has_soul,
                ) != 0;
            }
            if n_item_type == 64 || n_item_type == 192 {
                if mob.equip[6].index <= 0 {
                    return false;
                }
                if dragged_src_type == 0 && dragged_src_pos == 6 {
                    return false;
                }
            }
        }
        can_equip(
            items,
            dragged_item,
            &mob.current_score,
            s_pos,
            i32::from(mob.equip[0].index),
            &mob.equip,
            original_face,
            has_soul,
        ) != 0
    } else if s_type == 2 {
        // `BASE_CanCargo` (`D6-09`): block `EF_NOTRADE` (`111`) and restricted quest/event items from Cargo.
        if get_item_ability(items, dragged_item, 111) != 0 {
            return false;
        }
        !matches!(
            dragged_item.index,
            446 | 508 | 509 | 522 | 526..=531 | 747 | 3993 | 3994
        )
    } else {
        true
    }
}

/// Evaluates `SGridControl::MouseOver` when an item is attached to the cursor (`TMC_CURSOR_PICKUP`).
///
/// Updates `target_grid.enable_color` and returns `2` (matching `SGrid_Tooltip.cpp:17-164`).
#[allow(clippy::too_many_arguments)]
pub fn evaluate_pickup_hover(
    target_grid: &mut InventoryGrid,
    cell_x: i32,
    cell_y: i32,
    dragged_item: &Item,
    dragged_cell_w: i32,
    dragged_cell_h: i32,
    dragged_src_type: i16,
    dragged_src_pos: i16,
    mob: &Mob,
    original_face: i32,
    items: &[ItemListEntry],
) -> i32 {
    if !(0..=16).contains(&dragged_cell_w) || !(0..=16).contains(&dragged_cell_h) {
        return 2;
    }

    if can_change_item_check(
        target_grid,
        dragged_item,
        dragged_src_type,
        dragged_src_pos,
        mob,
        original_face,
        items,
    ) || target_grid.grid_kind == GridKind::Shop
    {
        target_grid.enable_color = ENABLE_COLOR_BLUE;
    } else if target_grid.grid_kind == GridKind::SkillBelt {
        target_grid.enable_color = ENABLE_COLOR_RED;
    } else {
        let dst = target_grid.get_item(cell_x, cell_y).copied();
        let src_vol = get_item_ability(items, dragged_item, EF_VOLATILE);
        let (n_sanc, n_grade, n_unique, dst_vol) = if let Some(ref d) = dst {
            let idx = d.item.index as usize;
            let (g, u) = if idx < MAX_ITEMLIST && idx < items.len() {
                (i32::from(items[idx].grade), i32::from(items[idx].unique))
            } else {
                (0, 0)
            };
            (
                get_item_sanc(&d.item),
                g,
                u,
                get_item_ability(items, &d.item, EF_VOLATILE),
            )
        } else {
            (0, 0, 0, -1)
        };

        let n_check_type = check_type(target_grid.item_type, target_grid.grid_kind);
        let itype = target_grid.item_type;
        let is_armor5 = matches!(
            itype,
            GridItemType::Helm | GridItemType::Coat | GridItemType::Pants | GridItemType::Gloves | GridItemType::Boots
        );

        if ((4..=6).contains(&src_vol) || (90..95).contains(&src_vol) || matches!(src_vol, 9 | 15 | 16 | 179))
            && dst_vol == 0
            && n_check_type == 0
            && dst.is_some()
        {
            target_grid.enable_color = ENABLE_COLOR_GREEN;
        } else if (180..=183).contains(&src_vol) && dst_vol == 0 && n_check_type == 0 && dst.is_some() {
            let ok = (n_sanc > 9 && (is_armor5 || n_unique == 51))
                || ((5..=8).contains(&n_grade)
                    && (itype == GridItemType::Left || (itype == GridItemType::Right && n_unique == 51)));
            target_grid.enable_color = if ok { ENABLE_COLOR_GREEN } else { ENABLE_COLOR_RED };
        } else if let Some(d) = dst
            && src_vol == 186
            && dst_vol == 0
            && n_check_type == 0
        {
            let ok = is_armor5 || (itype == GridItemType::Right && get_item_ability(items, &d.item, EF_WTYPE) <= 0);
            target_grid.enable_color = if ok { ENABLE_COLOR_GREEN } else { ENABLE_COLOR_RED };
        } else if (235..=238).contains(&src_vol) && dst_vol == 0 && n_check_type == 0 && dst.is_some() {
            let is_armor4 = matches!(
                itype,
                GridItemType::Coat | GridItemType::Pants | GridItemType::Gloves | GridItemType::Boots
            );
            let ok = (n_sanc >= 11 && (is_armor4 || n_unique == 51))
                || ((5..=8).contains(&n_grade)
                    && (itype == GridItemType::Left || (itype == GridItemType::Right && n_unique == 51)));
            target_grid.enable_color = if ok { ENABLE_COLOR_GREEN } else { ENABLE_COLOR_RED };
        } else if src_vol == 241 && dst.is_some() {
            target_grid.enable_color = if dst_vol == 16 {
                ENABLE_COLOR_GREEN
            } else {
                ENABLE_COLOR_RED
            };
        } else if let Some(d) = dst
            && (239..=240).contains(&src_vol)
        {
            let ok = is_armor5 || (itype == GridItemType::Right && get_item_ability(items, &d.item, EF_WTYPE) <= 0);
            target_grid.enable_color = if ok { ENABLE_COLOR_GREEN } else { ENABLE_COLOR_RED };
        } else if let Some(d) = dst
            && src_vol == 190
            && target_grid.grid_kind == GridKind::Default
        {
            let item_pos = get_item_ability(items, &d.item, EF_POS);
            let mut col = ENABLE_COLOR_RED;
            if matches!(item_pos, 2 | 4 | 8 | 16 | 32) {
                let src_id = (i32::from(dragged_item.index) - 4016) % 5 + 1;
                let ref_level = get_item_ability(items, &d.item, EF_REFLEVEL);
                if src_id == ref_level && n_sanc < 10 {
                    col = ENABLE_COLOR_BLUE;
                }
            }
            target_grid.enable_color = col;
        } else {
            target_grid.enable_color = ENABLE_COLOR_RED;
        }
    }

    if cell_x < 0 || cell_x >= target_grid.cols || cell_y < 0 || cell_y >= target_grid.rows {
        target_grid.enable_color = 0;
    }
    2
}

/// Checks right-click usability of an item (`SGridControl::Check_ItemRightClick`, `SGrid_Input.cpp:951-1138`).
///
/// # Examples
/// ```
/// use tmclient_inventory::volatile_rules::check_item_right_click;
///
/// assert_eq!(check_item_right_click(1, 400), 1);
/// assert_eq!(check_item_right_click(0, 4147), 1);
/// assert_eq!(check_item_right_click(4, 412), 0);
/// ```
#[must_use]
pub const fn check_item_right_click(volatile_type: i32, item_sindex: i16) -> i32 {
    let idx = item_sindex as i32;
    let by_type = matches!(
        volatile_type,
        1 | 6 | 7 | 8 | 10 | 11 | 12 | 13 | 14 | 15 | 18 | 30 | 140
            | 170..=178
            | 188..=189
            | 191..=195
            | 197..=198
            | 200..=206
            | 208
            | 210
            | 19..=28
            | 31..=36
            | 40..=58
            | 60..=69
            | 70..=89
            | 131..=138
            | 161..=168
            | 184..=185
    );
    if by_type {
        return 1;
    }
    let by_idx = matches!(
        idx,
        241 | 415 | 473 | 489 | 646 | 647 | 679 | 1773
            | 1777..=1779
            | 3020..=3026
            | 3200..=3299
            | 3378
            | 3442 | 3443
            | 3445..=3448
            | 3451..=3454
            | 3457..=3459
            | 3467
            | 3473 | 3475 | 3478..=3480
            | 4014 | 4030 | 4031
            | 4044..=4049
            | 4146..=4149
            | 4900..=4915
            | 5137 | 5338 | 5453 | 5454
    );
    if by_idx { 1 } else { 0 }
}

/// Checks if `item_index` with `size_ability_33` can be placed on `GRID_QUICKSLOAT1..5` (`SGrid_Trade.cpp:636-673`).
#[must_use]
pub const fn is_quickslot_eligible(item_index: i16, size_ability_33: i32) -> bool {
    if size_ability_33 >= 1 || item_index == 3207 {
        return false;
    }
    matches!(
        item_index,
        400..=409
            | 415..=416
            | 428..=435
            | 646..=647
            | 680..=691
            | 1739
            | 3200..=3210
            | 3310..=3312
            | 3319..=3323
            | 3368..=3377
            | 3383..=3384
            | 3431
            | 3472
            | 3477
            | 4097
            | 4145
    )
}

/// Checks if Shift+Left-Click stack splitting is allowed (`SGrid_Input.cpp:174-200`).
#[must_use]
pub fn is_shift_splittable(item: &Item) -> bool {
    if get_item_amount(item) <= 1 {
        return false;
    }
    let idx = item.index;
    matches!(idx, 412 | 413 | 415 | 419 | 420 | 4049 | 2390..=2419 | 3200..=3220) || is_quest_stack_item(idx)
}

/// Validates placing `candidate` into `CombineItem4` slot `slot_idx` (`0..3`), fixing `FindControl(6436)`.
///
/// Returns `Err(strdef_msg_index)` if validation rejects the item (`273`, `302`, `276`, or `192`).
pub fn validate_combine_item4_slot(
    slot_idx: usize,
    candidate: &Item,
    slot0_item: Option<&Item>,
    items: &[ItemListEntry],
) -> Result<(), usize> {
    let idx = candidate.index as usize;
    if idx >= MAX_ITEMLIST || idx >= items.len() {
        return Err(192);
    }
    let entry = &items[idx];
    if slot_idx == 0 {
        if get_item_ability(items, candidate, EF_TRANS) != 1 {
            return Err(273);
        }
        if get_item_ability(items, candidate, EF_REFLEVEL) != 6 {
            return Err(302);
        }
        if (entry.pos & 0x3F) != 0 {
            return Err(276);
        }
    } else if slot_idx == 1 {
        if entry.unique / 10 < 4 {
            return Err(276);
        }
        if get_item_ability(items, candidate, EF_REFLEVEL) != 6 {
            return Err(302);
        }
        let Some(first) = slot0_item else {
            return Err(276);
        };
        let f_idx = first.index as usize;
        if f_idx >= MAX_ITEMLIST || f_idx >= items.len() {
            return Err(276);
        }
        let f_entry = &items[f_idx];
        let mut ok = true;
        if f_entry.unique != entry.unique {
            ok = f_entry.unique == 45 && entry.unique == 48 && f_entry.pos == entry.pos;
        }
        if f_entry.pos != entry.pos {
            ok = false;
        }
        if !ok {
            return Err(276);
        }
    }
    if slot_idx <= 2 && (get_item_sanc(candidate) < 9 || entry.pos == 0) {
        return Err(192);
    }
    Ok(())
}
