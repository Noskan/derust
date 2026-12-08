//! C ABI FFI tooltip (`SGridControl::MouseOver` / `UpdateCapsuleInfo`) and pickup highlight evaluators.

use std::slice;

use tmclient_common::assets::decode_mob_bytes;
use tmclient_common::basedef_help::{ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView};
use tmclient_common::types::MAX_ITEMLIST;
use tmclient_inventory::cp1252_fmt::MessageTableView;
use tmclient_inventory::grid_bits::{GridItemType, GridKind, InventoryGrid};
use tmclient_inventory::item_visual::GridItemVisual;
use tmclient_inventory::tooltip::{TooltipContext, evaluate_tooltip_hover};
use tmclient_inventory::tooltip_special::{CapsuleInfo, TooltipPanel};
use tmclient_inventory::volatile_rules::evaluate_pickup_hover;

use crate::common_item_ffi::read_item;
use crate::table_cache::{with_cached_items, with_cached_spells};

/// C-compatible 15-line tooltip snapshot (`desc_name` + `14` `param_texts`) + generated side-effect packet.
#[repr(C)]
pub struct TmTooltipOutputC {
    pub name_color: u32,
    pub name_text: [u8; 160],
    pub param_colors: [u32; 14],
    pub param_texts: [[u8; 160]; 14],
    pub nightmare_time: u32,
    pub last_nightmare_time: u32,
    pub nightmare_hms: [u16; 3],
    pub pad0: u16,
    pub out_pkt_len: i32,
    pub out_pkt_bytes: [u8; 160],
}

/// Evaluates `TMC_CURSOR_PICKUP` drag-over highlight color (`SGrid_Tooltip.cpp:49-163`).
///
/// # Safety
/// Non-null pointers must reference valid `STRUCT_ITEM` (`8`B), `STRUCT_MOB` (`1024`B), and `g_pItemList` buffers.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_evaluate_pickup_hover_raw(
    control_id: u32,
    rows: i32,
    cols: i32,
    item_type: i32,
    grid_kind: i32,
    cell_x: i32,
    cell_y: i32,
    dst_item_ptr: *const u8,
    drag_item_ptr: *const u8,
    drag_w: i32,
    drag_h: i32,
    drag_src_type: i16,
    drag_src_pos: i16,
    mob_ptr: *const u8,
    original_face: i32,
    item_list_bytes: *const u8,
    out_enable_color: *mut u32,
) -> i32 {
    if drag_item_ptr.is_null() || mob_ptr.is_null() || item_list_bytes.is_null() {
        return 2;
    }
    let eff_rows = rows.max(1);
    let eff_cols = cols.max(1);
    if cell_x < 0 || cell_x >= eff_cols || cell_y < 0 || cell_y >= eff_rows {
        if !out_enable_color.is_null() {
            unsafe { *out_enable_color = 0 };
        }
        return 2;
    }
    let mut grid = InventoryGrid::new(
        control_id,
        eff_rows,
        eff_cols,
        GridItemType::from_i32(item_type),
        GridKind::from_i32(grid_kind),
    );
    if !dst_item_ptr.is_null() {
        let dit = unsafe { read_item(dst_item_ptr) };
        let vis = GridItemVisual {
            cell_w: 1,
            cell_h: 1,
            ..GridItemVisual::default()
        };
        grid.add_item(dit, vis, cell_x, cell_y);
    }
    let drag = unsafe { read_item(drag_item_ptr) };
    let mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    let ret = unsafe {
        with_cached_items(item_list_bytes, |items, _soa| {
            evaluate_pickup_hover(
                &mut grid,
                cell_x,
                cell_y,
                &drag,
                drag_w,
                drag_h,
                drag_src_type,
                drag_src_pos,
                &mob,
                original_face,
                items,
            )
        })
    };
    if !out_enable_color.is_null() {
        unsafe { *out_enable_color = grid.enable_color };
    }
    ret
}

/// Evaluates the full 14-line `SGridControl::MouseOver` tooltip in zero-UB Safe Rust (fixing Bugs #6 & #7).
///
/// # Safety
/// All table and output pointers must reference valid client buffers.
#[allow(clippy::too_many_arguments)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_evaluate_tooltip_raw(
    control_id: u32,
    grid_kind: i32,
    trade_money: i32,
    hovered_item_ptr: *const u8,
    pt_in_rect: bool,
    mob_ptr: *const u8,
    original_face: i32,
    skill_bonus: i16,
    tax: i32,
    is_mp: i32,
    is_undo_shoplist: bool,
    event_coupon_open: bool,
    repurchase10_ptr: *const i16,
    server_time: u32,
    weather: i32,
    human_x: f32,
    human_y: f32,
    my_human_id: u16,
    char_id: u32,
    weapon_damage: i32,
    item_list_bytes: *const u8,
    spell_bytes: *const u8,
    item_help_bytes: *const u8,
    mix_help_bytes: *const u8,
    capsules12_bytes: *const u8,
    messages_256k: *const u8,
    inout_out: *mut TmTooltipOutputC,
) -> i32 {
    if mob_ptr.is_null()
        || item_list_bytes.is_null()
        || spell_bytes.is_null()
        || messages_256k.is_null()
        || inout_out.is_null()
    {
        return 0;
    }
    let out = unsafe { &mut *inout_out };
    out.out_pkt_len = 0;

    let mut grid = InventoryGrid::new(control_id, 1, 1, GridItemType::None, GridKind::from_i32(grid_kind));
    grid.trade_money = trade_money;
    if !hovered_item_ptr.is_null() {
        let hit = unsafe { read_item(hovered_item_ptr) };
        grid.add_item(
            hit,
            GridItemVisual {
                cell_w: 1,
                cell_h: 1,
                ..GridItemVisual::default()
            },
            0,
            0,
        );
    }

    let mob = decode_mob_bytes(unsafe { &*mob_ptr.cast::<[u8; 1024]>() }).unwrap_or_default();
    let mut rep = [0i16; 10];
    if !repurchase10_ptr.is_null() {
        rep.copy_from_slice(unsafe { slice::from_raw_parts(repurchase10_ptr, 10) });
    }
    let mut caps = [CapsuleInfo::default(); 12];
    if !capsules12_bytes.is_null() {
        // sizeof(MSG_CAPSULEINFO) == 56: Header(0..12), CIndex(12..16), Class(16..18),
        // Level(18..20), sStr..sCon(20..28), Mastery[4](28..36), skill[9](36..54), Quest(54..56).
        const CAPSULE_STRIDE: usize = 56;
        let craw = unsafe { slice::from_raw_parts(capsules12_bytes, 12 * CAPSULE_STRIDE) };
        for (i, dst) in caps.iter_mut().enumerate() {
            let b = &craw[i * CAPSULE_STRIDE..(i + 1) * CAPSULE_STRIDE];
            dst.c_index = u32::from_le_bytes([b[12], b[13], b[14], b[15]]);
            dst.class = i16::from_le_bytes([b[16], b[17]]);
            dst.level = i16::from_le_bytes([b[18], b[19]]);
            dst.s_str = i16::from_le_bytes([b[20], b[21]]);
            dst.s_int = i16::from_le_bytes([b[22], b[23]]);
            dst.s_dex = i16::from_le_bytes([b[24], b[25]]);
            dst.s_con = i16::from_le_bytes([b[26], b[27]]);
            for (s, slot) in dst.skill.iter_mut().enumerate() {
                *slot = i16::from_le_bytes([b[36 + s * 2], b[37 + s * 2]]);
            }
            dst.quest = i16::from_le_bytes([b[54], b[55]]);
        }
    }

    let ih_slice = if item_help_bytes.is_null() {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(item_help_bytes, MAX_ITEMLIST * ITEMHELP_ENTRY_BYTES) }
    };
    let mh_slice = if mix_help_bytes.is_null() {
        &[][..]
    } else {
        unsafe { slice::from_raw_parts(mix_help_bytes, 11_500 * MIXHELP_ENTRY_BYTES) }
    };
    let msgs = MessageTableView::new(unsafe { slice::from_raw_parts(messages_256k, 256_000) });
    let mut panel = TooltipPanel {
        nightmare_time: out.nightmare_time,
        last_nightmare_time: out.last_nightmare_time,
        nightmare_hms: out.nightmare_hms,
        ..TooltipPanel::default()
    };
    let mut pkts = Vec::new();
    let ret = unsafe {
        with_cached_items(item_list_bytes, |items, soa| {
            with_cached_spells(spell_bytes, |spells| {
                let ctx = TooltipContext {
                    mob: &mob,
                    original_face,
                    skill_bonus,
                    tax,
                    is_mp,
                    is_undo_shoplist,
                    event_coupon_open,
                    repurchase_indices: rep,
                    server_time,
                    weather,
                    human_pos: [human_x, human_y],
                    my_human_id,
                    char_id: char_id as u16,
                    weapon_damage,
                    need_update: true,
                    items,
                    item_soa: Some(soa),
                    spells,
                    item_help: RawItemHelpView::new(ih_slice),
                    mix_help: RawMixHelpView::new(mh_slice),
                    capsules: &caps,
                    msgs,
                };
                evaluate_tooltip_hover(&mut panel, &mut grid, 0, 0, pt_in_rect, &ctx, &mut pkts)
            })
        })
    };
    out.name_color = panel.name.color;
    out.name_text = *panel.name.text.as_c_buf();
    for i in 0..14 {
        out.param_colors[i] = panel.params[i].color;
        out.param_texts[i] = *panel.params[i].text.as_c_buf();
    }
    out.nightmare_time = panel.nightmare_time;
    out.last_nightmare_time = panel.last_nightmare_time;
    out.nightmare_hms = panel.nightmare_hms;
    if let Some(first_pkt) = pkts.first()
        && first_pkt.len() <= out.out_pkt_bytes.len()
    {
        out.out_pkt_bytes[..first_pkt.len()].copy_from_slice(first_pkt);
        out.out_pkt_len = first_pkt.len() as i32;
    }
    ret
}
