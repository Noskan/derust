//! Zero-copy raw byte-slice adapters (`RawItemListView` & `g_pMessageStringTable`)
//! enabling `services/tmclient-ffi` to drive [`MixSession`] directly over live C++ tables
//! with `#![forbid(unsafe_code)]` and zero heap copies.
//!
//! # Examples
//!
//! ```
//! use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
//! use tmclient_common::raw_view::RawItemListView;
//! use tmclient_common::types::{Item, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT};
//! use tmclient_gameplay::mix_raw::{decode_my_item_bytes, is_item_option_satisfaction_raw};
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{MixNeedRule, MixResultRecipe};
//!
//! let my = decode_my_item_bytes(&[10, 0, 43, 9, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
//! assert_eq!(my.index, 10);
//! assert_eq!(my.effects[0].value, 9);
//!
//! let soa = MixTableSoA::from_aos(
//!     &vec![MixResultRecipe::default(); MAX_MIX_RESULT],
//!     &vec![MixNeedRule::default(); MAX_MIX_NEED],
//! );
//! let raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
//! let view = RawItemListView::new(&raw_items);
//! assert_eq!(is_item_option_satisfaction_raw(1, &Item::empty(), &soa, &view), 1);
//! ```

use tmclient_common::effects::{EF_AMOUNT, EF_CLASS, EF_TRANS};
use tmclient_common::item_ability::get_item_ability_src;
use tmclient_common::raw_view::{ItemSource, RawItemListView};
use tmclient_common::types::{
    Item, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MIX_NEED_RECORD_BYTES, MIX_RESULT_RECORD_BYTES,
    MIXLIST_EXPECTED_BYTES,
};

use crate::mix_inventory::InventoryGrid;
use crate::mix_predicates::{is_celestial_mix_stone, is_need16_target_item, is_same_item_precomputed};
pub use crate::mix_raw_combine::do_combine_raw;
use crate::mix_raw_combine::msg_entry;
use crate::mix_session::{MixSession, copy_cstr_bytes, write_u32_ascii};
use crate::mix_soa::MixTableSoA;
use crate::mix_types::{
    COLOR_INV_SELECTED, COLOR_TEXT_MISSING, COLOR_TEXT_READY, MIX_NEED_SLOTS, MyBonusEffect, MyItem,
    decode_mixlist_bytes,
};

/// Decodes a 14-byte `STRUCT_MYITEM` buffer into a [`MyItem`].
#[inline]
pub fn decode_my_item_bytes(raw: &[u8; 14]) -> MyItem {
    let index = i16::from_le_bytes([raw[0], raw[1]]);
    let mut effects = [MyBonusEffect::default(); 3];
    for (k, slot) in effects.iter_mut().enumerate() {
        let o = 2 + k * 4;
        *slot = MyBonusEffect {
            effect: raw[o] as i8,
            value: raw[o + 1] as i8,
            s_value: i16::from_le_bytes([raw[o + 2], raw[o + 3]]),
        };
    }
    MyItem { index, effects }
}

/// Builds a [`MixTableSoA`] from split `stResult_itemList` (`532,800`B) and `stNeed_itemList` (`12,800`B) slices.
pub fn decode_split_mixlist(res_bytes: &[u8], need_bytes: &[u8]) -> Option<MixTableSoA> {
    if res_bytes.len() != MAX_MIX_RESULT * MIX_RESULT_RECORD_BYTES
        || need_bytes.len() != MAX_MIX_NEED * MIX_NEED_RECORD_BYTES
    {
        return None;
    }
    let mut combined = Vec::with_capacity(MIXLIST_EXPECTED_BYTES);
    combined.extend_from_slice(res_bytes);
    combined.extend_from_slice(need_bytes);
    let (recipes, needs) = decode_mixlist_bytes(&combined)?;
    Some(MixTableSoA::from_aos(&recipes, &needs))
}

/// Evaluates `CItemMix::IsItemOption_Satisfaction` over a zero-copy [`RawItemListView`].
pub fn is_item_option_satisfaction_raw(
    need_index: i32,
    item: &Item,
    mix_soa: &MixTableSoA,
    view: &RawItemListView<'_>,
) -> i32 {
    let need = mix_soa.need_at(need_index);
    if need_index != 15 && need_index != 16 && need_index != 20 && need.no_class_or_pos_filter {
        return 1;
    }
    let mut ret = 0i32;
    if need_index == 15 {
        if !is_celestial_mix_stone(item.index) {
            return 0;
        }
        ret = 1;
    }
    if need_index == 16 {
        if !is_need16_target_item(item.index) {
            return 0;
        }
        ret = 1;
    }
    if need.option.d_class[0] != 0 {
        let abil = get_item_ability_src(view, item, EF_TRANS) as u32;
        if need.option.d_class[0] > abil || need.option.d_class[1] < abil {
            return 0;
        }
        ret = 1;
    }
    let iu_opt = if item.index >= 0 && (item.index as usize) < MAX_ITEMLIST {
        Some(item.index as usize)
    } else {
        None
    };
    if need_index == 20 {
        let Some(iu) = iu_opt else { return 0 };
        let unique = view.unique_at(iu);
        if unique == 0 {
            return 0;
        }
        let grade = unique % 10;
        let look = get_item_ability_src(view, item, EF_CLASS);
        if (look == 1 && grade <= 6 && grade != 0) || (look != 1 && grade <= 5 && grade != 0) {
            return 0;
        }
    }
    if need.option.d_pos[0] != 0 {
        let pos_u32 = iu_opt
            .and_then(|iu| view.item_entry(iu))
            .map(|e| (e.pos as i32) as u32)
            .unwrap_or(0);
        if need.option.d_pos[0] > pos_u32 || need.option.d_pos[1] < pos_u32 {
            return 0;
        }
        ret = 1;
    }
    if need.no_class_or_pos_filter {
        ret = 1;
    }
    ret
}

/// Formats `MixSession` ingredient and cost texts using zero-copy raw C++ tables.
pub fn set_text_list_raw(
    session: &mut MixSession,
    soa: &MixTableSoA,
    view: &RawItemListView<'_>,
    msg_table_256k: &[u8],
) {
    for row in &mut session.rows {
        row.name_len = 0;
        row.name_color = COLOR_TEXT_MISSING;
        row.vol_len = 0;
        row.vol_color = COLOR_TEXT_MISSING;
    }
    let cost = if session.result_index >= 0 && (session.result_index as usize) < MAX_MIX_RESULT {
        soa.cost[session.result_index as usize]
    } else {
        0
    };
    session.cost_len = write_u32_ascii(cost, &mut session.cost_buf) as u8;
    session.cost_comma = 1;

    for i in 0..MIX_NEED_SLOTS {
        let refer = session.need_refer[i];
        let index = refer.d_index as i32;
        if index <= 0 {
            continue;
        }
        let nd = soa.need_at(index);
        if refer.item_list_refer != 0 {
            if let Some(entry) = view.item_entry(index as usize) {
                session.rows[i].name_len = copy_cstr_bytes(&entry.name, &mut session.rows[i].name_buf);
            }
        } else if nd.text_num >= 0 {
            session.rows[i].name_len = copy_cstr_bytes(
                msg_entry(msg_table_256k, nd.text_num as usize),
                &mut session.rows[i].name_buf,
            );
        }

        let is_direct = refer.item_list_refer != 0;
        if (!is_direct && nd.volume == 1) || refer.item_list_refer == 1 || (!is_direct && nd.volume > 1) {
            let target = if is_direct { 1 } else { nd.volume };
            let vbuf = &mut session.rows[i].vol_buf;
            vbuf[0] = b' ';
            let mut pos = 1 + write_u32_ascii(refer.have_volume, &mut vbuf[1..]);
            vbuf[pos..pos + 3].copy_from_slice(b" / ");
            pos += 3;
            pos += write_u32_ascii(target, &mut vbuf[pos..]);
            session.rows[i].vol_len = pos as u8;

            let ready = if (!is_direct && nd.volume == 1) || refer.item_list_refer == 1 {
                (refer.item_list_refer == 1 && refer.have_volume != 0)
                    || (!is_direct && refer.have_volume != 0 && nd.volume != 0 && refer.have_volume == nd.volume)
            } else {
                refer.have_volume == nd.volume
            };
            if ready {
                session.rows[i].name_color = COLOR_TEXT_READY;
                session.rows[i].vol_color = COLOR_TEXT_READY;
            }
        }
    }
}

/// Executes `CheckInv` over `inv` and updates texts using zero-copy raw C++ tables.
pub fn check_inv_raw(
    session: &mut MixSession,
    inv: &mut InventoryGrid,
    soa: &MixTableSoA,
    view: &RawItemListView<'_>,
    msg_table_256k: &[u8],
) {
    session.check_inv_soa(inv, soa, &[], &[]);
    set_text_list_raw(session, soa, view, msg_table_256k);
}

/// Executes `ClickInvItem` at `(page, y, x)` using zero-copy raw C++ tables, returning
/// `Some((slot_index, bound_item))` when an ingredient slot was bound.
#[allow(clippy::too_many_arguments)]
pub fn click_inv_item_raw(
    session: &mut MixSession,
    inv: &mut InventoryGrid,
    page: usize,
    y: usize,
    x: usize,
    soa: &MixTableSoA,
    view: &RawItemListView<'_>,
    msg_table_256k: &[u8],
) -> Option<(usize, Item)> {
    let flat = InventoryGrid::flat_index(page, y, x)?;
    let it = inv.cells[flat].item?;
    if session.result_index == -1 || inv.cells[flat].color == COLOR_INV_SELECTED {
        return None;
    }

    for i in 0..MIX_NEED_SLOTS {
        let index = session.need_refer[i].d_index as i32;
        let nd = soa.need_at(index);
        let slot_empty = session.need_slot_items[i].is_none();
        let same1 = || is_same_item_precomputed(&nd.grid_item, nd.grid_item_sanc, &it, 1) != 0;
        let same4 = || is_same_item_precomputed(&nd.grid_item, nd.grid_item_sanc, &it, 4) != 0;
        let sat = || is_item_option_satisfaction_raw(index, &it, soa, view) != 0;

        let bind = if session.need_refer[i].item_list_refer != 0 {
            nd.grid_item.index > 0 && same1() && slot_empty
        } else if nd.grid_item.index != 0 {
            nd.grid_item.index > 0 && nd.grid_item.index == it.index && same4() && slot_empty
        } else if nd.list_index_arr[0] != 0 {
            let arr = &nd.list_index_arr;
            let u = (it.index as i32) as u32;
            let in_ranges =
                (u >= arr[0] && u <= arr[1]) || (u >= arr[2] && u <= arr[3]) || (u >= arr[4] && u <= arr[5]);
            if in_ranges {
                if same1() && sat() {
                    if index == 27
                        && it.index == 413
                        && ((it.effects[0].effect == EF_AMOUNT as u8 && it.effects[0].value != 10)
                            || it.effects[0].effect != EF_AMOUNT as u8)
                    {
                        return None;
                    }
                    slot_empty
                } else {
                    false
                }
            } else {
                arr[1] == 0 && arr[0] == u && slot_empty && sat()
            }
        } else {
            same1() && sat() && slot_empty
        };

        if bind {
            session.need_slot_items[i] = Some(it);
            for ki in i..MIX_NEED_SLOTS {
                if session.combine_pkt.items[ki].index == 0 {
                    inv.cells[flat].color = COLOR_INV_SELECTED;
                    inv.avail_mask &= !(1u64 << flat);
                    session.combine_pkt.items[ki] = it;
                    session.combine_pkt.carry_pos[ki] = flat as i8;
                    break;
                }
            }
            session.need_refer[i].have_volume = 1;
            set_text_list_raw(session, soa, view, msg_table_256k);
            return Some((i, it));
        }
    }
    None
}
