//! Bounds-checked item and commerce Server-to-Client (`S->C`) state reducers replacing
//! unsafe slot indexing in `TMFieldScene_PacketItems.cpp` and `TMHuman::OnPacketSendItem`.
//!
//! Fixes three C++17 bugs:
//! 1. **Out-of-bounds swap past `MSG_ShopList::List[27]`** (`TMFieldScene_PacketItems.cpp:708`):
//!    swapping skill `5027` at `j >= 25` corrupted `MSG_ShopList::Tax` or memory past the packet.
//! 2. **Unchecked `SourPos` / `DestPos` / `MyPos` / `Parm2` array indexing** across
//!    `Equip[16]`, `Carry[64]`, `Cargo[128]`, and `AutoTrade[12]`.
//! 3. **Heap memory leak on volatile gold pickup** (`EF_VOLATILE == 2` in `OnPacketCNFGetItem`).
//!
//! # Examples
//!
//! ```
//! use tmclient_common::types::Item;
//! use tmclient_scene::pkt_items::{
//!     SlotBank, compute_resale_price, normalize_shop_skill_5027_order, validate_slot_bank,
//! };
//!
//! assert_eq!(validate_slot_bank(0, 15), Some((SlotBank::Equip, 15)));
//! assert_eq!(validate_slot_bank(0, 16), None); // OOB Equip slot rejected safely
//! assert_eq!(validate_slot_bank(1, 59), Some((SlotBank::Carry, 59)));
//! assert_eq!(validate_slot_bank(2, 119), Some((SlotBank::Cargo, 119)));
//! assert_eq!(validate_slot_bank(2, 125), None); // OOB 3-page Cargo grid slot rejected
//!
//! // Skill 5027 at the very last slot (26) no longer writes out-of-bounds:
//! let mut list = [Item::empty(); 27];
//! list[26].index = 5027;
//! normalize_shop_skill_5027_order(&mut list);
//! assert_eq!(list[26].index, 5027);
//!
//! assert_eq!(compute_resale_price(40_000), 6_666); // 40000 * 0.25 = 10000 -> 2*10000/3 = 6666
//! ```

use tmclient_common::effects::EF_VOLATILE;
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::types::{Item, ItemListEntry, MAX_CARGO, MAX_CARRY, MAX_EQUIP};

use crate::item_look_soa::LookTableView;

/// Validated storage container targeted by `SourType` / `DestType` / `MyType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotBank {
    /// Character equipment (`0..16`, `Type == 0`).
    Equip,
    /// Paginated inventory (`4` pages x `15` cells = `0..60` UI grid, `0..64` backing `Carry`, `Type == 1`).
    Carry,
    /// Paginated account vault (`3` pages x `40` cells = `0..120` UI grid, `0..128` backing `Cargo`, `Type == 2`).
    Cargo,
}

/// Validates `(bank_type, slot_pos)` against both backing array bounds and paginated UI grid limits!
#[inline]
#[must_use]
pub const fn validate_slot_bank(bank_type: i32, slot_pos: i32) -> Option<(SlotBank, usize)> {
    if slot_pos < 0 {
        return None;
    }
    let u = slot_pos as usize;
    match bank_type {
        0 if u < MAX_EQUIP => Some((SlotBank::Equip, u)),
        1 if u < 60 => Some((SlotBank::Carry, u)),
        2 if u < 120 => Some((SlotBank::Cargo, u)),
        _ => None,
    }
}

/// Computes `(page, cell_x, cell_y)` for a validated paginated `Carry` (`0..60`) or `Cargo` (`0..120`) slot.
#[inline]
#[must_use]
pub const fn paginated_grid_coords(bank: SlotBank, pos: usize) -> (usize, usize, usize) {
    match bank {
        SlotBank::Equip => (0, 0, 0),
        SlotBank::Carry => (pos / 15, (pos % 15) % 5, (pos % 15) / 5),
        SlotBank::Cargo => (pos / 40, (pos % 40) % 5, (pos % 40) / 5),
    }
}

fn read_slot(
    bank: SlotBank,
    pos: usize,
    equip: &[Item; MAX_EQUIP],
    carry: &[Item; MAX_CARRY],
    cargo: &[Item; MAX_CARGO],
) -> Item {
    match bank {
        SlotBank::Equip => equip[pos],
        SlotBank::Carry => carry[pos],
        SlotBank::Cargo => cargo[pos],
    }
}

fn write_slot(
    bank: SlotBank,
    pos: usize,
    val: Item,
    equip: &mut [Item; MAX_EQUIP],
    carry: &mut [Item; MAX_CARRY],
    cargo: &mut [Item; MAX_CARGO],
) {
    match bank {
        SlotBank::Equip => equip[pos] = val,
        SlotBank::Carry => carry[pos] = val,
        SlotBank::Cargo => cargo[pos] = val,
    }
}

/// Pure backing-store reducer for `TMFieldScene::OnPacketSwapItem` (`TMFieldScene_PacketItems.cpp:392-620`).
///
/// Rejects out-of-bounds `(sour_type, sour_pos)` or `(dest_type, dest_pos)` coordinates safely
/// and enforces the `sIndex > 40` face/placeholder destruction rule.
pub fn apply_swap_item_backing(
    sour_type: i32,
    sour_pos: i32,
    dest_type: i32,
    dest_pos: i32,
    equip: &mut [Item; MAX_EQUIP],
    carry: &mut [Item; MAX_CARRY],
    cargo: &mut [Item; MAX_CARGO],
) -> bool {
    let Some((s_bank, s_idx)) = validate_slot_bank(sour_type, sour_pos) else {
        return false;
    };
    let Some((d_bank, d_idx)) = validate_slot_bank(dest_type, dest_pos) else {
        return false;
    };

    let src_item = read_slot(s_bank, s_idx, equip, carry, cargo);
    write_slot(s_bank, s_idx, Item::empty(), equip, carry, cargo);

    let dst_item = read_slot(d_bank, d_idx, equip, carry, cargo);
    write_slot(d_bank, d_idx, Item::empty(), equip, carry, cargo);

    if dst_item.index > 40 {
        write_slot(s_bank, s_idx, dst_item, equip, carry, cargo);
    }
    if src_item.index > 40 {
        write_slot(d_bank, d_idx, src_item, equip, carry, cargo);
    }
    true
}

/// Pure backing-store reducer for `TMFieldScene::OnPacketCNFDropItem` (`TMFieldScene_PacketItems.cpp:195-250`).
///
/// Note: `SourType == 0 && SourPos == 0` (character face) is rejected to prevent wiping `Equip[0]`.
pub fn apply_cnf_drop_item_backing(
    sour_type: i32,
    sour_pos: i32,
    equip: &mut [Item; MAX_EQUIP],
    carry: &mut [Item; MAX_CARRY],
    cargo: &mut [Item; MAX_CARGO],
) -> bool {
    let Some((bank, idx)) = validate_slot_bank(sour_type, sour_pos) else {
        return false;
    };
    if bank == SlotBank::Equip && idx == 0 {
        return false;
    }
    write_slot(bank, idx, Item::empty(), equip, carry, cargo);
    true
}

/// Outcome of `TMFieldScene::OnPacketCNFGetItem` (`TMFieldScene_PacketItems.cpp:252-288`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GetItemOutcome {
    /// Volatile gold item (`EF_VOLATILE == 2`): adds `gold_delta` to `Coin` without allocating a grid item.
    GoldAdded(i32),
    /// Standard item placed at validated `Carry[dest_pos]` (`(cell_x, cell_y)` = `(pos % 5, pos / 5)`).
    PlacedInCarry { dest_pos: usize, item: Item },
    /// Rejected due to out-of-bounds `dest_pos`.
    InvalidSlot,
}

/// Pure reducer for `TMFieldScene::OnPacketCNFGetItem` (`TMFieldScene_PacketItems.cpp:252-288`).
pub fn apply_cnf_get_item_backing(
    items: &[ItemListEntry],
    dest_pos: i32,
    item: Item,
    coin: &mut i32,
    carry: &mut [Item; MAX_CARRY],
) -> GetItemOutcome {
    if get_item_ability(items, &item, EF_VOLATILE) == 2 {
        let hi = (get_item_ability(items, &item, 36) as u8 as i32) << 8;
        let lo = get_item_ability(items, &item, 37);
        let delta = hi.wrapping_add(lo);
        *coin = coin.wrapping_add(delta);
        return GetItemOutcome::GoldAdded(delta);
    }
    if dest_pos < 0 || (dest_pos as usize) >= 60 {
        return GetItemOutcome::InvalidSlot;
    }
    let u = dest_pos as usize;
    carry[u] = item;
    GetItemOutcome::PlacedInCarry { dest_pos: u, item }
}

/// Reorders skill `5027` two slots forward in SkillMaster shop lists (`TMFieldScene_PacketItems.cpp:704-712`),
/// guarding `j + 2 < list.len()` so `j >= 25` never corrupts `MSG_ShopList::Tax` or memory past `List[27]`.
pub fn normalize_shop_skill_5027_order(list: &mut [Item]) {
    let limit = list.len().min(27);
    for j in 0..limit {
        if list[j].index == 5027 {
            if j + 1 < limit {
                list.swap(j, j + 1);
            }
            if j + 2 < limit {
                list.swap(j + 1, j + 2);
            }
            break;
        }
    }
}

/// Computes SkillMaster `SGridControl` coordinates `(cell_x, cell_y)` for shop index `k` (`0..27`).
#[inline]
#[must_use]
pub const fn skill_master_grid_cell(k: usize) -> (usize, usize) {
    ((k % 9) % 4, (k / 9) + (k - (k / 9)) / 4)
}

/// Computes NPC resale price (`TMFieldScene_PacketItems.cpp:889-898` & `914-923`).
#[inline]
#[must_use]
pub fn compute_resale_price(base_price: i32) -> i32 {
    let mut price = ((base_price as f32) * 0.25) as i32;
    if (5_001..=10_000).contains(&price) {
        price = 2 * price / 3;
    } else if price > 10_000 {
        price /= 2;
    }
    price
}

/// Pure backing-store reducer for `TMFieldScene::OnPacketSell` (`TMFieldScene_PacketItems.cpp:851-950`),
/// returning `Some(gold_gained)` when the merchant and slot are authorized and valid.
#[allow(clippy::too_many_arguments)]
pub fn apply_packet_sell_backing(
    table: LookTableView<'_>,
    target_id: u16,
    hell_merchant_id: u32,
    shop_merchant_id: u32,
    player_class: u8,
    learned_skill_0: u32,
    my_type: i32,
    my_pos: i32,
    equip: &mut [Item; MAX_EQUIP],
    carry: &mut [Item; MAX_CARRY],
    coin: &mut i32,
) -> Option<i32> {
    let tid = u32::from(target_id);
    let authorized = hell_merchant_id == tid
        || shop_merchant_id == tid
        || (target_id == 0 && player_class == 3 && (learned_skill_0 & 0x1000) != 0);
    if !authorized {
        return None;
    }

    let sold_idx = match validate_slot_bank(my_type, my_pos)? {
        (SlotBank::Equip, pos) => {
            let idx = equip[pos].index;
            equip[pos] = Item::empty();
            idx
        }
        (SlotBank::Carry, pos) => {
            let idx = carry[pos].index;
            carry[pos] = Item::empty();
            idx
        }
        (SlotBank::Cargo, _) => return None,
    };

    let gained = compute_resale_price(table.price(i32::from(sold_idx)));
    *coin = coin.wrapping_add(gained);
    Some(gained)
}
