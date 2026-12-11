//! Cursor item drag-and-drop controller, volatile cell hover highlighter (green valid / yellow
//! volatile `MSG_UseItem` / red blocked), `Ctrl+Right-Click` auto-equip/unequip (including page-3
//! & negative slot fixes), `Shift+Click` stack split hook, quickslot/belt assignment, and wire
//! packet emission (`0x0376`, `0x0373`, `0x0378`, `0x0379`, `0x037A`, `0x0272`, `0x02E5`).

#![forbid(unsafe_code)]

#[rustfmt::skip]
use tmclient_common::{basedef_help::RawMixHelpView, combat::is_skill, effects::{EF_GRID, EF_POS, EF_REFLEVEL, EF_VOLATILE, EF_WTYPE}, item_ability::get_item_ability, item_sanc::{get_item_amount, get_item_sanc}, types::{Item, ItemListEntry, MAX_ITEMLIST, Mob}};
#[rustfmt::skip]
pub use tmclient_inventory::wire_packets::{OPCODE_BUY, OPCODE_SELL, OPCODE_SET_SHORT_SKILL, OPCODE_SWAP_ITEM, OPCODE_USE_ITEM, encode_msg_buy, encode_msg_sell, encode_msg_set_short_skill, encode_msg_swap_item, encode_msg_use_item, write_msg_header};
#[rustfmt::skip]
use tmclient_inventory::{grid_bits::{GridItemType, GridKind, InventoryGrid, check_pos, check_type}, item_visual::{GridItemVisual, resolve_grid_item_visual}, trade_packets::{BuyAction, delete_selected_short_skill, plan_automove, plan_buy_item, plan_ctrl_right_click_equip}, volatile_rules::{ENABLE_COLOR_BLUE, ENABLE_COLOR_GREEN, can_change_item_check, check_item_right_click, evaluate_pickup_hover, is_quickslot_eligible, is_shift_splittable}};
use tmclient_ui::msgbox_dispatch::SellItemSlot;

use super::grids_view::{DraggedCursorOverlay, FieldGridsManager, GridContainerId};

/// Client-to-server `MSG_DropItem` (`0x0272`, `32B`), `MSG_SplitItem` (`0x02E5`, `24B`),
/// and `MSG_ReqBuy` (`0x0398`, `36B`) opcodes.
pub const OPCODE_DROP_ITEM: u16 = 0x0272;
pub const OPCODE_SPLIT_ITEM: u16 = 0x02E5;
pub const OPCODE_REQ_BUY: u16 = 0x0398;

/// Encodes a wire-exact 36-byte `MSG_ReqBuy` (`0x0398`, `Basedef.h:1050-1058`, `D6-06`) packet for AutoTrade purchases.
#[must_use]
#[rustfmt::skip]
pub fn encode_msg_req_buy(sender_id: u16, pos: i32, target_id: u16, price: i32, tax: i32, item: &Item, tick: u32) -> [u8; 36] {
    let mut b = [0_u8; 36];
    write_msg_header(&mut b, 36, OPCODE_REQ_BUY, sender_id);
    b[8..12].copy_from_slice(&tick.to_le_bytes());
    b[12..16].copy_from_slice(&pos.to_le_bytes());
    b[16..18].copy_from_slice(&target_id.to_le_bytes());
    b[20..24].copy_from_slice(&price.to_le_bytes());
    b[24..28].copy_from_slice(&tax.to_le_bytes());
    b[28..36].copy_from_slice(&item.to_le_bytes());
    b
}
/// Hover highlight overlay colors: valid green, volatile `MSG_UseItem` yellow, and blocked red.
pub const HIGHLIGHT_VALID_GREEN: u32 = 0x5500_FF00;
pub const HIGHLIGHT_VOLATILE_YELLOW: u32 = 0x55FF_DD00;
pub const HIGHLIGHT_BLOCKED_RED: u32 = 0x55FF_0000;

/// Encodes a wire-exact 32-byte `MSG_DropItem` (`0x0272`) packet.
#[must_use]
#[rustfmt::skip]
pub fn encode_msg_drop_item(sender_id: u16, (st, sp): (i32, i32), rot: i32, xy: [u16; 2], item_id: u16, tick: u32) -> [u8; 32] {
    let mut b = [0_u8; 32];
    write_msg_header(&mut b, 32, OPCODE_DROP_ITEM, sender_id);
    for (off, v) in [(8, tick as i32), (12, st), (16, sp), (20, rot)] { b[off..off + 4].copy_from_slice(&v.to_le_bytes()); }
    for (off, v) in [(24, xy[0]), (26, xy[1]), (28, item_id)] { b[off..off + 2].copy_from_slice(&v.to_le_bytes()); }
    b
}

/// Encodes a wire-exact 24-byte `MSG_SplitItem` (`0x02E5`, `MSG_STANDARDPARM3`) packet.
#[must_use]
#[rustfmt::skip]
pub fn encode_msg_split_item(sender_id: u16, carry_pos: i32, item_index: i32, amount: i32) -> [u8; 24] {
    let mut b = [0_u8; 24];
    write_msg_header(&mut b, 24, OPCODE_SPLIT_ITEM, sender_id);
    for (off, v) in [(12, carry_pos), (16, item_index), (20, amount)] { b[off..off + 4].copy_from_slice(&v.to_le_bytes()); }
    b
}

/// Visual hover classification for a dragged item over a target grid cell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HoverHighlight {
    #[default]
    None,
    ValidGreen,
    VolatileYellow,
    BlockedRed,
}

impl HoverHighlight {
    /// Translucent `0xAARRGGBB` cell tint corresponding to this highlight state.
    #[must_use]
    pub const fn color_argb(self) -> u32 {
        match self {
            Self::None => 0,
            Self::ValidGreen => HIGHLIGHT_VALID_GREEN,
            Self::VolatileYellow => HIGHLIGHT_VOLATILE_YELLOW,
            Self::BlockedRed => HIGHLIGHT_BLOCKED_RED,
        }
    }
}

/// Cursor-attached item payload captured when dragging begins.
#[derive(Debug, Clone, Copy)]
pub struct DraggedGridItem {
    pub item: Item,
    pub visual: GridItemVisual,
    pub origin: GridContainerId,
    pub origin_cell: [i32; 2],
    pub origin_control_id: u32,
    pub src_coords: (i16, i16),
    pub src_grid_kind: GridKind,
}

/// Active `Shift+Left-Click` stack split request awaiting quantity confirmation (`InputCoin` mode `12`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PendingSplitRequest {
    pub container: GridContainerId,
    pub cell_xy: [i32; 2],
    pub carry_pos: i32,
    pub item_index: i16,
    pub max_amount: i32,
}

/// Borrowed gameplay context passed into [`DragTradeController`] interaction methods.
#[rustfmt::skip]
pub struct DragTradeEnv<'a> {
    pub mob: &'a Mob, pub original_face: i32, pub char_id: u16, pub my_human_id: u16, pub cargo_id: u16,
    pub shop_target: u16, pub is_undo_shoplist: bool, pub world_xy: [u16; 2], pub now_ms: u32,
    pub items: &'a [ItemListEntry], pub mix_help: RawMixHelpView<'a>,
}

fn grid_slot_coords(g: &InventoryGrid, cx: i32, cy: i32) -> (i16, i16) {
    let (stype, base) = (check_type(g.item_type, g.grid_kind), check_pos(g.item_type));
    let mut spos = if base == -1 { cx + 5 * cy } else { i32::from(base) };
    if (67072..=67075).contains(&g.control_id) {
        spos += 15 * ((g.control_id - 67072) as i32);
    } else if (67328..=67330).contains(&g.control_id) {
        spos += 40 * ((g.control_id - 67328) as i32);
    }
    (stype, spos as i16)
}

const fn is_quickslot_kind(k: GridKind) -> bool {
    matches!(k as i32, 18..=22)
}

/// Evaluates whether dropping `dragged` onto `tg` at `(cx, cy)` triggers a volatile `MSG_UseItem`.
#[must_use]
#[rustfmt::skip]
pub fn is_volatile_use_drop(tg: &InventoryGrid, (cx, cy): (i32, i32), dragged: &Item, items: &[ItemListEntry]) -> bool {
    let Some(dst) = tg.get_item(cx, cy) else { return false };
    let (sv, dv) = (get_item_ability(items, dragged, EF_VOLATILE), get_item_ability(items, &dst.item, EF_VOLATILE));
    let (dtype, sanc, uidx) = (check_type(tg.item_type, tg.grid_kind), get_item_sanc(&dst.item), dst.item.index.max(0) as usize);
    let (grade, uniq) = items.get(uidx).filter(|_| uidx < MAX_ITEMLIST).map_or((0, 0), |e| (i32::from(e.grade), i32::from(e.unique)));
    let (it, armor5) = (tg.item_type, matches!(tg.item_type as i32, 2 | 4 | 8 | 16 | 32));
    let anct_wep = (5..=8).contains(&grade) && (it == GridItemType::Left || (it == GridItemType::Right && uniq == 51));
    match dtype {
        0 if dv == 0 => ((4..=6).contains(&sv) || (90..95).contains(&sv) || matches!(sv, 9 | 15 | 16 | 179 | 196))
            || ((180..=183).contains(&sv) && ((sanc > 9 && (armor5 || uniq == 51)) || anct_wep))
            || ((sv == 186 || (239..=240).contains(&sv)) && (armor5 || (it == GridItemType::Right && get_item_ability(items, &dst.item, EF_WTYPE) <= 0)))
            || ((235..=238).contains(&sv) && ((sanc >= 11 && ((armor5 && it != GridItemType::Helm) || uniq == 51)) || anct_wep)),
        1 if matches!(sv, 4 | 5) && dv == 0 => get_item_ability(items, &dst.item, EF_POS) > 0 && sanc < 9,
        1 if sv == 190 && dv == 0 && matches!(get_item_ability(items, &dst.item, EF_POS), 2 | 4 | 8 | 16 | 32) => {
            (i32::from(dragged.index) - 4016) % 5 + 1 == get_item_ability(items, &dst.item, EF_REFLEVEL) && sanc < 10
        }
        1 => (sv == 241 && dv == 16) || dragged.index == 3465,
        _ => false,
    }
}

/// Stateful field cursor drag-and-drop, trade, quickslot, split, and volatile upgrade controller.
#[derive(Debug, Default)]
pub struct DragTradeController {
    pub dragged: Option<DraggedGridItem>,
    pub hover: Option<(GridContainerId, i32, i32, HoverHighlight)>,
    pub pending_split: Option<PendingSplitRequest>,
    pub pending_sell_msgbox: Option<SellItemSlot>,
    pub pending_trash_msgbox: Option<SellItemSlot>,
    pub pending_trade_bind: Option<(usize, Item, i8)>,
    pub pending_autotrade_bind: Option<(usize, Item, i8)>,
    pub pending_combine_bind: Option<(bool, usize, Item, i8)>,
    pub pending_mix_or_mission_bind: Option<(bool, usize, Item, i8)>,
    pub cancel_debuff: bool,
    pub consumed_carry_slots: Vec<usize>,
    pub short_skills: [i8; 20],
    pub last_use_item_ms: Option<u32>,
    pub last_buy_ms: Option<u32>,
    outbound_packets: Vec<Vec<u8>>,
}

impl DragTradeController {
    /// Creates an idle drag-and-drop controller with empty `short_skills` (`-1`).
    #[must_use]
    pub fn new() -> Self {
        Self {
            short_skills: [-1_i8; 20],
            ..Self::default()
        }
    }

    /// Synchronizes the 20-slot skill bar from [`crate::scenes::EnteredFieldState::short_skill`].
    pub fn sync_short_skills(&mut self, raw: &[u8; 20]) {
        self.short_skills
            .iter_mut()
            .zip(raw.iter())
            .for_each(|(d, &s)| *d = s as i8);
    }

    /// Drains all wire packets queued by recent drag/trade/click operations.
    pub fn take_outbound_packets(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.outbound_packets)
    }

    /// Builds the [`DraggedCursorOverlay`] rendered by [`FieldGridsManager::emit_frame`].
    #[must_use]
    #[rustfmt::skip]
    pub fn cursor_overlay(&self, cursor_xy: [f32; 2]) -> Option<DraggedCursorOverlay> {
        let d = self.dragged?;
        let wh = [d.visual.cell_w.max(1), d.visual.cell_h.max(1)];
        let hover_highlight = self.hover.map(|(cid, cx, cy, hl)| (cid, cx, cy, wh, hl.color_argb()));
        Some(DraggedCursorOverlay { cursor_visual: d.visual, cursor_xy, hover_highlight })
    }

    /// Attaches the item at `(cid, cx, cy)` to the cursor (`TMC_CURSOR_PICKUP`).
    #[rustfmt::skip]
    pub fn begin_drag(&mut self, grids: &FieldGridsManager, cid: GridContainerId, (cx, cy): (i32, i32)) -> bool {
        if matches!(cid, GridContainerId::CarryPage(p) if !grids.is_carry_page_unlocked(p)) { return false; }
        let Some(g) = grids.grid(cid).filter(|g| !matches!(
            g.grid_kind,
            GridKind::Shop | GridKind::SkillMaster | GridKind::TradeOp | GridKind::TradeNone | GridKind::Delete | GridKind::ItemMixResult
        )) else { return false };
        let Some(pl) = g.get_item(cx, cy).filter(|p| p.dw_color != 0xFFFF_0000) else { return false };
        self.dragged = Some(DraggedGridItem {
            item: pl.item,
            visual: pl.visual,
            origin: cid,
            origin_cell: [pl.cell_x, pl.cell_y],
            origin_control_id: g.control_id,
            src_coords: grid_slot_coords(g, pl.cell_x, pl.cell_y),
            src_grid_kind: g.grid_kind,
        });
        true
    }

    /// Detaches any cursor-held item without emitting a packet.
    pub fn cancel_drag(&mut self) {
        (self.dragged, self.hover) = (None, None);
    }

    /// Updates volatile/move cell highlight state for the currently dragged item.
    #[rustfmt::skip]
    pub fn update_hover(&mut self, grids: &mut FieldGridsManager, target: Option<(GridContainerId, i32, i32)>, env: &DragTradeEnv<'_>) -> HoverHighlight {
        let (Some(d), Some((cid, cx, cy))) = (self.dragged, target) else { self.hover = None; return HoverHighlight::None; };
        if matches!(cid, GridContainerId::CarryPage(p) if !grids.is_carry_page_unlocked(p)) {
            self.hover = Some((cid, cx, cy, HoverHighlight::BlockedRed));
            return HoverHighlight::BlockedRed;
        }
        let Some(g) = grids.grid_mut(cid) else { return HoverHighlight::None };
        let ((cw, ch), (st, sp)) = ((d.visual.cell_w, d.visual.cell_h), d.src_coords);
        let _ = evaluate_pickup_hover(g, cx, cy, &d.item, cw, ch, st, sp, env.mob, env.original_face, env.items);
        let fits_bounds = g.grid_kind.is_single_slot_container(g.item_type) || g.grid_kind == GridKind::Shop || (cx + cw <= g.cols && cy + ch <= g.rows);
        // `D6-09`: verify multi-cell footprint occupancy (ignoring self when moving within the same grid).
        let multi_cell_clear = if g.grid_kind.is_single_slot_container(g.item_type) || g.grid_kind == GridKind::Shop || (cw <= 1 && ch <= 1) {
            true
        } else {
            let mut blockers = 0_usize;
            for item in &g.items {
                if d.origin == cid && [item.cell_x, item.cell_y] == d.origin_cell {
                    continue;
                }
                let ix0 = item.cell_x;
                let iy0 = item.cell_y;
                let ix1 = ix0 + item.visual.cell_w.max(1);
                let iy1 = iy0 + item.visual.cell_h.max(1);
                if cx < ix1 && cx + cw > ix0 && cy < iy1 && cy + ch > iy0 {
                    blockers += 1;
                }
            }
            blockers == 0
        };
        let fits = fits_bounds && multi_cell_clear;
        let hl = if cx < 0 || cy < 0 || cx >= g.cols || cy >= g.rows { HoverHighlight::BlockedRed }
            else if g.grid_kind == GridKind::SkillBelt { if is_skill(i32::from(d.item.index)) == 1 { HoverHighlight::ValidGreen } else { HoverHighlight::BlockedRed } }
            else if is_quickslot_kind(g.grid_kind) { if is_quickslot_eligible(d.item.index, get_item_ability(env.items, &d.item, EF_GRID)) { HoverHighlight::ValidGreen } else { HoverHighlight::BlockedRed } }
            else if g.grid_kind == GridKind::TradeMy2 { if st == 2 && (0..120).contains(&sp) { HoverHighlight::ValidGreen } else { HoverHighlight::BlockedRed } }
            else if matches!(g.grid_kind, GridKind::Delete | GridKind::TradeMy | GridKind::ItemMix | GridKind::ItemMix4) { if st == 1 { HoverHighlight::ValidGreen } else { HoverHighlight::BlockedRed } }
            else if d.src_grid_kind != GridKind::Cargo && is_volatile_use_drop(g, (cx, cy), &d.item, env.items) { g.enable_color = ENABLE_COLOR_GREEN; HoverHighlight::VolatileYellow }
            else if g.enable_color == ENABLE_COLOR_GREEN { HoverHighlight::VolatileYellow }
            else if g.enable_color == ENABLE_COLOR_BLUE && fits { HoverHighlight::ValidGreen }
            else { HoverHighlight::BlockedRed };
        self.hover = Some((cid, cx, cy, hl));
        hl
    }

    /// Drops the cursor-held item onto `(target_id, cx, cy)`, emitting the appropriate wire packet.
    #[rustfmt::skip]
    pub fn drop_on_grid(&mut self, grids: &mut FieldGridsManager, target_id: GridContainerId, (cx, cy): (i32, i32), ctrl_held: bool, env: &DragTradeEnv<'_>) -> bool {
        let Some(d) = self.dragged else { return false };
        let (hl, (st, sp), icons) = (self.update_hover(grids, Some((target_id, cx, cy)), env), d.src_coords, grids.item_icons.clone());
        let Some(tg) = grids.grid_mut(target_id) else { return false };
        if tg.grid_kind == GridKind::SkillBelt {
            if is_skill(i32::from(d.item.index)) != 1 || !(0..10).contains(&cx) { return false; }
            let seg = if tg.control_id == 65645 { 10 } else { 0 };
            let _ = tg.pickup_item(cx, 0);
            tg.add_item(d.item, resolve_grid_item_visual(&d.item, env.items, &icons, env.mix_help), cx, 0);
            let sk_byte = env.items.get(d.item.index as usize).map_or(-1, |e| {
                if e.index_texture > 0 || d.item.index == 5000 {
                    e.index_texture as i8
                } else if d.item.index >= 5400 {
                    (d.item.index - 5295) as i8
                } else {
                    (d.item.index - 5000) as i8
                }
            });
            self.short_skills[seg + (cx as usize)] = sk_byte;
            self.outbound_packets.push(encode_msg_set_short_skill(env.my_human_id, env.mob.class, &self.short_skills).to_vec());
            self.cancel_drag();
            return true;
        }
        if is_quickslot_kind(tg.grid_kind) {
            if !is_quickslot_eligible(d.item.index, get_item_ability(env.items, &d.item, EF_GRID)) { return false; }
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.cancel_drag();
            return true;
        }
        if tg.grid_kind == GridKind::Shop {
            if ctrl_held {
                self.outbound_packets.push(encode_msg_sell(env.my_human_id, (tg.merchant_id & 0xFFFF) as u16, st, sp).to_vec());
            } else {
                self.pending_sell_msgbox = Some(SellItemSlot {
                    item_s_index: d.item.index,
                    cell_x: d.origin_cell[0],
                    cell_y: d.origin_cell[1],
                    grid_control_id: d.origin_control_id,
                    check_type: st,
                    check_pos: if st == 0 { sp } else { -1 },
                });
            }
            self.cancel_drag();
            return true;
        }
        if tg.grid_kind == GridKind::Delete {
            if st == 1 {
                self.pending_trash_msgbox = Some(SellItemSlot {
                    item_s_index: d.item.index,
                    cell_x: d.origin_cell[0],
                    cell_y: d.origin_cell[1],
                    grid_control_id: d.origin_control_id,
                    check_type: st,
                    check_pos: sp,
                });
            }
            self.cancel_drag();
            return st == 1;
        }
        if let GridContainerId::TradeMy(slot) = target_id && st == 1 && (0..60).contains(&sp) {
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.pending_trade_bind = Some((slot, d.item, sp as i8));
            self.cancel_drag();
            return true;
        }
        if let GridContainerId::AutoTrade(slot) = target_id && st == 2 && (0..120).contains(&sp) {
            // `D6-06`: AutoTrade storefront binds Cargo (`0..120`), NOT Carry!
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.pending_autotrade_bind = Some((slot, d.item, sp as i8));
            self.cancel_drag();
            return true;
        }
        if let GridContainerId::MrMixNeed(slot) = target_id && st == 1 && (0..60).contains(&sp) {
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.pending_mix_or_mission_bind = Some((false, slot, d.item, sp as i8));
            self.cancel_drag();
            return true;
        }
        if let GridContainerId::MissionSlot(slot) = target_id && st == 1 && (0..60).contains(&sp) {
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.pending_mix_or_mission_bind = Some((true, slot, d.item, sp as i8));
            self.cancel_drag();
            return true;
        }
        if let GridContainerId::CombineSlot(slot) = target_id && st == 1 && (0..60).contains(&sp) {
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.pending_combine_bind = Some((false, slot, d.item, sp as i8));
            self.cancel_drag();
            return true;
        }
        if let GridContainerId::Combine4(slot) = target_id && st == 1 && (0..60).contains(&sp) {
            tg.empty();
            tg.add_item(d.item, d.visual, 0, 0);
            self.pending_combine_bind = Some((true, slot, d.item, sp as i8));
            self.cancel_drag();
            return true;
        }
        if hl == HoverHighlight::VolatileYellow {
            if self.last_use_item_ms.is_some_and(|t| env.now_ms.wrapping_sub(t) < 200) { return false; }
            let Some(dst) = tg.get_item(cx, cy).copied() else { return false };
            let (dt, dp) = grid_slot_coords(tg, dst.cell_x, dst.cell_y);
            self.outbound_packets.push(encode_msg_use_item(env.char_id, i32::from(st), i32::from(sp), i32::from(dt), i32::from(dp), 0, 0, 0).to_vec());
            if st == 1 && (0..60).contains(&sp) {
                self.consumed_carry_slots.push(sp as usize);
            }
            self.last_use_item_ms = Some(env.now_ms);
            self.cancel_drag();
            return true;
        }
        if hl != HoverHighlight::ValidGreen || !can_change_item_check(tg, &d.item, st, sp, env.mob, env.original_face, env.items) { return false; }
        let (dt, dp) = grid_slot_coords(tg, cx, cy);
        if (dt, dp) != (st, sp) { self.outbound_packets.push(encode_msg_swap_item(env.char_id, dt as i8, dp as i8, st as i8, sp as i8, env.cargo_id).to_vec()); }
        self.cancel_drag();
        true
    }

    /// Drops the cursor-held carry item onto world ground tile `grid_xy`, emitting `MSG_DropItem` (`0x0272`).
    /// Rejects equipped items (`sour_type == 0`, `D6-10`) because `TMSrv` only accepts Carry drops.
    #[rustfmt::skip]
    pub fn drop_to_ground(&mut self, grids: &FieldGridsManager, grid_xy: [u16; 2], rot: i32, env: &DragTradeEnv<'_>) -> bool {
        let Some(d) = self.dragged.filter(|d| d.src_coords.0 == 1 && (0..60).contains(&d.src_coords.1)) else { return false };
        if matches!(d.origin, GridContainerId::CarryPage(p) if !grids.is_carry_page_unlocked(p)) { return false; }
        let (st, sp) = (i32::from(d.src_coords.0), i32::from(d.src_coords.1));
        self.outbound_packets.push(encode_msg_drop_item(env.my_human_id, (st, sp), rot, grid_xy, d.item.index.max(0) as u16, env.now_ms).to_vec());
        self.cancel_drag();
        true
    }

    /// Plans and queues an NPC shop purchase (`MSG_Buy` `0x0379`) with 500ms repeat guard,
    /// masking locked Bags 3–4 so purchases never target locked carry pages (`>= 30`).
    #[rustfmt::skip]
    pub fn buy_from_shop(&mut self, grids: &FieldGridsManager, (cx, cy): (i32, i32), env: &DragTradeEnv<'_>) -> BuyAction {
        if self.last_buy_ms.is_some_and(|t| env.now_ms.wrapping_sub(t) < 500) { return BuyAction::NoOp; }
        let pages = unlocked_carry_pages(grids);
        let act = plan_buy_item(&grids.shop_grid, cx, cy, grids.active_carry_page, &pages, env.my_human_id, env.is_undo_shoplist, env.shop_target, env.items, false);
        if let BuyAction::SendPacket(ref pkt) = act { (self.last_buy_ms, _) = (Some(env.now_ms), self.outbound_packets.push(pkt.clone())); }
        act
    }

    /// Handles right-click (`Ctrl+Right-Click` auto-equip/unequip across unlocked pages, or `MSG_UseItem`).
    #[rustfmt::skip]
    pub fn on_right_click(&mut self, grids: &FieldGridsManager, cid: GridContainerId, (cx, cy): (i32, i32), ctrl_held: bool, env: &DragTradeEnv<'_>) -> bool {
        if matches!(cid, GridContainerId::CarryPage(p) if !grids.is_carry_page_unlocked(p)) { return false; }
        let Some(sg) = grids.grid(cid) else { return false };
        if ctrl_held {
            let pages = unlocked_carry_pages(grids);
            let pkt = plan_ctrl_right_click_equip(sg, cx, cy, grids.active_carry_page, &pages, env.mob, env.original_face, env.mob.equip[6].index, env.mob.equip[7].index, env.char_id, env.cargo_id, env.items, false);
            return pkt.inspect(|p| self.outbound_packets.push(p.to_vec())).is_some();
        }
        if check_type(sg.item_type, sg.grid_kind) != 1 || self.last_use_item_ms.is_some_and(|t| env.now_ms.wrapping_sub(t) < 200) { return false; }
        let Some(pl) = sg.get_item(cx, cy).filter(|p| check_item_right_click(get_item_ability(env.items, &p.item, EF_VOLATILE), p.item.index) == 1) else { return false };
        let pos32 = i32::from(grid_slot_coords(sg, pl.cell_x, pl.cell_y).1);
        self.use_carry_item_at(pos32, &pl.item, env)
    }

    /// Emits a wire-exact `MSG_UseItem` (`0x0373`, `36B`) for carry slot `carry_pos`, setting
    /// `(dest_type = 0, dest_pos = 14)` for mount feed (`EF_VOLATILE == 15`) and `(0, 0)` otherwise
    /// (`TMFieldScene_Input.cpp:1347-1365`), and queues optimistic local consumption.
    pub fn use_carry_item_at(&mut self, carry_pos: i32, item: &Item, env: &DragTradeEnv<'_>) -> bool {
        // `D4-10`: `affect_flags.cancel != 0` blocks potion/consumable usage.
        if self.cancel_debuff {
            return false;
        }
        if !(0..60).contains(&carry_pos) || self.last_use_item_ms.is_some_and(|t| env.now_ms.wrapping_sub(t) < 200) {
            return false;
        }
        let vol = get_item_ability(env.items, item, EF_VOLATILE);
        let (dest_type, dest_pos) = if vol == 15 { (0, 14) } else { (0, 0) };
        self.outbound_packets.push(
            encode_msg_use_item(
                env.char_id,
                1,
                carry_pos,
                dest_type,
                dest_pos,
                env.world_xy[0],
                env.world_xy[1],
                0,
            )
            .to_vec(),
        );
        self.consumed_carry_slots.push(carry_pos as usize);
        self.last_use_item_ms = Some(env.now_ms);
        true
    }

    /// Assigns `skill_item` directly to belt slot `local_slot` (`0..10`) on the active belt page
    /// (`Shift+1..0` while hovering a learned skill in `PNL_SKILL`) and emits `0x0378`.
    pub fn assign_skill_to_belt_slot(
        &mut self,
        grids: &mut FieldGridsManager,
        local_slot: usize,
        skill_item: Item,
        env: &DragTradeEnv<'_>,
    ) -> bool {
        if local_slot >= 10 || is_skill(i32::from(skill_item.index)) != 1 {
            return false;
        }
        let page = grids.active_belt_page.min(1);
        let seg = page * 10;
        let icons = grids.item_icons.clone();
        let belt = &mut grids.skill_belts[page];
        let _ = belt.pickup_item(local_slot as i32, 0);
        belt.add_item(
            skill_item,
            resolve_grid_item_visual(&skill_item, env.items, &icons, env.mix_help),
            local_slot as i32,
            0,
        );
        let sk_byte = env.items.get(skill_item.index as usize).map_or(-1, |e| {
            if e.index_texture > 0 || skill_item.index == 5000 {
                e.index_texture as i8
            } else if skill_item.index >= 5400 {
                (skill_item.index - 5295) as i8
            } else {
                (skill_item.index - 5000) as i8
            }
        });
        self.short_skills[seg + local_slot] = sk_byte;
        self.outbound_packets
            .push(encode_msg_set_short_skill(env.my_human_id, env.mob.class, &self.short_skills).to_vec());
        true
    }

    /// Handles `Ctrl+Left-Click` transfer between Carry and Cargo (`plan_automove` -> `0x0376`),
    /// masking locked Bags 3–4 so transfers never target locked pages (`>= 30`).
    #[rustfmt::skip]
    pub fn on_ctrl_left_click_automove(&mut self, grids: &FieldGridsManager, cid: GridContainerId, (cx, cy): (i32, i32), env: &DragTradeEnv<'_>) -> bool {
        let Some(sg) = grids.grid(cid) else { return false };
        let pages = unlocked_carry_pages(grids);
        plan_automove(sg, cx, cy, grids.active_carry_page, &pages, grids.active_cargo_page, &grids.cargo_pages, env.char_id, env.cargo_id, env.items, false).1.inspect(|p| self.outbound_packets.push(p.to_vec())).is_some()
    }

    /// Initiates a `Shift+Left-Click` stack split request (`0xFFFF_00FF` highlight) on Carry items.
    #[rustfmt::skip]
    pub fn on_shift_left_click_split(&mut self, grids: &mut FieldGridsManager, cid: GridContainerId, (cx, cy): (i32, i32)) -> Option<PendingSplitRequest> {
        let GridContainerId::CarryPage(page) = cid else { return None };
        grids.is_carry_page_unlocked(page).then_some(())?;
        let g = grids.grid_mut(cid)?;
        let idx = g.items.iter().position(|it| it.contains_cell(cx, cy) && is_shift_splittable(&it.item))?;
        g.items[idx].dw_color = 0xFFFF_00FF;
        let it = &g.items[idx];
        let req = PendingSplitRequest { container: cid, cell_xy: [it.cell_x, it.cell_y], carry_pos: (15 * (page as i32)) + it.cell_x + 5 * it.cell_y, item_index: it.item.index, max_amount: get_item_amount(&it.item) };
        self.pending_split = Some(req);
        Some(req)
    }

    /// Finalizes [`Self::pending_split`] for `amount`, emitting `MSG_SplitItem` (`0x02E5`, `24` bytes).
    #[rustfmt::skip]
    pub fn confirm_split(&mut self, grids: &mut FieldGridsManager, amount: i32, sender_id: u16) -> bool {
        let Some(req) = self.pending_split.take() else { return false };
        if let Some(it) = grids.grid_mut(req.container).and_then(|g| g.items.iter_mut().find(|p| [p.cell_x, p.cell_y] == req.cell_xy)) { it.dw_color = 0xFFFF_FFFF; }
        (amount > 0 && amount < req.max_amount).then(|| self.outbound_packets.push(encode_msg_split_item(sender_id, req.carry_pos, i32::from(req.item_index), amount).to_vec())).is_some()
    }

    /// Deletes the highlighted skill slot (`'.'` key), emitting `MSG_SetShortSkill` (`0x0378`).
    pub fn delete_highlighted_short_skill(&mut self, grids: &mut FieldGridsManager, env: &DragTradeEnv<'_>) {
        let (belt3, belt) = (
            grids.active_belt_page == 1,
            &mut grids.skill_belts[grids.active_belt_page.min(1)],
        );
        let pkt = delete_selected_short_skill(belt, belt3, &mut self.short_skills, env.my_human_id, env.mob.class);
        self.outbound_packets.push(pkt.to_vec());
    }
}

fn unlocked_carry_pages(grids: &FieldGridsManager) -> [InventoryGrid; 4] {
    core::array::from_fn(|p| {
        let mut g = grids.carry_pages[p].clone();
        if !grids.is_carry_page_unlocked(p) {
            g.bitboard.bits = u64::MAX;
            g.filled_scalar.fill(1);
        }
        g
    })
}
