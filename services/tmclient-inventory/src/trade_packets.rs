//! High-level trade and inventory planners (`BuyItem`, `automove`, `Ctrl+Right-Click` equip/unequip).

use tmclient_common::effects::{EF_GRID, EF_POS};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_equip::can_equip;
use tmclient_common::types::{Item, ItemListEntry, Mob};

use crate::grid_bits::{InventoryGrid, check_pos, check_type, item_grid_dimensions};
pub use crate::wire_packets::*;

/// Outcome of `SGridControl::BuyItem` (`SGrid_Trade.cpp:13-140`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuyAction {
    /// No item at `(cell_x, cell_y)` or grid is not a shop.
    NoOp,
    /// Open Toto sports betting panel for item `4147`.
    OpenTotoPanel([u8; 24]),
    /// Inventory full across all 4 pages (emit chat warning `strdef[1]` + sound `33`).
    InventoryFull,
    /// Outbound wire packet (`MSG_Buy`, `MSG_REQShopList`, or `MSG_RepurchaseItems`).
    SendPacket(Vec<u8>),
}

/// Plans a shop purchase at `(cell_x, cell_y)` across active `active_inv_idx` and `inv_grids[4]`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn plan_buy_item(
    shop_grid: &InventoryGrid,
    cell_x: i32,
    cell_y: i32,
    active_inv_idx: usize,
    inv_grids: &[InventoryGrid; 4],
    my_human_id: u16,
    is_undo_shoplist: bool,
    shop_target: u16,
    items: &[ItemListEntry],
    scalar_mode: bool,
) -> BuyAction {
    if shop_grid.grid_kind != crate::grid_bits::GridKind::Shop {
        return BuyAction::NoOp;
    }
    let Some(placed) = shop_grid.get_item(cell_x, cell_y) else {
        return BuyAction::NoOp;
    };
    if cell_x == 4 && cell_y == 7 {
        if placed.item.index == 4998 {
            let mut pkt = vec![0u8; 176];
            write_msg_header(&mut pkt, 0, OPCODE_REPURCHASE_ITEMS, my_human_id);
            pkt[12..16].copy_from_slice(&i32::from(shop_target).to_le_bytes());
            return BuyAction::SendPacket(pkt);
        }
        let mut pkt = vec![0u8; 16];
        write_msg_header(&mut pkt, 0, OPCODE_REQ_SHOPLIST, my_human_id);
        pkt[12..14].copy_from_slice(&shop_target.to_le_bytes());
        return BuyAction::SendPacket(pkt);
    }

    let raw_pos = placed.cell_x + 5 * placed.cell_y;
    let sour_pos = (raw_pos % 9 + 27 * (raw_pos / 9)) as i16;
    let (w, h) = item_grid_dimensions(get_item_ability(items, &placed.item, EF_GRID));

    let active = &inv_grids[active_inv_idx.min(3)];
    let mut slot = active.can_add_item_in_empty(w, h, scalar_mode);
    let mut page = ((active.control_id.wrapping_sub(67072)) as i32) * 15;

    if slot == (-1, -1) {
        for (i, g) in inv_grids.iter().enumerate() {
            let candidate = g.can_add_item_in_empty(w, h, scalar_mode);
            if candidate.0 > -1 && candidate.1 > -1 {
                slot = candidate;
                page = 15 * (i as i32);
                break;
            }
        }
    }
    if !(0..=45).contains(&page) {
        page = 0;
    }
    if slot.0 <= -1 || slot.1 <= -1 {
        return BuyAction::InventoryFull;
    }

    let target_id = if is_undo_shoplist {
        my_human_id
    } else {
        (shop_grid.merchant_id & 0xFFFF) as u16
    };
    let my_carry_pos = (page + slot.0 + 5 * slot.1) as i16;
    let buy = encode_msg_buy(my_human_id, target_id, sour_pos, my_carry_pos, 0);
    if placed.item.index == 4147 {
        return BuyAction::OpenTotoPanel(buy);
    }
    BuyAction::SendPacket(buy.to_vec())
}

/// Plans `SGridControl::automove` (`Ctrl+Left-Click` transfer between inventory and cargo).
///
/// Returns `(return_flag, optional_swap_packet)` matching `SGrid_Trade.cpp:1321-1459`.
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn plan_automove(
    src_grid: &InventoryGrid,
    cell_x: i32,
    cell_y: i32,
    active_inv_idx: usize,
    inv_grids: &[InventoryGrid; 4],
    active_cargo_idx: usize,
    cargo_grids: &[InventoryGrid; 3],
    char_id: u16,
    cargo_id: u16,
    items: &[ItemListEntry],
    scalar_mode: bool,
) -> (u8, Option<[u8; 20]>) {
    let Some(placed) = src_grid.get_item(cell_x, cell_y) else {
        return (1, None);
    };
    if placed.dw_color == 0xFFFF_0000 {
        return (1, None);
    }
    let s_dest_type = check_type(src_grid.item_type, src_grid.grid_kind);
    let mut s_dest_pos = i32::from(check_pos(src_grid.item_type));
    let mut dest_page = 0i32;
    if (67072..=67075).contains(&src_grid.control_id) {
        dest_page = 15 * (src_grid.control_id - 67072) as i32;
    } else if (67328..=67330).contains(&src_grid.control_id) {
        dest_page = 40 * (src_grid.control_id - 67328) as i32;
    }

    let target_type: i8 = if s_dest_type == 1 {
        2
    } else if s_dest_type == 2 {
        1
    } else {
        return (0, None);
    };

    if s_dest_pos == -1 {
        s_dest_pos = placed.cell_x + 5 * placed.cell_y;
    }
    s_dest_pos += dest_page;

    let (w, h) = item_grid_dimensions(get_item_ability(items, &placed.item, EF_GRID));
    let (slot, page) = if target_type == 1 {
        let active = &inv_grids[active_inv_idx.min(3)];
        let mut s = active.can_add_item_in_empty(w, h, scalar_mode);
        let mut p = ((active.control_id.wrapping_sub(67072)) as i32) * 15;
        if s.0 == -1 {
            for (i, g) in inv_grids.iter().enumerate() {
                s = g.can_add_item_in_empty(w, h, scalar_mode);
                if s.0 != -1 {
                    p = 15 * (i as i32);
                    break;
                }
            }
        }
        if !(0..=45).contains(&p) {
            p = 0;
        }
        (s, p)
    } else {
        let active = &cargo_grids[active_cargo_idx.min(2)];
        let mut s = active.can_add_item_in_empty(w, h, scalar_mode);
        let mut p = ((active.control_id.wrapping_sub(67328)) as i32) * 40;
        if s.0 == -1 {
            for (j, g) in cargo_grids.iter().enumerate() {
                s = g.can_add_item_in_empty(w, h, scalar_mode);
                if s.0 != -1 {
                    p = 40 * (j as i32);
                    break;
                }
            }
        }
        if !(0..=80).contains(&p) {
            p = 0;
        }
        (s, p)
    };

    if slot.0 == -1 {
        return (0, None);
    }

    let sour_pos = (page + slot.0 + 5 * slot.1) as i8;
    let dest_pos = s_dest_pos as i8;
    let dest_type = s_dest_type as i8;
    let pkt = if (dest_pos as u8) != (sour_pos as u8) || target_type != dest_type {
        Some(encode_msg_swap_item(
            char_id,
            target_type,
            sour_pos,
            dest_type,
            dest_pos,
            cargo_id,
        ))
    } else {
        None
    };
    (1, pkt)
}

/// Plans `Ctrl+Right-Click` equip/unequip (`SGrid_Input.cpp:258-400`), fixing Bug #12 (`if (j == 3)`).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn plan_ctrl_right_click_equip(
    src_grid: &InventoryGrid,
    cell_x: i32,
    cell_y: i32,
    active_inv_idx: usize,
    inv_grids: &[InventoryGrid; 4],
    mob: &Mob,
    original_face: i32,
    left_weapon_idx: i16,
    right_weapon_idx: i16,
    char_id: u16,
    cargo_id: u16,
    items: &[ItemListEntry],
    scalar_mode: bool,
) -> Option<[u8; 20]> {
    let placed = src_grid.get_item(cell_x, cell_y)?;
    if placed.dw_color == 0xFFFF_0000 {
        return None;
    }
    let raw_pos_mask = get_item_ability(items, &placed.item, EF_POS);
    if raw_pos_mask <= 1 {
        return None;
    }
    let mut conv = 0i32;
    let mut tmp = raw_pos_mask as u32;
    loop {
        tmp /= 2;
        if tmp == 0 {
            break;
        }
        conv += 1;
    }

    let s_dest_type = check_type(src_grid.item_type, src_grid.grid_kind);
    let s_dest_pos = i32::from(check_pos(src_grid.item_type));
    let has_soul = (mob.learned_skill[0] & 0x4000_0000) != 0;

    if s_dest_pos == -1 {
        if can_equip(
            items,
            &placed.item,
            &mob.current_score,
            -1,
            i32::from(mob.equip[0].index),
            &mob.equip,
            original_face,
            has_soul,
        ) == 0
        {
            return None;
        }
        if (64..=192).contains(&raw_pos_mask) {
            let mut item_l = Item::empty();
            item_l.index = left_weapon_idx;
            let mut item_r = Item::empty();
            item_r.index = right_weapon_idx;
            let wl = get_item_ability(items, &item_l, EF_POS);
            let wr = get_item_ability(items, &item_r, EF_POS);
            if wl == 64 && wr == 128 && raw_pos_mask != 128 {
                conv = 6;
            }
            if wl == 64 && raw_pos_mask == 192 {
                conv = 6;
            }
            if wl == 192 && wr == 192 && raw_pos_mask != 128 && raw_pos_mask != 192 {
                return None;
            }
            if wr == 128 && conv == 7 {
                conv = 6;
            }
            if raw_pos_mask != 128
                && can_equip(
                    items,
                    &placed.item,
                    &mob.current_score,
                    6,
                    i32::from(mob.equip[0].index),
                    &mob.equip,
                    original_face,
                    has_soul,
                ) == 0
            {
                return None;
            }
        }
        let page = src_grid.control_id.wrapping_sub(67072) as i32;
        if (page == 2 && mob.carry[60].index != 3467) || (page == 3 && mob.carry[61].index != 3467) {
            return None;
        }
        let dest_pos = if s_dest_type != 0 {
            (15 * page.clamp(0, 3) + placed.cell_x + 5 * placed.cell_y) as i8
        } else {
            s_dest_pos as i8
        };
        let sour_pos = conv as i8;
        let dest_type = s_dest_type as i8;
        if dest_pos != sour_pos || dest_type != 0 {
            return Some(encode_msg_swap_item(
                char_id, 0, sour_pos, dest_type, dest_pos, cargo_id,
            ));
        }
        return None;
    }

    let (w, h) = item_grid_dimensions(get_item_ability(items, &placed.item, EF_GRID));
    let active = &inv_grids[active_inv_idx.min(3)];
    let mut slot = active.can_add_item_in_empty(w, h, scalar_mode);
    let mut sour_page = ((active.control_id.wrapping_sub(67072)) as i32) * 15;
    if slot.0 == -1 {
        for (j, g) in inv_grids.iter().enumerate() {
            slot = g.can_add_item_in_empty(w, h, scalar_mode);
            if slot.0 != -1 {
                sour_page = 15 * (j as i32);
                break;
            }
        }
    }
    if slot.0 == -1 {
        return None;
    }
    if !(0..=45).contains(&sour_page) {
        sour_page = 0;
    }
    if (sour_page / 15 == 2 && mob.carry[60].index != 3467) || (sour_page / 15 == 3 && mob.carry[61].index != 3467) {
        return None;
    }
    let sour_pos = (sour_page + slot.0 + 5 * slot.1) as i8;
    let dest_pos = s_dest_pos as i8;
    let dest_type = s_dest_type as i8;
    if (dest_pos as u8) != (sour_pos as u8) || dest_type != 1 {
        Some(encode_msg_swap_item(
            char_id, 1, sour_pos, dest_type, dest_pos, cargo_id,
        ))
    } else {
        None
    }
}

/// Removes the highlighted skill (`texture_set_index` `200` or `2`) on `'.'` key press, fixing Bug #13.
pub fn delete_selected_short_skill(
    belt_grid: &mut InventoryGrid,
    belt3_visible: bool,
    short_skills: &mut [i8; 20],
    my_human_id: u16,
    class: u8,
) -> [u8; 32] {
    let mut del_idx: Option<usize> = None;
    for i in 0..10i32 {
        if let Some(it) = belt_grid.get_item(i, 0)
            && (it.visual.texture_set_index == 200 || it.visual.texture_set_index == 2)
        {
            del_idx = Some(i as usize);
            let _ = belt_grid.pickup_item(i, 0);
            break;
        }
    }
    if let Some(mut idx) = del_idx {
        if belt3_visible {
            idx += 10;
        }
        if idx < 20 {
            short_skills[idx] = -1;
        }
    }
    encode_msg_set_short_skill(my_human_id, class, short_skills)
}
