//! C ABI FFI exports connecting `CItemMix` (`client/src/gameplay/MrItemMix.cpp`)
//! to `#![forbid(unsafe_code)]` `tmclient_gameplay`.
//!
//! # Safety Contract
//! Non-null pointers passed from C++ must reference valid `TmMixEngine` handles and
//! properly sized `Mixlist.bin` (`532,800`B + `12,800`B), `g_pItemList` (`6500 * 140`B),
//! `g_pMessageStringTable` (`2000 * 128`B), and output buffers per `tmclient_gameplay_ffi.h`.

#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::slice;

use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
use tmclient_common::raw_view::RawItemListView;
use tmclient_common::types::{
    Item, MAX_ITEMLIST, MAX_MIX_NEED, MAX_MIX_RESULT, MAX_STRING, MIX_NEED_RECORD_BYTES, MIX_RESULT_RECORD_BYTES,
};
use tmclient_gameplay::mix_inventory::InventoryGrid;
use tmclient_gameplay::mix_predicates::{is_same_item, is_same_myitem, my_get_item_sanc};
use tmclient_gameplay::mix_raw::{
    check_inv_raw, click_inv_item_raw, decode_my_item_bytes, decode_split_mixlist, do_combine_raw,
    is_item_option_satisfaction_raw, set_text_list_raw,
};
use tmclient_gameplay::mix_session::MixSession;
use tmclient_gameplay::mix_soa::MixTableSoA;
use tmclient_gameplay::mix_types::{
    COLOR_INV_NORMAL, CombinePacket, INV_TOTAL_CELLS, MIX_NEED_SLOTS, MIX_RESULT_SLOTS, MSG_COMBINE_ITEM_BYTES,
    MixNeedRule, MixResultRecipe, NeedRefer,
};

const RES_BYTES_LEN: usize = MAX_MIX_RESULT * MIX_RESULT_RECORD_BYTES;
const NEED_BYTES_LEN: usize = MAX_MIX_NEED * MIX_NEED_RECORD_BYTES;
const ITEMLIST_TOTAL_BYTES: usize = MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES;
const MSG_TABLE_BYTES: usize = MAX_STRING * 128;

/// Opaque Rust state backing each `CItemMix` instance.
pub struct TmMixEngine {
    soa: MixTableSoA,
    loaded: bool,
    session: MixSession,
    inv: InventoryGrid,
}

impl TmMixEngine {
    fn ensure_loaded(&mut self, res_bytes: *const u8, need_bytes: *const u8) {
        if self.loaded || res_bytes.is_null() || need_bytes.is_null() {
            return;
        }
        let res = unsafe { slice::from_raw_parts(res_bytes, RES_BYTES_LEN) };
        let need = unsafe { slice::from_raw_parts(need_bytes, NEED_BYTES_LEN) };
        if let Some(soa) = decode_split_mixlist(res, need) {
            self.soa = soa;
            self.loaded = true;
        }
    }
}

#[inline]
unsafe fn read_item8(p: *const u8) -> Item {
    Item::from_le_bytes(unsafe { *p.cast::<[u8; 8]>() })
}

#[inline]
unsafe fn write_item8(p: *mut u8, it: Item) {
    unsafe { *p.cast::<[u8; 8]>() = it.to_le_bytes() };
}

unsafe fn load_inv_grid(
    inv: &mut InventoryGrid,
    items_60x8: *const u8,
    present60: *const u8,
    colors_opt60: *const u32,
) {
    inv.clear();
    let items_raw = unsafe { slice::from_raw_parts(items_60x8, INV_TOTAL_CELLS * 8) };
    let pres = unsafe { slice::from_raw_parts(present60, INV_TOTAL_CELLS) };
    for flat in 0..INV_TOTAL_CELLS {
        if pres[flat] != 0 {
            let mut raw8 = [0u8; 8];
            raw8.copy_from_slice(&items_raw[flat * 8..flat * 8 + 8]);
            let page = flat / 15;
            let y = (flat % 15) / 5;
            let x = flat % 5;
            inv.set_cell(page, y, x, Some(Item::from_le_bytes(raw8)));
            if !colors_opt60.is_null() {
                let c = unsafe { *colors_opt60.add(flat) };
                inv.cells[flat].color = c;
                if c != COLOR_INV_NORMAL {
                    inv.avail_mask &= !(1u64 << flat);
                }
            }
        }
    }
}

unsafe fn export_need_refer(session: &MixSession, out_8x3: *mut u32) {
    if out_8x3.is_null() {
        return;
    }
    let dst = unsafe { slice::from_raw_parts_mut(out_8x3, MIX_NEED_SLOTS * 3) };
    for i in 0..MIX_NEED_SLOTS {
        dst[i * 3] = session.need_refer[i].d_index;
        dst[i * 3 + 1] = session.need_refer[i].have_volume;
        dst[i * 3 + 2] = session.need_refer[i].item_list_refer as u32;
    }
}

unsafe fn import_need_refer(session: &mut MixSession, in_8x3: *const u32) {
    if in_8x3.is_null() {
        return;
    }
    let src = unsafe { slice::from_raw_parts(in_8x3, MIX_NEED_SLOTS * 3) };
    for i in 0..MIX_NEED_SLOTS {
        session.need_refer[i] = NeedRefer {
            d_index: src[i * 3],
            have_volume: src[i * 3 + 1],
            item_list_refer: src[i * 3 + 2] as i32,
        };
    }
}

fn decode_combine84(raw: &[u8; MSG_COMBINE_ITEM_BYTES]) -> CombinePacket {
    let mut items = [Item::empty(); MIX_NEED_SLOTS];
    for (i, slot) in items.iter_mut().enumerate() {
        let b = 12 + i * 8;
        let mut r8 = [0u8; 8];
        r8.copy_from_slice(&raw[b..b + 8]);
        *slot = Item::from_le_bytes(r8);
    }
    let mut carry_pos = [-1i8; MIX_NEED_SLOTS];
    for (i, slot) in carry_pos.iter_mut().enumerate() {
        *slot = raw[76 + i] as i8;
    }
    CombinePacket {
        size: u16::from_le_bytes([raw[0], raw[1]]),
        keyword: raw[2],
        checksum: raw[3],
        msg_type: u16::from_le_bytes([raw[4], raw[5]]),
        char_id: u16::from_le_bytes([raw[6], raw[7]]),
        client_tick: u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]),
        items,
        carry_pos,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_mix_create() -> *mut TmMixEngine {
    let empty_soa = MixTableSoA::from_aos(
        &vec![MixResultRecipe::default(); MAX_MIX_RESULT],
        &vec![MixNeedRule::default(); MAX_MIX_NEED],
    );
    Box::into_raw(Box::new(TmMixEngine {
        soa: empty_soa,
        loaded: false,
        session: MixSession::new(0),
        inv: InventoryGrid::new(),
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_destroy(eng: *mut TmMixEngine) {
    if !eng.is_null() {
        drop(unsafe { Box::from_raw(eng) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_sync_tables(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
) -> i32 {
    if eng.is_null() || res_bytes.is_null() || need_bytes.is_null() {
        return 0;
    }
    let e = unsafe { &mut *eng };
    let res = unsafe { slice::from_raw_parts(res_bytes, RES_BYTES_LEN) };
    let need = unsafe { slice::from_raw_parts(need_bytes, NEED_BYTES_LEN) };
    if let Some(soa) = decode_split_mixlist(res, need) {
        e.soa = soa;
        e.loaded = true;
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_take_resource(eng: *mut TmMixEngine, char_id: u16) {
    if !eng.is_null() {
        unsafe { (*eng).session.take_it_resource(char_id) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_clear_all(eng: *mut TmMixEngine) {
    if !eng.is_null() {
        unsafe { (*eng).session.clear_grid_list() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_result_list_set(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    head: u32,
    x: i32,
    y: i32,
    has_skill_87: i32,
    out_index_list24: *mut u32,
    out_slot_recipe24: *mut u32,
    out_slot_items_24x8: *mut u8,
    out_slot_count: *mut i32,
) {
    if eng.is_null() {
        return;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    e.session
        .result_item_list_set_soa(head, x, y, has_skill_87 != 0, &e.soa);

    if !out_index_list24.is_null() {
        unsafe {
            slice::from_raw_parts_mut(out_index_list24, MIX_RESULT_SLOTS).copy_from_slice(&e.session.result_index_list);
        }
    }
    if !out_slot_recipe24.is_null() {
        unsafe {
            slice::from_raw_parts_mut(out_slot_recipe24, MIX_RESULT_SLOTS)
                .copy_from_slice(&e.session.result_slot_recipe);
        }
    }
    let mut count = 0i32;
    if !out_slot_items_24x8.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_slot_items_24x8, MIX_RESULT_SLOTS * 8) };
        dst.fill(0);
        for (k, opt_it) in e.session.result_slot_items.iter().enumerate() {
            if let Some(it) = opt_it {
                dst[k * 8..k * 8 + 8].copy_from_slice(&it.to_le_bytes());
                count += 1;
            }
        }
    }
    if !out_slot_count.is_null() {
        unsafe { *out_slot_count = count };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_find_recipe_by_item(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    head: u32,
    x: i32,
    y: i32,
    item_index: i32,
) -> i32 {
    if eng.is_null() || !(0..=13000).contains(&item_index) {
        return -1;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    for &rec_u16 in e.soa.recipes_for_npc(head, x, y) {
        let i = rec_u16 as usize;
        if i32::from(e.soa.result_item[i].index) == item_index {
            return i as i32;
        }
    }
    -1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_prepare_recipe(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    rec_idx: i32,
    out_result_index: *mut i16,
    out_need_refer_8x3: *mut u32,
    out_need_items_8x8: *mut u8,
    out_need_present8: *mut u8,
    out_submenu_head: *mut u32,
) {
    if eng.is_null() {
        return;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    e.session.clear_need_grid_list();
    let mut submenu_head = 0u32;

    if rec_idx > 0 && (rec_idx as usize) < MAX_MIX_RESULT {
        e.session.result_index = rec_idx as i16;
        let need_list = e.soa.need_list[rec_idx as usize];
        for (j, entry) in need_list.iter().enumerate() {
            let index = entry.d_index;
            if index <= 0 || index >= 13000 {
                break;
            }
            e.session.need_refer[j].d_index = index as u32;
            if entry.access != 0 {
                if entry.access == 2 {
                    submenu_head = index as u32;
                    break;
                }
                let nd = e.soa.need_at(index);
                if nd.grid_item.index > 0 {
                    e.session.need_refer[j].item_list_refer = 0;
                    e.session.need_slot_items[j] = Some(nd.grid_item);
                }
            } else {
                e.session.need_refer[j].item_list_refer = 1;
                let mut it = Item::empty();
                it.index = index as i16;
                e.session.need_slot_items[j] = Some(it);
            }
        }
    }

    if !out_result_index.is_null() {
        unsafe { *out_result_index = e.session.result_index };
    }
    unsafe { export_need_refer(&e.session, out_need_refer_8x3) };
    if !out_need_items_8x8.is_null() && !out_need_present8.is_null() {
        let items_dst = unsafe { slice::from_raw_parts_mut(out_need_items_8x8, MIX_NEED_SLOTS * 8) };
        let pres_dst = unsafe { slice::from_raw_parts_mut(out_need_present8, MIX_NEED_SLOTS) };
        items_dst.fill(0);
        pres_dst.fill(0);
        for (j, opt_it) in e.session.need_slot_items.iter().enumerate() {
            if let Some(it) = opt_it {
                items_dst[j * 8..j * 8 + 8].copy_from_slice(&it.to_le_bytes());
                pres_dst[j] = 1;
            }
        }
    }
    if !out_submenu_head.is_null() {
        unsafe { *out_submenu_head = submenu_head };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_format_texts(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    need_refer_8x3: *const u32,
    result_index: i16,
    item_list_raw: *const u8,
    msg_table_raw: *const u8,
    out_names_8x128: *mut u8,
    out_name_colors8: *mut u32,
    out_vols_8x32: *mut u8,
    out_vol_colors8: *mut u32,
    out_cost32: *mut u8,
    out_cost_comma: *mut u8,
) {
    if eng.is_null() || item_list_raw.is_null() || msg_table_raw.is_null() {
        return;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    e.session.result_index = result_index;
    unsafe { import_need_refer(&mut e.session, need_refer_8x3) };

    let view = RawItemListView::new(unsafe { slice::from_raw_parts(item_list_raw, ITEMLIST_TOTAL_BYTES) });
    let msgs = unsafe { slice::from_raw_parts(msg_table_raw, MSG_TABLE_BYTES) };
    set_text_list_raw(&mut e.session, &e.soa, &view, msgs);

    if !out_names_8x128.is_null() && !out_name_colors8.is_null() {
        let ndst = unsafe { slice::from_raw_parts_mut(out_names_8x128, MIX_NEED_SLOTS * 128) };
        let cdst = unsafe { slice::from_raw_parts_mut(out_name_colors8, MIX_NEED_SLOTS) };
        ndst.fill(0);
        for i in 0..MIX_NEED_SLOTS {
            let s = e.session.name_slice(i);
            ndst[i * 128..i * 128 + s.len()].copy_from_slice(s);
            cdst[i] = e.session.rows[i].name_color;
        }
    }
    if !out_vols_8x32.is_null() && !out_vol_colors8.is_null() {
        let vdst = unsafe { slice::from_raw_parts_mut(out_vols_8x32, MIX_NEED_SLOTS * 32) };
        let cdst = unsafe { slice::from_raw_parts_mut(out_vol_colors8, MIX_NEED_SLOTS) };
        vdst.fill(0);
        for i in 0..MIX_NEED_SLOTS {
            let s = e.session.vol_slice(i);
            vdst[i * 32..i * 32 + s.len()].copy_from_slice(s);
            cdst[i] = e.session.rows[i].vol_color;
        }
    }
    if !out_cost32.is_null() {
        let cdst = unsafe { slice::from_raw_parts_mut(out_cost32, 32) };
        cdst.fill(0);
        let cs = e.session.cost_slice();
        cdst[..cs.len()].copy_from_slice(cs);
    }
    if !out_cost_comma.is_null() {
        unsafe { *out_cost_comma = e.session.cost_comma };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_check_inv(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    need_refer_in_out_8x3: *mut u32,
    result_index: i16,
    inv_items_60x8: *const u8,
    inv_present60: *const u8,
    item_list_raw: *const u8,
    msg_table_raw: *const u8,
    out_inv_colors60: *mut u32,
    out_combine84: *mut u8,
) {
    if eng.is_null()
        || need_refer_in_out_8x3.is_null()
        || inv_items_60x8.is_null()
        || inv_present60.is_null()
        || item_list_raw.is_null()
        || msg_table_raw.is_null()
    {
        return;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    e.session.result_index = result_index;
    unsafe { import_need_refer(&mut e.session, need_refer_in_out_8x3) };
    unsafe { load_inv_grid(&mut e.inv, inv_items_60x8, inv_present60, std::ptr::null()) };

    let view = RawItemListView::new(unsafe { slice::from_raw_parts(item_list_raw, ITEMLIST_TOTAL_BYTES) });
    let msgs = unsafe { slice::from_raw_parts(msg_table_raw, MSG_TABLE_BYTES) };
    check_inv_raw(&mut e.session, &mut e.inv, &e.soa, &view, msgs);

    unsafe { export_need_refer(&e.session, need_refer_in_out_8x3) };
    if !out_inv_colors60.is_null() {
        let dst = unsafe { slice::from_raw_parts_mut(out_inv_colors60, INV_TOTAL_CELLS) };
        for (i, cell) in e.inv.cells.iter().enumerate() {
            dst[i] = cell.color;
        }
    }
    if !out_combine84.is_null() {
        unsafe { *out_combine84.cast::<[u8; MSG_COMBINE_ITEM_BYTES]>() = e.session.combine_pkt.to_le_bytes() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_click_inv_item(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    need_refer_in_out_8x3: *mut u32,
    need_slot_present8: *const u8,
    result_index: i16,
    inv_items_60x8: *const u8,
    inv_colors_in_out60: *mut u32,
    inv_present60: *const u8,
    combine_in_out84: *mut u8,
    page: i32,
    y: i32,
    x: i32,
    item_list_raw: *const u8,
    msg_table_raw: *const u8,
    out_bound_slot: *mut i32,
    out_bound_item8: *mut u8,
) -> i32 {
    if eng.is_null()
        || need_refer_in_out_8x3.is_null()
        || need_slot_present8.is_null()
        || inv_items_60x8.is_null()
        || inv_colors_in_out60.is_null()
        || inv_present60.is_null()
        || combine_in_out84.is_null()
        || item_list_raw.is_null()
        || msg_table_raw.is_null()
        || page < 0
        || y < 0
        || x < 0
    {
        return 0;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    e.session.result_index = result_index;
    unsafe { import_need_refer(&mut e.session, need_refer_in_out_8x3) };
    let pres_slots = unsafe { slice::from_raw_parts(need_slot_present8, MIX_NEED_SLOTS) };
    for (j, &p) in pres_slots.iter().enumerate() {
        e.session.need_slot_items[j] = if p != 0 { Some(Item::empty()) } else { None };
    }
    e.session.combine_pkt = decode_combine84(unsafe { &*combine_in_out84.cast::<[u8; MSG_COMBINE_ITEM_BYTES]>() });
    unsafe { load_inv_grid(&mut e.inv, inv_items_60x8, inv_present60, inv_colors_in_out60) };

    let view = RawItemListView::new(unsafe { slice::from_raw_parts(item_list_raw, ITEMLIST_TOTAL_BYTES) });
    let msgs = unsafe { slice::from_raw_parts(msg_table_raw, MSG_TABLE_BYTES) };
    if let Some((slot, bound_it)) = click_inv_item_raw(
        &mut e.session,
        &mut e.inv,
        page as usize,
        y as usize,
        x as usize,
        &e.soa,
        &view,
        msgs,
    ) {
        unsafe { export_need_refer(&e.session, need_refer_in_out_8x3) };
        let cdst = unsafe { slice::from_raw_parts_mut(inv_colors_in_out60, INV_TOTAL_CELLS) };
        for (i, cell) in e.inv.cells.iter().enumerate() {
            cdst[i] = cell.color;
        }
        unsafe { *combine_in_out84.cast::<[u8; MSG_COMBINE_ITEM_BYTES]>() = e.session.combine_pkt.to_le_bytes() };
        if !out_bound_slot.is_null() {
            unsafe { *out_bound_slot = slot as i32 };
        }
        if !out_bound_item8.is_null() {
            unsafe { write_item8(out_bound_item8, bound_it) };
        }
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_do_combine(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    need_refer_8x3: *const u32,
    result_index: i16,
    npc_head: u32,
    npc_x: u32,
    npc_y: u32,
    inv_items_60x8: *const u8,
    inv_present60: *const u8,
    combine_in_out84: *mut u8,
    coin: i32,
    item_list_raw: *const u8,
    msg_table_raw: *const u8,
    out_err_msg128: *mut u8,
) -> i32 {
    if eng.is_null()
        || need_refer_8x3.is_null()
        || inv_items_60x8.is_null()
        || inv_present60.is_null()
        || combine_in_out84.is_null()
        || item_list_raw.is_null()
        || msg_table_raw.is_null()
    {
        return 0;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    e.session.result_index = result_index;
    e.session.npc_head = npc_head;
    e.session.npc_x = npc_x;
    e.session.npc_y = npc_y;
    unsafe { import_need_refer(&mut e.session, need_refer_8x3) };
    e.session.combine_pkt = decode_combine84(unsafe { &*combine_in_out84.cast::<[u8; MSG_COMBINE_ITEM_BYTES]>() });
    unsafe { load_inv_grid(&mut e.inv, inv_items_60x8, inv_present60, std::ptr::null()) };

    let view = RawItemListView::new(unsafe { slice::from_raw_parts(item_list_raw, ITEMLIST_TOTAL_BYTES) });
    let msgs = unsafe { slice::from_raw_parts(msg_table_raw, MSG_TABLE_BYTES) };
    if let Some(wire) = do_combine_raw(&mut e.session, &e.inv, coin, &e.soa, &view, msgs) {
        unsafe { *combine_in_out84.cast::<[u8; MSG_COMBINE_ITEM_BYTES]>() = wire };
        1
    } else {
        if !out_err_msg128.is_null() {
            let dst = unsafe { slice::from_raw_parts_mut(out_err_msg128, 128) };
            dst.fill(0);
            let s = e.session.msg_slice();
            dst[..s.len()].copy_from_slice(s);
        }
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_my_get_item_sanc(my_item14: *const u8) -> i32 {
    if my_item14.is_null() {
        return 0;
    }
    let my = decode_my_item_bytes(unsafe { &*my_item14.cast::<[u8; 14]>() });
    my_get_item_sanc(&my)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_is_same_myitem(my_item14: *const u8, item2_8: *const u8, deep: i16) -> i32 {
    if my_item14.is_null() || item2_8.is_null() {
        return 0;
    }
    let my = decode_my_item_bytes(unsafe { &*my_item14.cast::<[u8; 14]>() });
    let it2 = unsafe { read_item8(item2_8) };
    is_same_myitem(&my, &it2, deep)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_is_same_item(item1_8: *const u8, item2_8: *const u8, deep: i16) -> i32 {
    if item1_8.is_null() || item2_8.is_null() {
        return 0;
    }
    let it1 = unsafe { read_item8(item1_8) };
    let it2 = unsafe { read_item8(item2_8) };
    is_same_item(&it1, &it2, deep)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_mix_is_item_option_satisfaction(
    eng: *mut TmMixEngine,
    res_bytes: *const u8,
    need_bytes: *const u8,
    need_index: i32,
    item8: *const u8,
    item_list_raw: *const u8,
) -> i32 {
    if eng.is_null() || item8.is_null() || item_list_raw.is_null() {
        return 0;
    }
    let e = unsafe { &mut *eng };
    e.ensure_loaded(res_bytes, need_bytes);
    let it = unsafe { read_item8(item8) };
    let view = RawItemListView::new(unsafe { slice::from_raw_parts(item_list_raw, ITEMLIST_TOTAL_BYTES) });
    is_item_option_satisfaction_raw(need_index, &it, &e.soa, &view)
}
