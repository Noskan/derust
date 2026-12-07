//! Zero-copy `DoCombine` + `HardCode` combination validator over raw C++ tables
//! (`RawItemListView` & `g_pMessageStringTable`).
//!
//! # Examples
//!
//! ```
//! use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
//! use tmclient_common::raw_view::RawItemListView;
//! use tmclient_common::types::{MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING};
//! use tmclient_gameplay::mix_inventory::InventoryGrid;
//! use tmclient_gameplay::mix_raw_combine::do_combine_raw;
//! use tmclient_gameplay::mix_session::MixSession;
//! use tmclient_gameplay::mix_soa::MixTableSoA;
//! use tmclient_gameplay::mix_types::{MixNeedRule, MixResultRecipe};
//!
//! let soa = MixTableSoA::from_aos(
//!     &vec![MixResultRecipe::default(); MAX_MIX_RESULT],
//!     &vec![MixNeedRule::default(); MAX_MIX_NEED],
//! );
//! let raw_items = vec![0u8; MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES];
//! let raw_msgs = vec![0u8; MAX_STRING * 128];
//! let view = RawItemListView::new(&raw_items);
//! let mut s = MixSession::new(1);
//! assert!(do_combine_raw(&mut s, &InventoryGrid::new(), 0, &soa, &view, &raw_msgs).is_none());
//! assert_eq!(s.msg_visible, 1);
//! ```

use tmclient_common::effects::{EF_CLASS, EF_TRANS};
use tmclient_common::item_ability::get_item_ability_src;
use tmclient_common::item_sanc::get_item_sanc;
use tmclient_common::raw_view::{ItemSource, RawItemListView};
use tmclient_common::types::{MAX_MIX_RESULT, MAX_STRING};

use crate::mix_inventory::InventoryGrid;
use crate::mix_predicates::is_celestial_mix_stone;
use crate::mix_session::{MixSession, copy_cstr_bytes};
use crate::mix_soa::MixTableSoA;
use crate::mix_types::MSG_COMBINE_ITEM_BYTES;

#[inline]
pub(crate) fn msg_entry(msg_table_256k: &[u8], idx: usize) -> &[u8] {
    if idx >= MAX_STRING {
        return b"";
    }
    let s = idx * 128;
    msg_table_256k.get(s..s + 128).unwrap_or(b"")
}

/// Validates combination (`DoCombine` + `HardCode`) over zero-copy raw C++ tables.
pub fn do_combine_raw(
    session: &mut MixSession,
    inv: &InventoryGrid,
    coin: i32,
    soa: &MixTableSoA,
    view: &RawItemListView<'_>,
    msg_table_256k: &[u8],
) -> Option<[u8; MSG_COMBINE_ITEM_BYTES]> {
    let fail = |s: &mut MixSession, code: usize| -> Option<[u8; MSG_COMBINE_ITEM_BYTES]> {
        s.msg_len = copy_cstr_bytes(msg_entry(msg_table_256k, code), &mut s.msg_buf);
        s.msg_time = 2000;
        s.msg_visible = 1;
        None
    };

    let count = session.need_refer.iter().filter(|r| r.d_index != 0).count();
    if count == 0 {
        return fail(session, 412);
    }
    if count == 1 && session.need_refer[0].have_volume < soa.need_at(session.need_refer[0].d_index as i32).volume {
        return fail(session, 413);
    }
    for i in 0..count {
        if session.combine_pkt.carry_pos[i] < 0 && session.npc_head != 54 {
            return fail(session, 412);
        }
    }
    let (cost, msg_opcode) = if session.result_index >= 0 && (session.result_index as usize) < MAX_MIX_RESULT {
        let r = session.result_index as usize;
        (soa.cost[r], soa.msg_opcode[r])
    } else {
        (0, 0)
    };
    if cost > (coin as u32) {
        return fail(session, 414);
    }

    let pos = session.combine_pkt.carry_pos;
    if session.npc_head == 54 && session.npc_x == 19 && session.npc_y == 13 {
        if let Some(it1) = inv.item_at_carry_pos(pos[0])
            && is_celestial_mix_stone(it1.index)
        {
            return fail(session, 274);
        }
        if inv.item_at_carry_pos(pos[1]).is_none() {
            return fail(session, 274);
        }
    } else if session.npc_head == 55 {
        for &cp in &pos[0..2] {
            if let Some(it) = inv.item_at_carry_pos(cp) {
                if is_celestial_mix_stone(it.index) {
                    return fail(session, 274);
                }
                if get_item_ability_src(view, &it, EF_TRANS) == 3 {
                    return fail(session, 359);
                }
            }
        }
        let (Some(it1), Some(it2)) = (inv.item_at_carry_pos(pos[0]), inv.item_at_carry_pos(pos[1])) else {
            return fail(session, 274);
        };
        let e1 = view.item_entry(it1.index.max(0) as usize);
        let e2 = view.item_entry(it2.index.max(0) as usize);
        let n1 = e1.as_ref().map(|e| {
            let nul = e.name.iter().position(|&b| b == 0).unwrap_or(64);
            &e.name[..nul]
        });
        let n2 = e2.as_ref().map(|e| {
            let nul = e.name.iter().position(|&b| b == 0).unwrap_or(64);
            &e.name[..nul]
        });
        if n1 != n2 {
            return fail(session, 262);
        }
    } else if session.npc_head == 56 {
        let (Some(it1), Some(it2)) = (inv.item_at_carry_pos(pos[0]), inv.item_at_carry_pos(pos[1])) else {
            return fail(session, 274);
        };
        let u1 = view.unique_at(it1.index.max(0) as usize);
        let p1 = view.item_entry(it1.index.max(0) as usize).map(|e| e.pos).unwrap_or(0);
        let look1 = get_item_ability_src(view, &it1, EF_CLASS);
        if u1 % 10 != 9 {
            return fail(session, 273);
        }
        if (p1 & 63) == 0 {
            return fail(session, 276);
        }
        let u2 = view.unique_at(it2.index.max(0) as usize);
        let p2 = view.item_entry(it2.index.max(0) as usize).map(|e| e.pos).unwrap_or(0);
        let look2 = get_item_ability_src(view, &it2, EF_CLASS);
        let grade2 = u2 % 10;
        let ok = u2 != 0
            && !(look2 == 1 && grade2 <= 6 && grade2 != 0)
            && !(look2 != 1 && grade2 <= 5 && grade2 != 0)
            && grade2 != 9;
        if !ok {
            return fail(session, 275);
        }
        if look1 != look2 || p1 != p2 {
            return fail(session, 276);
        }
    } else if session.npc_head == 67 && session.npc_x == 25 && session.npc_y == 13 {
        let Some(it1) = inv.item_at_carry_pos(pos[0]) else {
            return fail(session, 274);
        };
        let sanc1 = get_item_sanc(&it1);
        let is_stone = is_celestial_mix_stone(it1.index);
        let allowed_non_stone = matches!(it1.index, 413 | 421 | 3448 | 4043 | 4127 | 5110..=5133);
        if !allowed_non_stone && (!is_stone || sanc1 != 9) {
            return fail(session, 274);
        }
        if is_stone {
            let (Some(it2), Some(it3)) = (inv.item_at_carry_pos(pos[1]), inv.item_at_carry_pos(pos[2])) else {
                return fail(session, 274);
            };
            let pair_ok = match it1.index {
                1901 => (2491..=2494).contains(&it2.index),
                1902 => (2551..=2554).contains(&it2.index),
                1903 => (2611..=2614).contains(&it2.index),
                1904 => (2671..=2674).contains(&it2.index),
                1905 => (2731..=2734).contains(&it2.index),
                1906 => (2791..=2794).contains(&it2.index),
                1907 => (2859..=2862).contains(&it2.index),
                1908 => (2863..=2866).contains(&it2.index),
                1909 => (2895..=2898).contains(&it2.index),
                1910 => (2935..=2938).contains(&it2.index),
                1234..=1237 | 1369..=1372 | 1519..=1522 | 1669..=1672 => it2.index == it1.index - 13,
                1714 => it2.index == 1711,
                _ => false,
            };
            let cat_ok = if (1901..=1910).contains(&it1.index) || it1.index == 1714 {
                it3.index == 772
            } else {
                it3.index == 542
            };
            if get_item_sanc(&it2) < 15 || !pair_ok || !cat_ok {
                return fail(session, 274);
            }
        }
    }

    session.combine_pkt.msg_type = msg_opcode;
    Some(session.combine_pkt.to_le_bytes())
}
