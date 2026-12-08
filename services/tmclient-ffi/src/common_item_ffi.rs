//! C ABI FFI exports for all 30 functions of `BaseItem.cpp`.
//!
//! # Safety Contract
//! Non-null pointers must reference valid `STRUCT_ITEM` (`8`B), `STRUCT_SCORE` (`48`B),
//! `STRUCT_REQ` (`6`B), `g_pItemList` (`6500 * 140`B), or inventory arrays per `tmclient_common_ffi.h`.

#![allow(clippy::missing_safety_doc, clippy::too_many_arguments)]

use std::slice;

use tmclient_common::assets::decode_score_bytes;
use tmclient_common::codecs::ITEMLIST_ENTRY_BYTES;
use tmclient_common::item_ability::{
    get_bonus_item_ability_nosanc, get_bonus_item_ability_src, get_item_ability_nosanc_src, get_item_ability_src,
    get_static_item_ability_src,
};
use tmclient_common::item_color::{get_color_count, get_option_color};
use tmclient_common::item_equip::{can_equip_raw, can_equip_recv_res_raw};
use tmclient_common::item_grid::{can_cargo_raw, can_carry, can_trade_raw};
use tmclient_common::item_sanc::{
    can_refine, change_or_add_effect_value, clear_item, get_effect_value, get_item_amount, get_item_color_effect,
    get_item_sanc, get_item_sanc_success, get_item_ten_color, get_sanc_eff_value, get_sub_guild, has_sanc_add,
    is_quest_stack_item, remove_effect, set_item_amount,
};
use tmclient_common::raw_view::{RawItemListView, get_item_color_raw, get_mesh_index_raw, sort_trade_items_raw};
use tmclient_common::types::{BonusEffect, EquipReq, Item, MAX_CARGO, MAX_CARRY, MAX_EQUIP, MAX_ITEMLIST, MAX_TRADE};

#[inline]
pub(crate) unsafe fn read_item(ptr: *const u8) -> Item {
    Item::from_le_bytes(unsafe { *ptr.cast::<[u8; 8]>() })
}

#[inline]
pub(crate) unsafe fn write_item(ptr: *mut u8, item: Item) {
    unsafe { *ptr.cast::<[u8; 8]>() = item.to_le_bytes() };
}

#[inline]
pub(crate) unsafe fn item_view<'a>(item_list_bytes: *const u8) -> RawItemListView<'a> {
    let raw = unsafe { slice::from_raw_parts(item_list_bytes, MAX_ITEMLIST * ITEMLIST_ENTRY_BYTES) };
    RawItemListView::new(raw)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_sanc(item_ptr: *const u8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_item_sanc(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_ability(item_list_bytes: *const u8, item_ptr: *const u8, ty: i8) -> i32 {
    if item_list_bytes.is_null() || item_ptr.is_null() {
        return 0;
    }
    get_item_ability_src(
        &unsafe { item_view(item_list_bytes) },
        &unsafe { read_item(item_ptr) },
        ty,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_sub_guild(item_code: i32) -> i32 {
    get_sub_guild(item_code)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_ten_color(item_ptr: *const u8) -> u32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_item_ten_color(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_color_effect(item_ptr: *const u8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_item_color_effect(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_static_item_ability(
    item_list_bytes: *const u8,
    item_ptr: *const u8,
    ty: i8,
) -> i32 {
    if item_list_bytes.is_null() || item_ptr.is_null() {
        return 0;
    }
    get_static_item_ability_src(
        &unsafe { item_view(item_list_bytes) },
        &unsafe { read_item(item_ptr) },
        ty,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_amount(item_ptr: *const u8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_item_amount(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_can_carry(carry_ptr: *const u8, pos: i32) -> i32 {
    if carry_ptr.is_null() {
        return 0;
    }
    let raw = unsafe { slice::from_raw_parts(carry_ptr, MAX_CARRY * 8) };
    let mut carry = [Item::empty(); MAX_CARRY];
    for (slot, chunk) in carry.iter_mut().zip(raw.as_chunks::<8>().0) {
        *slot = Item::from_le_bytes(*chunk);
    }
    can_carry(&carry, pos)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_can_trade(
    item_list_bytes: *const u8,
    dest_ptr: *mut u8,
    carry_ptr: *const u8,
    my_trade_ptr: *const i8,
    opp_trade_ptr: *const u8,
) -> i32 {
    if item_list_bytes.is_null()
        || dest_ptr.is_null()
        || carry_ptr.is_null()
        || my_trade_ptr.is_null()
        || opp_trade_ptr.is_null()
    {
        return 0;
    }
    let mut carry = [Item::empty(); MAX_CARRY];
    for (s, c) in carry.iter_mut().zip(
        unsafe { slice::from_raw_parts(carry_ptr, MAX_CARRY * 8) }
            .as_chunks::<8>()
            .0,
    ) {
        *s = Item::from_le_bytes(*c);
    }
    let mut my_trade = [0i8; MAX_TRADE];
    my_trade.copy_from_slice(unsafe { slice::from_raw_parts(my_trade_ptr, MAX_TRADE) });

    let mut opp = [Item::empty(); MAX_TRADE];
    for (s, c) in opp.iter_mut().zip(
        unsafe { slice::from_raw_parts(opp_trade_ptr, MAX_TRADE * 8) }
            .as_chunks::<8>()
            .0,
    ) {
        *s = Item::from_le_bytes(*c);
    }

    let mut dest = [Item::empty(); MAX_CARRY];
    let res = can_trade_raw(
        &unsafe { item_view(item_list_bytes) },
        &mut dest,
        &carry,
        &my_trade,
        &opp,
    );
    let dst_raw = unsafe { slice::from_raw_parts_mut(dest_ptr, MAX_CARRY * 8) };
    for (chunk, it) in dst_raw.as_chunks_mut::<8>().0.iter_mut().zip(dest.iter()) {
        *chunk = it.to_le_bytes();
    }
    res
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_clear_item(item_ptr: *mut u8) {
    if item_ptr.is_null() {
        return;
    }
    let mut it = Item::empty();
    clear_item(&mut it);
    unsafe { write_item(item_ptr, it) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_sort_trade_item(item_list_bytes: *const u8, trade_ptr: *mut u8, ty: i32) {
    if item_list_bytes.is_null() || trade_ptr.is_null() {
        return;
    }
    let raw = unsafe { slice::from_raw_parts_mut(trade_ptr, MAX_TRADE * 8) };
    let mut trade = [Item::empty(); MAX_TRADE];
    for (s, c) in trade.iter_mut().zip(raw.as_chunks::<8>().0) {
        *s = Item::from_le_bytes(*c);
    }
    sort_trade_items_raw(&unsafe { item_view(item_list_bytes) }, &mut trade, ty);
    for (c, s) in raw.as_chunks_mut::<8>().0.iter_mut().zip(trade.iter()) {
        *c = s.to_le_bytes();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_can_cargo(
    item_list_bytes: *const u8,
    item_ptr: *const u8,
    cargo_ptr: *const u8,
    dest_x: i32,
    dest_y: i32,
) -> i32 {
    if item_list_bytes.is_null() || item_ptr.is_null() || cargo_ptr.is_null() {
        return 0;
    }
    let mut cargo = [Item::empty(); MAX_CARGO];
    for (s, c) in cargo.iter_mut().zip(
        unsafe { slice::from_raw_parts(cargo_ptr, MAX_CARGO * 8) }
            .as_chunks::<8>()
            .0,
    ) {
        *s = Item::from_le_bytes(*c);
    }
    can_cargo_raw(
        &unsafe { item_view(item_list_bytes) },
        &unsafe { read_item(item_ptr) },
        &cargo,
        dest_x,
        dest_y,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_can_equip(
    item_list_bytes: *const u8,
    item_ptr: *const u8,
    score_ptr: *const u8,
    pos: i32,
    class: i32,
    base_equip_ptr: *const u8,
    original_face: i32,
    has_soul_limit_skill: bool,
) -> i32 {
    if item_list_bytes.is_null() || item_ptr.is_null() || score_ptr.is_null() || base_equip_ptr.is_null() {
        return 0;
    }
    let score = decode_score_bytes(unsafe { &*score_ptr.cast::<[u8; 48]>() });
    let mut equip = [Item::empty(); MAX_EQUIP];
    for (s, c) in equip.iter_mut().zip(
        unsafe { slice::from_raw_parts(base_equip_ptr, MAX_EQUIP * 8) }
            .as_chunks::<8>()
            .0,
    ) {
        *s = Item::from_le_bytes(*c);
    }
    can_equip_raw(
        &unsafe { item_view(item_list_bytes) },
        &unsafe { read_item(item_ptr) },
        &score,
        pos,
        class,
        &equip,
        original_face,
        has_soul_limit_skill,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_can_equip_recv_res(
    item_list_bytes: *const u8,
    req_out6: *mut u8,
    item_ptr: *const u8,
    score_ptr: *const u8,
    pos: i32,
    class: i32,
    base_equip_ptr: *const u8,
    original_face: i32,
) -> i32 {
    if req_out6.is_null() {
        return 0;
    }
    if item_list_bytes.is_null() || item_ptr.is_null() || score_ptr.is_null() || base_equip_ptr.is_null() {
        unsafe { *req_out6.cast::<[u8; 6]>() = [0; 6] };
        return 0;
    }
    let score = decode_score_bytes(unsafe { &*score_ptr.cast::<[u8; 48]>() });
    let mut equip = [Item::empty(); MAX_EQUIP];
    for (s, c) in equip.iter_mut().zip(
        unsafe { slice::from_raw_parts(base_equip_ptr, MAX_EQUIP * 8) }
            .as_chunks::<8>()
            .0,
    ) {
        *s = Item::from_le_bytes(*c);
    }
    let mut req = EquipReq::default();
    let res = can_equip_recv_res_raw(
        &unsafe { item_view(item_list_bytes) },
        &mut req,
        &unsafe { read_item(item_ptr) },
        &score,
        pos,
        class,
        &equip,
        original_face,
    );
    // STRUCT_REQ field layout in Basedef.h: Class, Level, Str, Dex, Int, Con
    unsafe {
        *req_out6.cast::<[u8; 6]>() = [
            req.class_ok as u8,
            req.level_ok as u8,
            req.str_ok as u8,
            req.dex_ok as u8,
            req.int_ok as u8,
            req.con_ok as u8,
        ];
    }
    res
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_color(item_list_bytes: *const u8, item_ptr: *const u8) -> u32 {
    if item_ptr.is_null() || item_list_bytes.is_null() {
        return get_item_color_raw(&RawItemListView::new(&[]), None);
    }
    let it = unsafe { read_item(item_ptr) };
    get_item_color_raw(&unsafe { item_view(item_list_bytes) }, Some(&it))
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_color_count(color: u32) -> i32 {
    get_color_count(color)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_bonus_item_ability_nosanc(item_ptr: *const u8, ty: i8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_bonus_item_ability_nosanc(&unsafe { read_item(item_ptr) }, ty)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_bonus_item_ability(
    item_list_bytes: *const u8,
    item_ptr: *const u8,
    ty: i8,
) -> i32 {
    if item_list_bytes.is_null() || item_ptr.is_null() {
        return 0;
    }
    get_bonus_item_ability_src(
        &unsafe { item_view(item_list_bytes) },
        &unsafe { read_item(item_ptr) },
        ty,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_ability_nosanc(
    item_list_bytes: *const u8,
    item_ptr: *const u8,
    ty: i8,
) -> i32 {
    if item_list_bytes.is_null() || item_ptr.is_null() {
        return 0;
    }
    get_item_ability_nosanc_src(
        &unsafe { item_view(item_list_bytes) },
        &unsafe { read_item(item_ptr) },
        ty,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_get_option_color(n_pos: i32, param: u32, value: i32) -> u32 {
    get_option_color(n_pos, param, value)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_set_item_amount(item_ptr: *mut u8, amount: i32) {
    if item_ptr.is_null() {
        return;
    }
    let mut it = unsafe { read_item(item_ptr) };
    set_item_amount(&mut it, amount);
    unsafe { write_item(item_ptr, it) };
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_is_quest_stack_item(index: i16) -> i32 {
    is_quest_stack_item(index) as i32
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_mesh_index(item_list_bytes: *const u8, index: i16) -> i32 {
    if item_list_bytes.is_null() {
        return 0;
    }
    get_mesh_index_raw(&unsafe { item_view(item_list_bytes) }, index)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_can_refine(item_ptr: *const u8) -> bool {
    if item_ptr.is_null() {
        return false;
    }
    can_refine(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_has_sanc_add(effect: u8, value: u8) -> bool {
    has_sanc_add(BonusEffect { effect, value })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_sanc_eff_value(item_ptr: *const u8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_sanc_eff_value(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_item_sanc_success(item_ptr: *const u8) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_item_sanc_success(&unsafe { read_item(item_ptr) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_get_effect_value(item_ptr: *const u8, effect: i32) -> i32 {
    if item_ptr.is_null() {
        return 0;
    }
    get_effect_value(&unsafe { read_item(item_ptr) }, effect)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_change_or_add_effect_value(item_ptr: *mut u8, effect: i32, value: i32) {
    if item_ptr.is_null() {
        return;
    }
    let mut it = unsafe { read_item(item_ptr) };
    change_or_add_effect_value(&mut it, effect, value);
    unsafe { write_item(item_ptr, it) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_remove_effect(item_ptr: *mut u8, effect: i32) {
    if item_ptr.is_null() {
        return;
    }
    let mut it = unsafe { read_item(item_ptr) };
    remove_effect(&mut it, effect);
    unsafe { write_item(item_ptr, it) };
}
