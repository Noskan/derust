//! Live `GridBitboard64` field inventory, paperdoll equip, bank cargo, NPC shop, P2P trade,
//! personal `AutoTrade`, crafting/mix, and skill/quickslot belt grids (`FieldGridsManager`),
//! lazy `UI/ItemIcon01..99.wyt` texture uploads, UV cell projection, and 2D primitive emission.

#![forbid(unsafe_code)]

use std::{array::from_fn, collections::BTreeMap};
use tmclient_assets::rc_bin_parser::RcControlKind;
#[rustfmt::skip]
use tmclient_common::{basedef_help::RawMixHelpView, codecs::item_icon_sheet_coord, effects::{EF_CLASS, EF_POS}, item_ability::get_item_ability, item_equip::can_equip, item_sanc::{get_item_amount, set_item_amount}, types::{Item, ItemListEntry, MAX_CARGO, MAX_CARRY, MAX_ITEMLIST, Mob}};
#[rustfmt::skip]
use tmclient_inventory::{grid_bits::{GridBitboard64, GridItemType, GridKind, InventoryGrid}, item_visual::{GridItemVisual, resolve_grid_item_visual}};
use tmclient_net::header::PacketHeader;
use tmclient_scene::pkt_items::{
    GetItemOutcome, SlotBank, apply_cnf_drop_item_backing, apply_cnf_get_item_backing, apply_swap_item_backing,
    normalize_shop_skill_5027_order, paginated_grid_coords, skill_master_grid_cell, validate_slot_bank,
};
#[rustfmt::skip]
use crate::{bridge_2d::{BatchRenderCtx, translate_primitives_to_batcher}, gpu::{BlendMode2D, GpuTextureCache, TextureHandle, textures::GpuUploadCtx}, scenes::EnteredFieldState, ui_render::{DrawBatcher2D, TexturedQuad2D}, vfs::AssetVfs, widgets::{ScreenRect, TextAlign, UiDrawPrimitive, resolve_atlas_quad}};

/// Server-to-client `MSG_ShopList` (`0x017C`), `MSG_SendItem` (`0x0182`), `MSG_SendCargo` (`0x0339`),
/// `MSG_SwapItem` (`0x0376`), `MSG_Sell` (`0x037A`), and visibility bitmasks.
pub const OPCODE_SHOP_LIST: u16 = 0x017C;
pub const OPCODE_SEND_ITEM: u16 = 0x0182;
pub const OPCODE_SEND_CARGO: u16 = 0x0339;
pub const OPCODE_SWAP_ITEM: u16 = 0x0376;
pub const OPCODE_SELL: u16 = 0x037A;
pub const GOLD_BAG_ITEM_ID: i16 = 3467;
pub const EQUIP_SLOT_COUNT: usize = 18;
pub const OPEN_CARRY: u16 = 1 << 0;
pub const OPEN_EQUIP: u16 = 1 << 1;
pub const OPEN_CARGO: u16 = 1 << 2;
pub const OPEN_SHOP: u16 = 1 << 3;
pub const OPEN_SKILL_MASTER: u16 = 1 << 4;
pub const OPEN_TRADE: u16 = 1 << 5;
pub const OPEN_AUTO_TRADE: u16 = 1 << 6;
pub const OPEN_COMBINE: u16 = 1 << 7;
pub const OPEN_COMBINE4: u16 = 1 << 8;
pub const OPEN_BELT: u16 = 1 << 9;
pub const OPEN_SKILL: u16 = 1 << 10;
pub const OPEN_MRMIX: u16 = 1 << 11;
pub const OPEN_MISSION: u16 = 1 << 12;
#[rustfmt::skip]
const EQUIP_CTRL_IDS: [u32; EQUIP_SLOT_COUNT] = [65545, 65555, 65558, 65559, 65560, 65561, 65557, 65556, 65550, 65551, 65552, 65553, 65548, 65549, 65546, 65547, 1048976, 1048977];

/// Converts a raw WYD `ShortSkill` byte (`0..105` mortal/class, `105..248` Sephira, `>= 248` / `255` empty)
/// to its `ItemList.bin` skill icon item index (`5000 + sk` or `5295 + sk` for Sephira).
#[must_use]
#[inline]
pub const fn short_skill_to_item_index(raw_sk: u8) -> Option<i16> {
    if raw_sk >= 248 {
        None
    } else if raw_sk < 105 {
        Some(5000 + raw_sk as i16)
    } else {
        Some(5295 + raw_sk as i16)
    }
}

/// Logical identifier addressing any live [`InventoryGrid`] owned by [`FieldGridsManager`].
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GridContainerId {
    CarryPage(usize), EquipSlot(usize), CargoPage(usize), Shop, SkillMaster, TradeMy(usize),
    TradeOp(usize), AutoTrade(usize), Combine, CombineSlot(usize), Combine4(usize), MrMixResult(usize),
    MrMixNeed(usize), MissionSlot(usize),
    Trash, SkillMortal(usize), SkillSephira(usize), SkillPanelBelt, SkillBelt(usize), QuickSlot(usize),
}

/// Resolved `ItemIcon01..99.wyt` quad ready for GPU 2D batch submission.
#[rustfmt::skip]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedItemIconQuad {
    pub handle: TextureHandle, pub sheet: u32, pub src_px: [i32; 4], pub uv_rect: [f32; 4],
    pub dst_rect: ScreenRect, pub color_argb: u32, pub on_cursor: bool,
}

/// Optional drag-and-drop hover highlight and cursor-held item icon rendered atop field grids.
#[rustfmt::skip]
#[derive(Debug, Clone, Copy)]
pub struct DraggedCursorOverlay {
    pub cursor_visual: GridItemVisual, pub cursor_xy: [f32; 2],
    pub hover_highlight: Option<(GridContainerId, i32, i32, [i32; 2], u32)>,
}

/// Loads `itemicon.bin` (`6,500` little-endian `i32` 1-based icon indices) from `vfs`.
#[must_use]
#[rustfmt::skip]
pub fn load_item_icons(vfs: Option<&AssetVfs>) -> Vec<i32> {
    let mut icons = vec![0_i32; MAX_ITEMLIST];
    if let Some(raw) = vfs.and_then(|v| v.read("itemicon.bin").or_else(|_| v.read("UI/itemicon.bin")).ok()) {
        icons.iter_mut().zip(raw.as_chunks::<4>().0).for_each(|(d, c)| *d = i32::from_le_bytes(*c));
    }
    icons
}

/// Lazily decodes and uploads `UI/ItemIcon{sheet:02}.wyt` (`1..=99`) into `cache`.
#[rustfmt::skip]
pub fn ensure_item_icon_sheet(cache: &mut GpuTextureCache, vfs: Option<&AssetVfs>, gpu: GpuUploadCtx<'_>, sheet: u32) -> Option<(TextureHandle, u32, u32)> {
    (1..100).contains(&sheet).then_some(())?;
    let h = TextureHandle::item_icon_sheet(sheet);
    if let Some((w, th)) = cache.dimensions(h) { return Some((h, w, th)); }
    let v = vfs?;
    let raw = v.read(&format!("UI/ItemIcon{sheet:02}.wyt")).or_else(|_| v.read(&format!("ItemIcon{sheet:02}.wyt"))).ok()?;
    let up = cache.upload_item_icon_sheet(gpu, sheet, &raw).ok()?;
    let (w, th) = cache.dimensions(up).unwrap_or((1000, 1000));
    Some((up, w, th))
}

/// Projects a [`GridItemVisual`] (`texture_set_index == 526`) onto its 1-based `ItemIcon` sheet and UVs.
#[rustfmt::skip]
pub fn resolve_item_icon_quad(vis: &GridItemVisual, dst_rect: ScreenRect, (color_argb, on_cursor): (u32, bool), cache: &mut GpuTextureCache, vfs: Option<&AssetVfs>, gpu: GpuUploadCtx<'_>) -> Option<ResolvedItemIconQuad> {
    (vis.texture_set_index == 526 && vis.texture_index >= 0).then_some(())?;
    let sheet = item_icon_sheet_coord(vis.texture_index, 1000)?.0 as u32;
    let (handle, tw, th) = ensure_item_icon_sheet(cache, vfs, gpu, sheet).unwrap_or((TextureHandle::item_icon_sheet(sheet), 1000, 1000));
    let (_, sx, sy, cell) = item_icon_sheet_coord(vis.texture_index, tw as i32)?;
    let (fw, fh) = (tw.max(1) as f32, th.max(1) as f32);
    let uv_rect = [sx as f32 / fw, sy as f32 / fh, (sx + cell) as f32 / fw, (sy + cell) as f32 / fh];
    Some(ResolvedItemIconQuad { handle, sheet, src_px: [sx, sy, cell, cell], uv_rect, dst_rect, color_argb, on_cursor })
}

/// Field HUD grid manager owning all live `GridBitboard64`-backed [`InventoryGrid`] instances.
#[rustfmt::skip]
pub struct FieldGridsManager {
    pub carry_pages: [InventoryGrid; 4], pub active_carry_page: usize, pub gold_bags: [Item; 2],
    pub equip_slots: [InventoryGrid; EQUIP_SLOT_COUNT], pub trash_slot: InventoryGrid,
    pub cargo_pages: [InventoryGrid; 3], pub active_cargo_page: usize, pub cargo_coin: i32,
    pub shop_grid: InventoryGrid, pub skill_master_grid: InventoryGrid, pub shop_tax: i32,
    pub trade_my: [InventoryGrid; 15], pub trade_op: [InventoryGrid; 15], pub auto_trade: [InventoryGrid; 12],
    pub combine_grid: InventoryGrid, pub combine_slots: [InventoryGrid; 8], pub combine4_slots: [InventoryGrid; 3],
    pub mrmix_results: [InventoryGrid; 24], pub mrmix_needs: [InventoryGrid; 8], pub mission_slots: [InventoryGrid; 8],
    pub skill_mortal: [InventoryGrid; 24], pub skill_sephira: [InventoryGrid; 12], pub skill_panel_belt: InventoryGrid,
    pub skill_belts: [InventoryGrid; 2], pub active_belt_page: usize, pub selected_belt_slot: Option<usize>,
    pub belt_cooldown_frac: [f32; 10], pub quick_slots: [InventoryGrid; 5],
    pub item_icons: Vec<i32>, pub open_mask: u16, pub rc_rects: BTreeMap<u32, ScreenRect>,
}

impl FieldGridsManager {
    /// Initializes all field inventory, paperdoll, cargo, shop, trade, mix, skill, and belt grids
    /// bound to their exact `FieldScene2.bin` `.rc.bin` control IDs.
    #[must_use]
    #[rustfmt::skip]
    pub fn new(vfs: Option<&AssetVfs>) -> Self {
        let qk = [GridKind::QuickSlot1, GridKind::QuickSlot2, GridKind::QuickSlot3, GridKind::QuickSlot4, GridKind::QuickSlot5];
        let mk = |id, r, c, k| InventoryGrid::new(id, r, c, GridItemType::None, k);
        let eq_ty = |i| if (1..=15).contains(&i) { GridItemType::from_i32(1 << i) } else if i > 15 { GridItemType::Event } else { GridItemType::None };
        Self {
            carry_pages: from_fn(|i| mk(67072 + i as u32, 3, 5, GridKind::Default)), active_carry_page: 0,
            gold_bags: [Item::empty(); 2], equip_slots: from_fn(|i| InventoryGrid::new(EQUIP_CTRL_IDS[i], 1, 1, eq_ty(i), if matches!(i, 0 | 15..=17) { GridKind::TradeNone } else { GridKind::Default })),
            trash_slot: mk(67080, 1, 1, GridKind::Delete),
            cargo_pages: from_fn(|i| mk(67328 + i as u32, 8, 5, GridKind::Cargo)), active_cargo_page: 0, cargo_coin: 0,
            shop_grid: mk(65694, 8, 5, GridKind::Shop), skill_master_grid: mk(65607, 8, 4, GridKind::SkillMaster), shop_tax: 0,
            trade_my: from_fn(|i| mk(8448 + i as u32, 1, 1, GridKind::TradeMy)),
            trade_op: from_fn(|i| mk(8192 + i as u32, 1, 1, GridKind::TradeOp)),
            auto_trade: from_fn(|i| mk(653 + i as u32, 1, 1, GridKind::TradeMy2)),
            combine_grid: mk(65700, 2, 4, GridKind::ItemMix),
            combine_slots: from_fn(|i| mk(65861 + i as u32, 1, 1, GridKind::ItemMix)),
            combine4_slots: from_fn(|i| mk(6436 + i as u32, 1, 1, GridKind::ItemMix4)),
            mrmix_results: from_fn(|i| mk(81924 + i as u32, 1, 1, GridKind::ItemMixResult)),
            mrmix_needs: from_fn(|i| mk(81981 + i as u32, 1, 1, GridKind::ItemMix)),
            mission_slots: from_fn(|i| mk(86021 + i as u32, 1, 1, GridKind::ItemMix)),
            skill_mortal: from_fn(|i| mk(65574 + i as u32, 1, 1, GridKind::Default)),
            skill_sephira: from_fn(|i| mk(94208 + i as u32, 1, 1, GridKind::Default)),
            skill_panel_belt: mk(65598, 1, 10, GridKind::SkillBelt),
            skill_belts: from_fn(|i| mk(65644 + i as u32, 1, 10, GridKind::SkillBelt)),
            active_belt_page: 0, selected_belt_slot: Some(0), belt_cooldown_frac: [0.0; 10],
            quick_slots: from_fn(|i| mk(66560 + i as u32, 1, 1, qk[i])),
            item_icons: load_item_icons(vfs), open_mask: OPEN_CARRY | OPEN_EQUIP | OPEN_BELT, rc_rects: BTreeMap::new(),
        }
    }

    /// Synchronizes live `.rc.bin` `Grid` screen rectangles from `arena` when `loaded_rc_bin` is active.
    pub fn sync_rc_rects_from_arena(&mut self, arena: &crate::widgets::WidgetArena, loaded_rc_bin: bool) {
        self.rc_rects.clear();
        if !loaded_rc_bin {
            return;
        }
        for (idx, n) in arena.nodes.iter().enumerate() {
            if n.kind == RcControlKind::Grid && n.id > 0 {
                self.rc_rects.insert(n.id as u32, arena.screen_rect(idx));
            }
        }
    }

    /// Toggles panel visibility flag `flag` (`OPEN_CARRY`, `OPEN_CARGO`, `OPEN_SHOP`, etc.).
    #[rustfmt::skip]
    pub fn set_open(&mut self, flag: u16, visible: bool) { self.open_mask = if visible { self.open_mask | flag } else { self.open_mask & !flag }; }

    /// Returns `true` if `Carry` page `page` (`0..4`) is unlocked (`0..=1` always, `2..=3` via `3467` bag).
    #[must_use]
    #[rustfmt::skip]
    pub const fn is_carry_page_unlocked(&self, page: usize) -> bool { page < 2 || (page <= 3 && self.gold_bags[page - 2].index == GOLD_BAG_ITEM_ID) }

    /// Returns the `u64` [`GridBitboard64`] occupancy mask of `id`.
    #[must_use]
    #[rustfmt::skip]
    pub fn bitboard(&self, id: GridContainerId) -> Option<GridBitboard64> { self.grid(id).map(|g| g.bitboard) }

    /// Immutable access to the [`InventoryGrid`] identified by `id`.
    #[must_use]
    #[rustfmt::skip]
    pub fn grid(&self, id: GridContainerId) -> Option<&InventoryGrid> {
        use GridContainerId::*;
        match id {
            CarryPage(i) => self.carry_pages.get(i), EquipSlot(i) => self.equip_slots.get(i), Trash => Some(&self.trash_slot),
            CargoPage(i) => self.cargo_pages.get(i), Shop => Some(&self.shop_grid), SkillMaster => Some(&self.skill_master_grid),
            TradeMy(i) => self.trade_my.get(i), TradeOp(i) => self.trade_op.get(i), AutoTrade(i) => self.auto_trade.get(i),
            Combine => Some(&self.combine_grid), CombineSlot(i) => self.combine_slots.get(i), Combine4(i) => self.combine4_slots.get(i),
            MrMixResult(i) => self.mrmix_results.get(i), MrMixNeed(i) => self.mrmix_needs.get(i),
            MissionSlot(i) => self.mission_slots.get(i), SkillMortal(i) => self.skill_mortal.get(i),
            SkillSephira(i) => self.skill_sephira.get(i), SkillPanelBelt => Some(&self.skill_panel_belt),
            SkillBelt(i) => self.skill_belts.get(i), QuickSlot(i) => self.quick_slots.get(i),
        }
    }

    /// Mutable access to the [`InventoryGrid`] identified by `id`.
    #[rustfmt::skip]
    pub fn grid_mut(&mut self, id: GridContainerId) -> Option<&mut InventoryGrid> {
        use GridContainerId::*;
        match id {
            CarryPage(i) => self.carry_pages.get_mut(i), EquipSlot(i) => self.equip_slots.get_mut(i), Trash => Some(&mut self.trash_slot),
            CargoPage(i) => self.cargo_pages.get_mut(i), Shop => Some(&mut self.shop_grid), SkillMaster => Some(&mut self.skill_master_grid),
            TradeMy(i) => self.trade_my.get_mut(i), TradeOp(i) => self.trade_op.get_mut(i), AutoTrade(i) => self.auto_trade.get_mut(i),
            Combine => Some(&mut self.combine_grid), CombineSlot(i) => self.combine_slots.get_mut(i), Combine4(i) => self.combine4_slots.get_mut(i),
            MrMixResult(i) => self.mrmix_results.get_mut(i), MrMixNeed(i) => self.mrmix_needs.get_mut(i),
            MissionSlot(i) => self.mission_slots.get_mut(i), SkillMortal(i) => self.skill_mortal.get_mut(i),
            SkillSephira(i) => self.skill_sephira.get_mut(i), SkillPanelBelt => Some(&mut self.skill_panel_belt),
            SkillBelt(i) => self.skill_belts.get_mut(i), QuickSlot(i) => self.quick_slots.get_mut(i),
        }
    }

    /// Screen bounding rectangle for container `id` (live `.rc.bin` `Grid` rect when loaded, or `800x600` fallback).
    #[must_use]
    #[rustfmt::skip]
    pub fn container_rect(&self, id: GridContainerId) -> ScreenRect {
        if let Some(cid) = self.grid(id).map(|g| g.control_id) && let Some(&r) = self.rc_rects.get(&cid) {
            return r;
        }
        use GridContainerId::*;
        let sg = |x0: f32, y0: f32, c: usize, i: usize| ScreenRect::new(x0 + ((i % c) as f32) * 36.0, y0 + ((i / c) as f32) * 36.0, 34.0, 34.0);
        match id {
            CarryPage(_) => ScreenRect::new(580.0, 320.0, 180.0, 108.0), EquipSlot(i) => sg(580.0, 180.0, 6, i),
            Trash => ScreenRect::new(724.0, 434.0, 32.0, 32.0), CargoPage(_) => ScreenRect::new(280.0, 120.0, 180.0, 288.0),
            Shop => ScreenRect::new(60.0, 120.0, 180.0, 288.0), SkillMaster => ScreenRect::new(60.0, 120.0, 144.0, 288.0), TradeMy(i) => sg(280.0, 260.0, 5, i),
            TradeOp(i) => sg(280.0, 120.0, 5, i), AutoTrade(i) => sg(80.0, 160.0, 4, i), Combine => ScreenRect::new(300.0, 180.0, 144.0, 72.0),
            CombineSlot(i) => sg(300.0, 180.0, 4, i), Combine4(i) => ScreenRect::new(300.0 + (i as f32) * 44.0, 268.0, 36.0, 36.0),
            MrMixResult(i) => sg(170.0, 60.0, 6, i), MrMixNeed(i) => sg(170.0, 224.0, 4, i),
            MissionSlot(i) => sg(170.0, 120.0, 4, i), SkillMortal(i) => sg(530.0, 100.0, 8, i),
            SkillSephira(i) => sg(530.0, 230.0, 6, i), SkillPanelBelt => ScreenRect::new(530.0, 320.0, 220.0, 24.0),
            SkillBelt(_) => ScreenRect::new(220.0, 556.0, 280.0, 28.0), QuickSlot(i) => ScreenRect::new(60.0 + (i as f32) * 30.0, 556.0, 28.0, 28.0),
        }
    }

    /// Lists all currently visible [`GridContainerId`]s in draw/hit-test order.
    #[must_use]
    #[rustfmt::skip]
    pub fn visible_containers(&self) -> Vec<GridContainerId> {
        use GridContainerId::*;
        let (m, mut out) = (self.open_mask, Vec::with_capacity(96));
        if (m & OPEN_BELT) != 0 { out.extend([SkillBelt(self.active_belt_page.min(1))].into_iter().chain((0..5).map(QuickSlot))); }
        for (f, id) in [(OPEN_CARRY, CarryPage(self.active_carry_page.min(3))), (OPEN_CARGO, CargoPage(self.active_cargo_page.min(2))), (OPEN_SHOP, Shop), (OPEN_SKILL_MASTER, SkillMaster)] {
            if (m & f) != 0 { out.push(id); }
        }
        if (m & OPEN_CARRY) != 0 { out.push(Trash); }
        for (f, r, mk) in [
            (OPEN_EQUIP, 1..EQUIP_SLOT_COUNT, EquipSlot as fn(usize) -> GridContainerId),
            (OPEN_TRADE, 0..15, TradeOp),
            (OPEN_TRADE, 0..15, TradeMy),
            (OPEN_AUTO_TRADE, 0..10, AutoTrade),
            (OPEN_COMBINE, 0..8, CombineSlot),
            (OPEN_COMBINE4, 0..3, Combine4),
            (OPEN_MRMIX, 0..24, MrMixResult),
            (OPEN_MRMIX, 0..8, MrMixNeed),
            (OPEN_MISSION, 0..8, MissionSlot),
            (OPEN_SKILL, 0..24, SkillMortal),
            (OPEN_SKILL, 0..12, SkillSephira),
        ] {
            if (m & f) != 0 { out.extend(r.map(mk)); }
        }
        if (m & OPEN_SKILL) != 0 { out.push(SkillPanelBelt); }
        out
    }

    /// Hit-tests screen pixel `(px, py)` against all visible grids, returning `(id, cell_x, cell_y, cell_rect)`.
    #[must_use]
    #[rustfmt::skip]
    pub fn hit_test_cell(&self, px: f32, py: f32) -> Option<(GridContainerId, i32, i32, ScreenRect)> {
        self.visible_containers().into_iter().rev().find_map(|id| {
            let (r, g) = (self.container_rect(id), self.grid(id)?);
            r.contains(px, py).then_some(())?;
            let (cw, ch) = (r.width / (g.cols.max(1) as f32), r.height / (g.rows.max(1) as f32));
            let (cx, cy) = ((((px - r.x) / cw).floor() as i32).clamp(0, g.cols - 1), (((py - r.y) / ch).floor() as i32).clamp(0, g.rows - 1));
            Some((id, cx, cy, ScreenRect::new(r.x + (cx as f32) * cw, r.y + (cy as f32) * ch, cw, ch)))
        })
    }

    /// Resolves [`GridItemVisual`] (using `itemicon.bin` with fallback to `index_texture`) and places `item`.
    #[rustfmt::skip]
    pub fn place_resolved_item(&mut self, id: GridContainerId, item: Item, (cx, cy): (i32, i32), items: &[ItemListEntry], mh: RawMixHelpView<'_>) -> bool {
        if item.index <= 0 { return false; }
        let mut vis = resolve_grid_item_visual(&item, items, &self.item_icons, mh);
        if vis.texture_set_index == 526 && vis.texture_index < 0 { vis.texture_index = items.get(item.index as usize).map_or(0, |e| i32::from(e.index_texture)).max(0); }
        if item.index == 4998 { vis.texture_index = 8; }
        self.grid_mut(id).map(|g| g.add_item(item, vis, cx, cy)).is_some()
    }

    /// Synchronizes Carry (4 pages + gold bags), Equip, Cargo (3 pages), and SkillBelt from [`EnteredFieldState`].
    #[rustfmt::skip]
    pub fn sync_from_entered_field(&mut self, st: &EnteredFieldState, items: &[ItemListEntry], mh: RawMixHelpView<'_>) {
        self.equip_slots.iter_mut().for_each(InventoryGrid::empty); self.carry_pages.iter_mut().for_each(InventoryGrid::empty);
        let fc = get_item_ability(items, &st.mob.equip[0], EF_CLASS);
        for (s, &it) in st.mob.equip.iter().enumerate().skip(1).filter(|&(s, it)| it.index > 40 && (s != 1 || fc != 21)) {
            let _ = self.place_resolved_item(GridContainerId::EquipSlot(s), it, (0, 0), items, mh);
        }
        self.gold_bags = [st.mob.carry[60], st.mob.carry[61]];
        for (pos, &it) in st.mob.carry.iter().take(60).enumerate() {
            let (p, cx, cy) = paginated_grid_coords(SlotBank::Carry, pos);
            let _ = self.place_resolved_item(GridContainerId::CarryPage(p), it, (cx as i32, cy as i32), items, mh);
        }
        self.sync_cargo_slice(&st.cargo, st.cargo_coin, items, mh);
        let short_i8: [i8; 20] = core::array::from_fn(|i| st.short_skill[i] as i8);
        self.sync_short_skills_bar(&short_i8, 0, items, mh);
        self.sync_skill_panel_grids(st.mob.class, st.mob.learned_skill, items, mh);
    }

    /// Synchronizes the two 10-slot skill belts (`65644`/`65645`) using the exact Sephira offset
    /// (`5295 + sk` for `105..248`, `5000 + sk` for `0..105`).
    pub fn sync_short_skills_bar(
        &mut self,
        short_skills: &[i8; 20],
        selected_slot: i8,
        items: &[ItemListEntry],
        mh: RawMixHelpView<'_>,
    ) {
        self.selected_belt_slot = (0..20)
            .contains(&selected_slot)
            .then_some((selected_slot as usize) % 10);
        for (b, belt) in self.skill_belts.iter_mut().enumerate() {
            belt.empty();
            for (col, &raw) in short_skills[b * 10..(b + 1) * 10].iter().enumerate() {
                let Some(item_idx) = short_skill_to_item_index(raw as u8) else {
                    continue;
                };
                let mut sk_it = Item::empty();
                sk_it.index = item_idx;
                let vis = resolve_grid_item_visual(&sk_it, items, &self.item_icons, mh);
                belt.add_item(sk_it, vis, col as i32, 0);
            }
        }
    }

    /// Populates `PNL_SKILL` learned skill grids (`65574..=65597` mortal class skills,
    /// `94208..=94219` Sephira skills `12*cls + i + 5400`, and `65598` general/passive `5096..5104`)
    /// matching `HudSkillGrids::update_learned` 1:1.
    pub fn sync_skill_panel_grids(
        &mut self,
        class_id: u8,
        learned: [u32; 2],
        items: &[ItemListEntry],
        mh: RawMixHelpView<'_>,
    ) {
        let cls = i16::from(class_id.min(3));
        let cls_base = 5000 + 24 * cls;
        for (i, g) in self.skill_mortal.iter_mut().enumerate() {
            g.empty();
            if (learned[0] & (1_u32 << i)) != 0 {
                let mut sk_it = Item::empty();
                sk_it.index = cls_base + i as i16;
                let vis = resolve_grid_item_visual(&sk_it, items, &self.item_icons, mh);
                g.add_item(sk_it, vis, 0, 0);
            }
        }
        let seph_base = 5400 + 12 * cls;
        for (i, g) in self.skill_sephira.iter_mut().enumerate() {
            g.empty();
            if (learned[1] & (1_u32 << i)) != 0 {
                let mut sk_it = Item::empty();
                sk_it.index = seph_base + i as i16;
                let vis = resolve_grid_item_visual(&sk_it, items, &self.item_icons, mh);
                g.add_item(sk_it, vis, 0, 0);
            }
        }
        self.skill_panel_belt.empty();
        for i in 0..8 {
            if (learned[0] & (1_u32 << (24 + i))) != 0 {
                let mut sk_it = Item::empty();
                sk_it.index = 5096 + i as i16;
                let vis = resolve_grid_item_visual(&sk_it, items, &self.item_icons, mh);
                self.skill_panel_belt.add_item(sk_it, vis, i, 0);
            }
        }
    }

    /// Synchronizes the 3 Cargo bank pages (`0..120`) and stored `cargo_coin`.
    #[rustfmt::skip]
    pub fn sync_cargo_slice(&mut self, cargo: &[Item], coin: i32, items: &[ItemListEntry], mh: RawMixHelpView<'_>) {
        self.cargo_coin = coin; self.cargo_pages.iter_mut().for_each(InventoryGrid::empty);
        for (pos, &it) in cargo.iter().take(120).enumerate() {
            let (p, cx, cy) = paginated_grid_coords(SlotBank::Cargo, pos);
            let _ = self.place_resolved_item(GridContainerId::CargoPage(p), it, (cx as i32, cy as i32), items, mh);
        }
    }

    fn refresh_slot_visual(
        &mut self,
        bank: SlotBank,
        pos: usize,
        mob: &Mob,
        cargo: &[Item],
        items: &[ItemListEntry],
        mh: RawMixHelpView<'_>,
    ) {
        let (p, cx, cy) = paginated_grid_coords(bank, pos);
        match bank {
            SlotBank::Equip if pos > 0 && pos < self.equip_slots.len() => {
                self.equip_slots[pos].empty();
                let _ = self.place_resolved_item(GridContainerId::EquipSlot(pos), mob.equip[pos], (0, 0), items, mh);
            }
            SlotBank::Carry => {
                let _ = self.carry_pages[p].pickup_item(cx as i32, cy as i32);
                let _ = self.place_resolved_item(
                    GridContainerId::CarryPage(p),
                    mob.carry[pos],
                    (cx as i32, cy as i32),
                    items,
                    mh,
                );
            }
            SlotBank::Cargo => {
                let it = cargo.get(pos).copied().unwrap_or_else(Item::empty);
                let _ = self.cargo_pages[p].pickup_item(cx as i32, cy as i32);
                let _ = self.place_resolved_item(GridContainerId::CargoPage(p), it, (cx as i32, cy as i32), items, mh);
            }
            SlotBank::Equip => {}
        }
    }

    /// Optimistically decrements (`delete_all = false`, `0x0373` `MSG_UseItem`) or removes
    /// (`delete_all = true`, `0x02E4` `MSG_DeleteItem`) a Carry slot (`0..60`) and refreshes its grid cell.
    pub fn consume_carry_slot(
        &mut self,
        carry_pos: usize,
        delete_all: bool,
        carry: &mut [Item; MAX_CARRY],
        items: &[ItemListEntry],
        mh: RawMixHelpView<'_>,
    ) -> bool {
        if carry_pos >= 60 || carry[carry_pos].index <= 0 {
            return false;
        }
        let mut it = carry[carry_pos];
        if delete_all {
            carry[carry_pos] = Item::empty();
        } else {
            let amt = get_item_amount(&it);
            if amt > 1 {
                set_item_amount(&mut it, amt - 1);
                carry[carry_pos] = it;
            } else {
                carry[carry_pos] = Item::empty();
            }
        }
        let (p, cx, cy) = paginated_grid_coords(SlotBank::Carry, carry_pos);
        let _ = self.carry_pages[p].pickup_item(cx as i32, cy as i32);
        if carry[carry_pos].index > 0 {
            let _ = self.place_resolved_item(
                GridContainerId::CarryPage(p),
                carry[carry_pos],
                (cx as i32, cy as i32),
                items,
                mh,
            );
        }
        true
    }

    /// Synchronizes QuickSlot (`66560..=66564`) stack count badges from live `mob.carry[..60]` totals (`D6-13`).
    pub fn sync_quickslot_counts(&mut self, carry: &[Item]) {
        for qg in &mut self.quick_slots {
            if let Some(pl) = qg.items.first_mut() {
                let idx = pl.item.index;
                if idx <= 0 {
                    continue;
                }
                let total: i32 = carry
                    .iter()
                    .take(60)
                    .filter(|c| c.index == idx)
                    .map(|c| get_item_amount(c).max(1))
                    .sum();
                let s = format!("{total}");
                let b = s.as_bytes();
                let n = b.len().min(15);
                pl.visual.label_bytes = [0; 16];
                pl.visual.label_bytes[..n].copy_from_slice(&b[..n]);
                pl.visual.label_len = n as u8;
                pl.visual.label_color = if total == 0 { 0xFFFF_5555 } else { 0xFFFF_FFFF };
            }
        }
    }

    /// Marks unequippable Carry equipment items with subtle red tint (`0xFFCC_5555`) unless already locked (`0xFFFF_0000`) (`D6-13`).
    pub fn refresh_carry_equip_tint(&mut self, mob: &Mob, original_face: i32, items: &[ItemListEntry]) {
        for pg in &mut self.carry_pages {
            for pl in &mut pg.items {
                if pl.dw_color == 0xFFFF_0000 {
                    continue;
                }
                let pos = get_item_ability(items, &pl.item, EF_POS);
                if pos > 0 && pl.item.index < 5000 {
                    let ok = can_equip(
                        items,
                        &pl.item,
                        &mob.current_score,
                        pos,
                        i32::from(mob.class),
                        &mob.equip,
                        original_face,
                        false,
                    ) == 1;
                    pl.dw_color = if ok { 0xFFFF_FFFF } else { 0xFFCC_5555 };
                } else {
                    pl.dw_color = 0xFFFF_FFFF;
                }
            }
        }
    }

    /// Applies inbound `MSG_SendItem` (`0x0182`), `MSG_ShopList` (`0x017C`/`0x01D0`), `MSG_RepurchaseItems` (`0x03E8`),
    /// `MSG_SendCargo` (`0x0339`), `MSG_SwapItem` (`0x0376`), `MSG_Sell` (`0x037A`), `0x0171`, `0x0175`, and `0x0185`.
    #[rustfmt::skip]
    pub fn on_inbound_packet(&mut self, pkt: &[u8], mob: &mut Mob, cargo: &mut Vec<Item>, items: &[ItemListEntry], mh: RawMixHelpView<'_>) -> bool {
        let Ok(hdr) = PacketHeader::decode(pkt) else { return false };
        match hdr.msg_type {
            OPCODE_SEND_ITEM if pkt.len() >= 24 => {
                let (dt, dp) = (i32::from(i16::from_le_bytes([pkt[12], pkt[13]])), i32::from(i16::from_le_bytes([pkt[14], pkt[15]])));
                let it = Item::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19], pkt[20], pkt[21], pkt[22], pkt[23]]);
                if dt == 1 && (60..=61).contains(&dp) { (mob.carry[dp as usize], self.gold_bags[(dp - 60) as usize]) = (it, it); return true; }
                let Some((bank, pos)) = validate_slot_bank(dt, dp) else { return false };
                let (p, cx, cy) = paginated_grid_coords(bank, pos);
                match bank {
                    SlotBank::Equip => { mob.equip[pos] = it; if pos > 0 { self.equip_slots[pos].empty(); let _ = self.place_resolved_item(GridContainerId::EquipSlot(pos), it, (0, 0), items, mh); } }
                    SlotBank::Carry => { mob.carry[pos] = it; let _ = self.carry_pages[p].pickup_item(cx as i32, cy as i32); let _ = self.place_resolved_item(GridContainerId::CarryPage(p), it, (cx as i32, cy as i32), items, mh); }
                    SlotBank::Cargo => { if cargo.len() < MAX_CARGO { cargo.resize(MAX_CARGO, Item::empty()); } cargo[pos] = it; let _ = self.cargo_pages[p].pickup_item(cx as i32, cy as i32); let _ = self.place_resolved_item(GridContainerId::CargoPage(p), it, (cx as i32, cy as i32), items, mh); }
                }
                true
            }
            OPCODE_SHOP_LIST | 0x01D0 if pkt.len() >= 236 => {
                let (st, mut list) = (i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]), [Item::empty(); 27]);
                list.iter_mut().zip(pkt[16..232].as_chunks::<8>().0).for_each(|(d, c)| *d = Item::from_le_bytes(*c));
                self.shop_tax = i32::from_le_bytes([pkt[232], pkt[233], pkt[234], pkt[235]]);
                if st == 1 || hdr.msg_type == 0x01D0 {
                    (self.shop_grid.merchant_id, self.open_mask, _) = (u32::from(hdr.id), self.open_mask | OPEN_SHOP, self.shop_grid.empty());
                    for (i, &it) in list.iter().enumerate() { let _ = self.place_resolved_item(GridContainerId::Shop, it, ((i % 5) as i32, (i / 5) as i32), items, mh); }
                    let mut req = Item::empty(); req.index = 4998;
                    let _ = self.place_resolved_item(GridContainerId::Shop, req, (4, 7), items, mh);
                } else if st == 3 {
                    (self.skill_master_grid.merchant_id, self.open_mask, _) = (u32::from(hdr.id), self.open_mask | OPEN_SKILL_MASTER, self.skill_master_grid.empty());
                    normalize_shop_skill_5027_order(&mut list);
                    for (i, &it) in list.iter().enumerate() { let (cx, cy) = skill_master_grid_cell(i); let _ = self.place_resolved_item(GridContainerId::SkillMaster, it, (cx as i32, cy as i32), items, mh); }
                }
                true
            }
            // `0x03E8` (`MSG_RepurchaseItems`, `D6-11`): populates 10 buyback slots in `shop_grid` (`0..10` + `4998`).
            0x03E8 if pkt.len() >= 176 => {
                let target = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]).max(0) as u32;
                self.shop_grid.merchant_id = if target != 0 { target } else { u32::from(hdr.id) };
                self.open_mask |= OPEN_SHOP;
                self.shop_grid.empty();
                for i in 0..10 {
                    let off = 16 + i * 16 + 4;
                    let it = Item::from_le_bytes([
                        pkt[off], pkt[off + 1], pkt[off + 2], pkt[off + 3],
                        pkt[off + 4], pkt[off + 5], pkt[off + 6], pkt[off + 7],
                    ]);
                    let _ = self.place_resolved_item(GridContainerId::Shop, it, ((i % 5) as i32, (i / 5) as i32), items, mh);
                }
                let mut req = Item::empty(); req.index = 4998;
                let _ = self.place_resolved_item(GridContainerId::Shop, req, (4, 7), items, mh);
                true
            }
            OPCODE_SEND_CARGO if pkt.len() >= 16 => {
                let coin = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
                if pkt.len() >= 16 + 120 * 8 {
                    if cargo.len() < MAX_CARGO { cargo.resize(MAX_CARGO, Item::empty()); }
                    cargo.iter_mut().take(120).zip(pkt[16..16 + 120 * 8].as_chunks::<8>().0).for_each(|(d, c)| *d = Item::from_le_bytes(*c));
                    self.sync_cargo_slice(cargo, coin, items, mh);
                } else { self.cargo_coin = coin; }
                true
            }
            // `0x0171` (`MSG_CNFGetItem`, 28B): places non-gold picked-up items into Carry grid (gold handled in HUD).
            0x0171 if pkt.len() >= 28 => {
                let dp = i32::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]);
                let it = Item::from_le_bytes([pkt[20], pkt[21], pkt[22], pkt[23], pkt[24], pkt[25], pkt[26], pkt[27]]);
                let mut dummy_coin = 0_i32;
                if let GetItemOutcome::PlacedInCarry { dest_pos, item } =
                    apply_cnf_get_item_backing(items, dp, it, &mut dummy_coin, &mut mob.carry)
                {
                    let (p, cx, cy) = paginated_grid_coords(SlotBank::Carry, dest_pos);
                    let _ = self.carry_pages[p].pickup_item(cx as i32, cy as i32);
                    let _ = self.place_resolved_item(GridContainerId::CarryPage(p), item, (cx as i32, cy as i32), items, mh);
                }
                true
            }
            // `0x0175` (`MSG_CNFDropItem`, 28B): clears dropped item slot from Equip/Carry/Cargo.
            0x0175 if pkt.len() >= 20 => {
                let st = i32::from_le_bytes([pkt[12], pkt[13], pkt[14], pkt[15]]);
                let sp = i32::from_le_bytes([pkt[16], pkt[17], pkt[18], pkt[19]]);
                if cargo.len() < MAX_CARGO { cargo.resize(MAX_CARGO, Item::empty()); }
                let mut cargo_arr = [Item::empty(); MAX_CARGO];
                cargo_arr.copy_from_slice(&cargo[..MAX_CARGO]);
                if apply_cnf_drop_item_backing(st, sp, &mut mob.equip, &mut mob.carry, &mut cargo_arr) {
                    cargo[..MAX_CARGO].copy_from_slice(&cargo_arr);
                    if let Some((bank, pos)) = validate_slot_bank(st, sp) {
                        let (p, cx, cy) = paginated_grid_coords(bank, pos);
                        match bank {
                            SlotBank::Equip if pos > 0 => self.equip_slots[pos].empty(),
                            SlotBank::Carry => { let _ = self.carry_pages[p].pickup_item(cx as i32, cy as i32); }
                            SlotBank::Cargo => { let _ = self.cargo_pages[p].pickup_item(cx as i32, cy as i32); }
                            SlotBank::Equip => {}
                        }
                    }
                    true
                } else {
                    false
                }
            }
            // `0x0376` (`MSG_SwapItem`, 20B): server echo for Equip/Carry/Cargo moves (`TMFieldScene_PacketItems.cpp:374-464`).
            OPCODE_SWAP_ITEM if pkt.len() >= 20 => {
                let (dt, dp) = (i32::from(pkt[12] as i8), i32::from(pkt[13] as i8));
                let (st, sp) = (i32::from(pkt[14] as i8), i32::from(pkt[15] as i8));
                if cargo.len() < MAX_CARGO { cargo.resize(MAX_CARGO, Item::empty()); }
                let mut cargo_arr = [Item::empty(); MAX_CARGO];
                cargo_arr.copy_from_slice(&cargo[..MAX_CARGO]);
                if apply_swap_item_backing(st, sp, dt, dp, &mut mob.equip, &mut mob.carry, &mut cargo_arr) {
                    cargo[..MAX_CARGO].copy_from_slice(&cargo_arr);
                    if let Some((sb, spos)) = validate_slot_bank(st, sp) {
                        self.refresh_slot_visual(sb, spos, mob, cargo, items, mh);
                    }
                    if let Some((db, dpos)) = validate_slot_bank(dt, dp) {
                        self.refresh_slot_visual(db, dpos, mob, cargo, items, mh);
                    }
                    true
                } else {
                    false
                }
            }
            // `0x037A` (`MSG_Sell`, 20B): server echo removing sold Equip/Carry item (`TMFieldScene_PacketItems.cpp:679-731`).
            OPCODE_SELL if pkt.len() >= 18 => {
                let my_type = i32::from(i16::from_le_bytes([pkt[14], pkt[15]]));
                let my_pos = i32::from(i16::from_le_bytes([pkt[16], pkt[17]]));
                let Some((bank, pos)) = validate_slot_bank(my_type, my_pos) else { return false };
                match bank {
                    SlotBank::Equip if pos > 0 => {
                        mob.equip[pos] = Item::empty();
                        self.refresh_slot_visual(bank, pos, mob, cargo, items, mh);
                        true
                    }
                    SlotBank::Carry => {
                        mob.carry[pos] = Item::empty();
                        self.refresh_slot_visual(bank, pos, mob, cargo, items, mh);
                        true
                    }
                    _ => false,
                }
            }
            // `0x0185` (`MSG_UpdateCarry`, 528B): full 64-slot carry inventory sync.
            0x0185 if pkt.len() >= 524 => {
                for (dst, chunk) in mob.carry.iter_mut().zip(pkt[12..524].as_chunks::<8>().0) {
                    *dst = Item::from_le_bytes(*chunk);
                }
                self.gold_bags = [mob.carry[60], mob.carry[61]];
                self.carry_pages.iter_mut().for_each(InventoryGrid::empty);
                for (pos, &it) in mob.carry.iter().take(60).enumerate() {
                    let (p, cx, cy) = paginated_grid_coords(SlotBank::Carry, pos);
                    let _ = self.place_resolved_item(GridContainerId::CarryPage(p), it, (cx as i32, cy as i32), items, mh);
                }
                true
            }
            _ => false,
        }
    }

    /// Emits cell backgrounds, `ItemIcon` quads, refine/stack labels, hover highlight, and dragged icon.
    #[rustfmt::skip]
    pub fn emit_frame(&mut self, cache: &mut GpuTextureCache, vfs: Option<&AssetVfs>, gpu: GpuUploadCtx<'_>, overlay: Option<DraggedCursorOverlay>, out_prims: &mut Vec<UiDrawPrimitive>, out_icons: &mut Vec<ResolvedItemIconQuad>) {
        let mut fg = Vec::new();
        for id in self.visible_containers() {
            let (rect, Some(g)) = (self.container_rect(id), self.grid(id).cloned()) else { continue };
            let (cw, ch) = (rect.width / (g.cols.max(1) as f32), rect.height / (g.rows.max(1) as f32));
            if !self.rc_rects.contains_key(&g.control_id) {
                for ry in 0..g.rows { for rx in 0..g.cols { out_prims.push(solid(ScreenRect::new(rect.x + (rx as f32) * cw, rect.y + (ry as f32) * ch, cw - 1.0, ch - 1.0), 0x8818_1C26)); } }
            }
            for pl in &g.items {
                let dst = ScreenRect::new(rect.x + (pl.cell_x as f32) * cw, rect.y + (pl.cell_y as f32) * ch, (pl.cell_w.max(1) as f32) * cw - 1.0, (pl.cell_h.max(1) as f32) * ch - 1.0);
                // `D6-13`: rarity / dye / `+10..+15` border tint (`legend` / `sanc`).
                if let Some(bcol) = legend_border_color(pl.visual.legend, pl.visual.sanc) {
                    fg.push(solid(ScreenRect::new(dst.x, dst.y, dst.width, 1.5), bcol));
                    fg.push(solid(ScreenRect::new(dst.x, dst.y + dst.height - 1.5, dst.width, 1.5), bcol));
                    fg.push(solid(ScreenRect::new(dst.x, dst.y, 1.5, dst.height), bcol));
                    fg.push(solid(ScreenRect::new(dst.x + dst.width - 1.5, dst.y, 1.5, dst.height), bcol));
                }
                if pl.visual.texture_set_index == 199 { fg.extend(resolve_atlas_quad(cache.ui_atlas(), 199, pl.visual.texture_index.max(0) as usize, dst, pl.dw_color)); }
                else { out_icons.extend(resolve_item_icon_quad(&pl.visual, dst, (pl.dw_color, false), cache, vfs, gpu)); }
                if matches!(id, GridContainerId::SkillBelt(_)) && (0..10).contains(&pl.cell_x) {
                    let col = pl.cell_x as usize;
                    if self.selected_belt_slot == Some(col) {
                        // Active RMB skill highlight (`texture_set_index = 200` equivalent golden frame).
                        fg.push(solid(ScreenRect::new(dst.x, dst.y, dst.width, 2.0), 0xFFFF_DD33));
                        fg.push(solid(ScreenRect::new(dst.x, dst.y + dst.height - 2.0, dst.width, 2.0), 0xFFFF_DD33));
                        fg.push(solid(ScreenRect::new(dst.x, dst.y, 2.0, dst.height), 0xFFFF_DD33));
                        fg.push(solid(ScreenRect::new(dst.x + dst.width - 2.0, dst.y, 2.0, dst.height), 0xFFFF_DD33));
                    }
                    // `D6-13`: horizontal cooldown sweep (`width * frac`, matching `SGridControl`).
                    let frac = self.belt_cooldown_frac[col].clamp(0.0, 1.0);
                    if frac > 0.01 {
                        let cd_w = dst.width * frac;
                        fg.push(solid(ScreenRect::new(dst.x, dst.y, cd_w, dst.height), 0xAA00_0000));
                    }
                }
                if pl.dw_color == 0xFFFF_0000 { fg.push(solid(dst, 0x33FF_0000)); }
                else if pl.dw_color == 0xFFCC_5555 { fg.push(solid(dst, 0x26FF_2222)); }
                if !pl.visual.label_slice().is_empty() {
                    let dst_rect = ScreenRect::new(dst.x, dst.y + (dst.height - 14.0).max(0.0), dst.width, 14.0);
                    fg.push(UiDrawPrimitive::TextLabel { dst_rect, text_cp1252: pl.visual.label_slice().to_vec(), color_argb: pl.visual.label_color, shadow: true, align: TextAlign::Right, check_zero: false });
                }
            }
        }
        if let Some(ov) = overlay {
            if let Some((hid, hx, hy, [hw, hh], col)) = ov.hover_highlight.filter(|t| (t.4 & 0xFF00_0000) != 0) && let Some(g) = self.grid(hid) {
                let (r, cols, rows) = (self.container_rect(hid), g.cols.max(1) as f32, g.rows.max(1) as f32);
                fg.push(solid(ScreenRect::new(r.x + (hx as f32) * (r.width / cols), r.y + (hy as f32) * (r.height / rows), (hw.max(1) as f32) * (r.width / cols), (hh.max(1) as f32) * (r.height / rows)), col));
            }
            let (dw, dh) = ((ov.cursor_visual.cell_w.max(1) as f32) * 34.0, (ov.cursor_visual.cell_h.max(1) as f32) * 34.0);
            let cdst = ScreenRect::new(ov.cursor_xy[0] - dw * 0.5, ov.cursor_xy[1] - dh * 0.5, dw, dh);
            // `D6-13`: render dragged skill cursor icons (`texture_set_index == 199`) as well as `ItemIcon` (`526`)!
            if ov.cursor_visual.texture_set_index == 199 {
                fg.extend(resolve_atlas_quad(cache.ui_atlas(), 199, ov.cursor_visual.texture_index.max(0) as usize, cdst, 0xE0FF_FFFF));
            } else {
                out_icons.extend(resolve_item_icon_quad(&ov.cursor_visual, cdst, (0xE0FF_FFFF, true), cache, vfs, gpu));
            }
        }
        out_prims.extend(fg);
    }

    /// Translates all visible grids and `ItemIcon01..99.wyt` quads directly into [`DrawBatcher2D`].
    #[rustfmt::skip]
    pub fn emit_to_batcher(&mut self, batcher: &mut DrawBatcher2D, rc: &mut BatchRenderCtx<'_>, overlay: Option<DraggedCursorOverlay>) -> (usize, usize) {
        let (mut prims, mut icons) = (Vec::new(), Vec::new());
        self.emit_frame(rc.cache, rc.vfs, rc.gpu, overlay, &mut prims, &mut icons);
        let bg_end = prims.iter().take_while(|p| matches!(p, UiDrawPrimitive::SolidRect { color_argb: 0x8818_1C26, .. })).count();
        batcher.set_layer(1); translate_primitives_to_batcher(&prims[..bg_end], batcher, rc);
        for iq in &icons {
            batcher.set_layer(if iq.on_cursor { 4 } else { 2 });
            batcher.push_textured_quad(&TexturedQuad2D { texture: iq.handle, dst_rect: [iq.dst_rect.x, iq.dst_rect.y, iq.dst_rect.width, iq.dst_rect.height], uv_rect: iq.uv_rect, argb_color: iq.color_argb, rotation_rad: 0.0, blend_mode: BlendMode2D::Alpha });
        }
        batcher.set_layer(3); translate_primitives_to_batcher(&prims[bg_end..], batcher, rc);
        (prims.len(), icons.len())
    }
}

fn legend_border_color(legend: i16, sanc: i16) -> Option<u32> {
    match legend {
        116 => Some(0xCCFF_FFFF),
        117 => Some(0xCC55_5555),
        118 => Some(0xCCDD_3333),
        119 => Some(0xCC33_DD44),
        120 => Some(0xCC44_88FF),
        121 => Some(0xCCFF_DD33),
        122 => Some(0xCCBB_55FF),
        123 => Some(0xCCFF_77BB),
        124 => Some(0xCCFF_9933),
        125 => Some(0xCC44_FFEE),
        5..=8 => Some(0xCCFF_CC44),
        1..=4 => Some(0xAA66_BBFF),
        _ if sanc >= 9 => Some(0xAAFF_EE66),
        _ => None,
    }
}

fn solid(dst_rect: ScreenRect, color_argb: u32) -> UiDrawPrimitive {
    UiDrawPrimitive::SolidRect { dst_rect, color_argb }
}
