//! C ABI FFI entrypoints for `MSG_CreateMob*` (`BigHp`, trade mannequin, guild/facing metadata)
//! and bounds-checked item/shop packet reducers (`SwapItem`, `CNFDropItem`, `CNFGetItem`,
//! `SendItem`, `ShopList`, `RMBShopList`, `Sell`) (`Wave 5 / Frente 1`, `legacy_compat = false`).

use std::slice;

use tmclient_common::types::Item;
use tmclient_scene::pkt_items::{
    SlotBank, compute_resale_price, normalize_shop_skill_5027_order, paginated_grid_coords, validate_slot_bank,
};
use tmclient_scene::pkt_wire::{
    apply_trade_mannequin_override, compute_boss_big_hp, resolve_guild_mark_meta, resolve_merchant_facing_radians,
};

/// Computes boss `(m_BigHp, m_MaxBigHp)` without signed 32-bit overflow (`legacy_compat = false`).
///
/// # Safety
/// `out_big_hp` and `out_max_big_hp` must be valid mutable `u32` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_compute_boss_big_hp(
    equip13: u16,
    score_hp: i16,
    score_max_hp: i16,
    out_big_hp: *mut u32,
    out_max_big_hp: *mut u32,
) {
    let (big, max_big) = compute_boss_big_hp(equip13, score_hp, score_max_hp, false);
    if !out_big_hp.is_null() {
        unsafe { *out_big_hp = big };
    }
    if !out_max_big_hp.is_null() {
        unsafe { *out_max_big_hp = max_big };
    }
}

/// Applies `MSG_CreateMobTrade` (`0x363`) mannequin transformation.
///
/// # Safety
/// Pointer arguments must reference valid `MSG_CreateMob` / `MSG_CreateMobTrade` arrays.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_apply_trade_mannequin(
    inout_equip16: *mut u16,
    inout_equip2_16: *mut u8,
    inout_affect32: *mut u16,
    inout_score_con: *mut i16,
    trade_desc24: *const u8,
) -> i32 {
    if inout_equip16.is_null()
        || inout_equip2_16.is_null()
        || inout_affect32.is_null()
        || inout_score_con.is_null()
        || trade_desc24.is_null()
    {
        return 0;
    }
    let applied = apply_trade_mannequin_override(
        unsafe { &mut *inout_equip16.cast::<[u16; 16]>() },
        unsafe { &mut *inout_equip2_16.cast::<[u8; 16]>() },
        unsafe { &mut *inout_affect32.cast::<[u16; 32]>() },
        unsafe { &mut *inout_score_con },
        unsafe { slice::from_raw_parts(trade_desc24, 24) },
    );
    i32::from(applied)
}

/// Resolves guild mark metadata (`nGuild, nSubGuild, nGuildChannel, sGuildIndex`) and facing angle.
///
/// # Safety
/// Out-pointers may be null if unused; non-null pointers must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_resolve_create_mob_meta(
    us_guild: u16,
    guild_level: u8,
    merchant_byte: u8,
    out_guild4: *mut i32,
    out_angle: *mut f32,
) -> i32 {
    if !out_angle.is_null() {
        unsafe { *out_angle = resolve_merchant_facing_radians(merchant_byte) };
    }
    if let Some((g, sg, ch, med)) = resolve_guild_mark_meta(us_guild, guild_level) {
        if !out_guild4.is_null() {
            let s = unsafe { slice::from_raw_parts_mut(out_guild4, 4) };
            s[0] = g;
            s[1] = sg;
            s[2] = ch;
            s[3] = i32::from(med);
        }
        1
    } else {
        0
    }
}

/// Validates `(bank_type, slot_pos)` against `Equip[16]`, `Carry[60]`, and `Cargo[120]`,
/// returning `1` (`Equip`), `2` (`Carry`), `3` (`Cargo`) and writing paginated `(page, cx, cy)`, or `0` on OOB.
///
/// # Safety
/// Optional `out_page`, `out_cx`, and `out_cy` pointers, if non-null, must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_validate_slot_bank(
    bank_type: i32,
    slot_pos: i32,
    out_page: *mut i32,
    out_cx: *mut i32,
    out_cy: *mut i32,
) -> i32 {
    let Some((bank, pos)) = validate_slot_bank(bank_type, slot_pos) else {
        return 0;
    };
    let (page, cx, cy) = paginated_grid_coords(bank, pos);
    if !out_page.is_null() {
        unsafe { *out_page = page as i32 };
    }
    if !out_cx.is_null() {
        unsafe { *out_cx = cx as i32 };
    }
    if !out_cy.is_null() {
        unsafe { *out_cy = cy as i32 };
    }
    match bank {
        SlotBank::Equip => 1,
        SlotBank::Carry => 2,
        SlotBank::Cargo => 3,
    }
}

/// Reorders SkillMaster shop skill `5027` in `List[27]` without reading/writing past index `26`.
///
/// # Safety
/// `inout_items27_bytes` must reference `27 * 8` mutable bytes (`STRUCT_ITEM List[27]`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_scene_normalize_shop_5027(inout_items27_bytes: *mut u8) {
    if inout_items27_bytes.is_null() {
        return;
    }
    let raw = unsafe { slice::from_raw_parts_mut(inout_items27_bytes, 27 * 8) };
    let mut items: [Item; 27] = core::array::from_fn(|i| {
        let mut b = [0u8; 8];
        b.copy_from_slice(&raw[i * 8..(i + 1) * 8]);
        Item::from_le_bytes(b)
    });
    normalize_shop_skill_5027_order(&mut items);
    for (i, it) in items.iter().enumerate() {
        raw[i * 8..(i + 1) * 8].copy_from_slice(&it.to_le_bytes());
    }
}

/// Computes NPC resale price (`TMFieldScene::OnPacketSell`).
#[unsafe(no_mangle)]
pub extern "C" fn tmclient_scene_compute_resale_price(base_price: i32) -> i32 {
    compute_resale_price(base_price)
}
