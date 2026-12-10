//! `ItemHelp.dat` / `MixHelp.dat` / `strdef.bin` tooltip asset loader, `TooltipContext` hover
//! evaluator (`tmclient_inventory::tooltip::evaluate_tooltip_hover`), and viewport-clamped
//! colored 14-line `TooltipPanel` -> `UiDrawPrimitive` renderer (`FieldTooltipRenderer`).

#![forbid(unsafe_code)]

use tmclient_common::{
    basedef_help::{
        ITEMHELP_ENTRY_BYTES, MIXHELP_ENTRY_BYTES, RawItemHelpView, RawMixHelpView, read_item_help_into_raw,
        read_mix_help_into_raw,
    },
    basedef_loaders::{MESSAGE_TABLE_BYTES, decode_message_bin_raw},
    item_soa::ItemTableSoA,
    types::{ItemListEntry, MAX_ITEMLIST, Mob, SpellEntry},
};
use tmclient_inventory::{
    cp1252_fmt::MessageTableView,
    grid_bits::InventoryGrid,
    tooltip::{TooltipContext, evaluate_tooltip_hover},
    tooltip_special::{CapsuleInfo, TooltipPanel},
};

use super::grids_view::{FieldGridsManager, GridContainerId};
use crate::{
    bootstrap::ClientBootstrapData,
    ui_render::Cp1252FontAtlas,
    vfs::AssetVfs,
    widgets::{ScreenRect, TextAlign, UiDrawPrimitive},
};

/// Exclusive upper bound on virtual `MixHelp` item indices (`10000..11500`).
pub const MAX_MIXHELP_INDEX: usize = 11_500;
/// Translucent dark background, crisp border, and header divider colors of the tooltip box.
pub const TOOLTIP_BG_ARGB: u32 = 0xDC0E_121B;
pub const TOOLTIP_BORDER_ARGB: u32 = 0xFF5A_6882;
pub const TOOLTIP_DIVIDER_ARGB: u32 = 0x775A_6882;

const ITEMHELP_PATHS: [&str; 4] = [
    "itemhelp.dat",
    "ItemHelp.dat",
    "Lang/PT/itemhelp.dat",
    "Lang/EN/itemhelp.dat",
];
const MIXHELP_PATHS: [&str; 4] = [
    "Mixhelp.dat",
    "MixHelp.dat",
    "Lang/PT/Mixhelp.dat",
    "Lang/EN/Mixhelp.dat",
];
const STRDEF_PATHS: [&str; 4] = [
    "UI/strdef.bin",
    "strdef.bin",
    "Lang/PT/strdef.bin",
    "Lang/EN/strdef.bin",
];

/// Decoded `ItemHelp.dat`, `MixHelp.dat`, and `strdef.bin` backing buffers loaded from [`AssetVfs`].
#[derive(Clone)]
pub struct HelpTablesData {
    pub raw_item_help: Vec<u8>,
    pub raw_mix_help: Vec<u8>,
    pub raw_strdef: Vec<u8>,
    pub item_help_blocks: usize,
    pub mix_help_blocks: usize,
    pub has_strdef: bool,
}

impl Default for HelpTablesData {
    fn default() -> Self {
        Self {
            raw_item_help: vec![0_u8; MAX_ITEMLIST * ITEMHELP_ENTRY_BYTES],
            raw_mix_help: vec![0_u8; MAX_MIXHELP_INDEX * MIXHELP_ENTRY_BYTES],
            raw_strdef: vec![0_u8; MESSAGE_TABLE_BYTES],
            item_help_blocks: 0,
            mix_help_blocks: 0,
            has_strdef: false,
        }
    }
}

impl HelpTablesData {
    /// Loads `ItemHelp.dat`, `MixHelp.dat`, and `strdef.bin` case-insensitively from `vfs`.
    #[must_use]
    pub fn load(vfs: &AssetVfs) -> Self {
        let mut out = Self::default();
        if let Some(b) = ITEMHELP_PATHS.into_iter().find_map(|p| vfs.read(p).ok()) {
            out.item_help_blocks = read_item_help_into_raw(&b, &mut out.raw_item_help, MAX_ITEMLIST);
        }
        if let Some(b) = MIXHELP_PATHS.into_iter().find_map(|p| vfs.read(p).ok()) {
            out.mix_help_blocks = read_mix_help_into_raw(&b, &mut out.raw_mix_help, MAX_MIXHELP_INDEX);
        }
        if let Some(b) = STRDEF_PATHS.into_iter().find_map(|p| vfs.read(p).ok()) {
            if decode_message_bin_raw(&b, &mut out.raw_strdef) {
                out.has_strdef = true;
            } else if b.len() == MESSAGE_TABLE_BYTES {
                let xor = b.starts_with(&[0x5A; 16]);
                out.raw_strdef
                    .iter_mut()
                    .zip(b.iter())
                    .for_each(|(d, &s)| *d = if xor { s ^ 0x5A } else { s });
                out.has_strdef = true;
            }
        }
        out
    }

    /// Zero-copy [`RawItemHelpView`] over `ItemHelp.dat`.
    #[inline]
    #[must_use]
    pub fn item_help(&self) -> RawItemHelpView<'_> {
        RawItemHelpView::new(&self.raw_item_help)
    }

    /// Zero-copy [`RawMixHelpView`] over `MixHelp.dat`.
    #[inline]
    #[must_use]
    pub fn mix_help(&self) -> RawMixHelpView<'_> {
        RawMixHelpView::new(&self.raw_mix_help)
    }

    /// Zero-copy [`MessageTableView`] over `strdef.bin`.
    #[inline]
    #[must_use]
    pub fn messages(&self) -> MessageTableView<'_> {
        MessageTableView::new(&self.raw_strdef)
    }
}

/// Borrowed gameplay state required to evaluate [`TooltipContext`] for hovered items and skills.
pub struct TooltipEvalEnv<'a> {
    pub mob: &'a Mob,
    pub original_face: i32,
    pub skill_bonus: i16,
    pub tax: i32,
    pub is_mp: i32,
    pub server_time: u32,
    pub weather: i32,
    pub human_pos: [f32; 2],
    pub my_human_id: u16,
    pub char_id: u16,
    pub weapon_damage: i32,
    pub items: &'a [ItemListEntry],
    pub item_soa: Option<&'a ItemTableSoA>,
    pub spells: &'a [SpellEntry],
}

impl<'a> TooltipEvalEnv<'a> {
    /// Builds a standard [`TooltipEvalEnv`] from `mob`, [`ClientBootstrapData`], `tax`, and `server_time`.
    #[must_use]
    #[rustfmt::skip]
    pub fn for_boot(mob: &'a Mob, boot: &'a ClientBootstrapData, tax: i32, server_time: u32) -> Self {
        Self {
            mob, original_face: i32::from(mob.equip[0].index), skill_bonus: 0, tax, is_mp: 0, server_time,
            weather: 0, human_pos: [2100.0, 2100.0], my_human_id: 1, char_id: 1,
            weapon_damage: mob.current_score.damage, items: &boot.items, item_soa: Some(&boot.item_soa), spells: &boot.spells,
        }
    }
}

/// Stateful 14-line field tooltip controller and viewport-clamped [`UiDrawPrimitive`] emitter.
#[derive(Default)]
pub struct FieldTooltipRenderer {
    pub panel: TooltipPanel,
    pub help: HelpTablesData,
    pub capsules: Vec<CapsuleInfo>,
    pub active: bool,
    pub anchor_xy: [f32; 2],
    pub hovered_cell: Option<(GridContainerId, i32, i32)>,
    pub last_box_rect: ScreenRect,
}

impl FieldTooltipRenderer {
    /// Loads `ItemHelp.dat`, `MixHelp.dat`, and `strdef.bin` from `vfs` and initializes an idle tooltip.
    #[must_use]
    pub fn new(vfs: &AssetVfs) -> Self {
        Self::from_help(HelpTablesData::load(vfs))
    }

    /// Wraps pre-loaded [`HelpTablesData`] in an idle tooltip renderer.
    #[must_use]
    pub fn from_help(help: HelpTablesData) -> Self {
        Self {
            help,
            ..Self::default()
        }
    }

    /// Hides the tooltip panel.
    pub fn clear(&mut self) {
        (self.active, self.hovered_cell) = (false, None);
    }

    /// Evaluates [`evaluate_tooltip_hover`] directly on `grid` at `(cx, cy)` anchored at `anchor_xy`.
    #[rustfmt::skip]
    pub fn evaluate_grid_cell(&mut self, grid: &mut InventoryGrid, (cx, cy): (i32, i32), anchor_xy: [f32; 2], e: &TooltipEvalEnv<'_>, out_packets: &mut Vec<Vec<u8>>) -> bool {
        let ctx = TooltipContext {
            mob: e.mob, original_face: e.original_face, skill_bonus: e.skill_bonus, tax: e.tax, is_mp: e.is_mp,
            is_undo_shoplist: false, event_coupon_open: false, repurchase_indices: [0; 10], server_time: e.server_time,
            weather: e.weather, human_pos: e.human_pos, my_human_id: e.my_human_id, char_id: e.char_id,
            weapon_damage: e.weapon_damage, need_update: true, items: e.items, item_soa: e.item_soa, spells: e.spells,
            item_help: self.help.item_help(), mix_help: self.help.mix_help(), capsules: &self.capsules, msgs: self.help.messages(),
        };
        self.anchor_xy = anchor_xy;
        self.active = evaluate_tooltip_hover(&mut self.panel, grid, cx, cy, true, &ctx, out_packets) == 1
            && !self.panel.name.text.as_bytes().is_empty();
        self.active
    }

    /// Hit-tests `cursor_xy` against `grids` (suppressing tooltips while `is_dragging`) and evaluates hover.
    #[rustfmt::skip]
    pub fn evaluate_cursor(&mut self, grids: &mut FieldGridsManager, cursor_xy: [f32; 2], is_dragging: bool, env: &TooltipEvalEnv<'_>, out_packets: &mut Vec<Vec<u8>>) -> bool {
        let hit = (!is_dragging).then(|| grids.hit_test_cell(cursor_xy[0], cursor_xy[1])).flatten();
        let Some((cid, cx, cy, _)) = hit.filter(|&(c, ..)| !matches!(c, GridContainerId::CarryPage(p) if !grids.is_carry_page_unlocked(p))) else {
            self.clear();
            return false;
        };
        let Some(grid) = grids.grid_mut(cid) else { self.clear(); return false; };
        let shown = self.evaluate_grid_cell(grid, (cx, cy), cursor_xy, env, out_packets);
        self.hovered_cell = shown.then_some((cid, cx, cy));
        shown
    }

    /// Returns all non-empty `(text_cp1252, color_argb)` body/option/price/timer lines from `params[0..14]`.
    #[must_use]
    pub fn populated_body_lines(&self) -> Vec<(&[u8], u32)> {
        self.panel
            .params
            .iter()
            .filter_map(|l| {
                let b = l.text.as_bytes();
                b.iter().any(|&c| c != b' ' && c != 0).then_some((b, l.color))
            })
            .collect()
    }

    /// Computes the outer tooltip rectangle clamped strictly inside `[0.0..vp_w, 0.0..vp_h]`.
    #[must_use]
    #[rustfmt::skip]
    pub fn compute_clamped_box(&self, [vp_w, vp_h]: [f32; 2], font: Option<&Cp1252FontAtlas>) -> ScreenRect {
        let measure = |b: &[u8]| font.map_or((b.len() as f32) * 7.0, |f| f.measure_cp1252_width(b, 1.0));
        let (line_h, body) = (font.map_or(15.0, |f| f.line_height_px().max(14.0)), self.populated_body_lines());
        let max_w = body.iter().map(|(b, _)| measure(b)).fold(measure(self.panel.name.text.as_bytes()), f32::max).max(120.0);
        let box_w = (max_w + 18.0).min(vp_w.max(1.0));
        let body_h = if body.is_empty() { 0.0 } else { 6.0 + (body.len() as f32) * line_h };
        let box_h = (14.0 + line_h + body_h).min(vp_h.max(1.0));
        let mut x = self.anchor_xy[0] + 14.0;
        let mut y = self.anchor_xy[1] + 14.0;
        if x + box_w > vp_w { x = (self.anchor_xy[0] - box_w - 8.0).max(0.0); }
        if y + box_h > vp_h { y = (self.anchor_xy[1] - box_h - 8.0).max(0.0); }
        ScreenRect::new(x.clamp(0.0, (vp_w - box_w).max(0.0)), y.clamp(0.0, (vp_h - box_h).max(0.0)), box_w, box_h)
    }

    /// Emits the translucent box, border, colored header, and all populated colored CP1252 lines.
    #[rustfmt::skip]
    pub fn emit_draw_primitives(&mut self, viewport_wh: [f32; 2], font: Option<&Cp1252FontAtlas>, out: &mut Vec<UiDrawPrimitive>) -> Option<ScreenRect> {
        if !self.active || self.panel.name.text.as_bytes().is_empty() { return None; }
        let (line_h, r) = (font.map_or(15.0, |f| f.line_height_px().max(14.0)), self.compute_clamped_box(viewport_wh, font));
        self.last_box_rect = r;
        out.push(UiDrawPrimitive::SolidRect { dst_rect: r, color_argb: TOOLTIP_BORDER_ARGB });
        out.push(UiDrawPrimitive::SolidRect { dst_rect: ScreenRect::new(r.x + 1.0, r.y + 1.0, (r.width - 2.0).max(1.0), (r.height - 2.0).max(1.0)), color_argb: TOOLTIP_BG_ARGB });
        out.push(mk_label(ScreenRect::new(r.x + 6.0, r.y + 5.0, (r.width - 12.0).max(1.0), line_h), self.panel.name.text.as_bytes().to_vec(), self.panel.name.color | 0xFF00_0000, TextAlign::Center));
        let body: Vec<(Vec<u8>, u32)> = self.populated_body_lines().into_iter().map(|(b, c)| (b.to_vec(), c | 0xFF00_0000)).collect();
        if !body.is_empty() {
            let div_y = r.y + 7.0 + line_h;
            out.push(UiDrawPrimitive::SolidRect { dst_rect: ScreenRect::new(r.x + 5.0, div_y, (r.width - 10.0).max(1.0), 1.0), color_argb: TOOLTIP_DIVIDER_ARGB });
            for (row, (txt, col)) in body.into_iter().enumerate() {
                out.push(mk_label(ScreenRect::new(r.x + 7.0, div_y + 4.0 + (row as f32) * line_h, (r.width - 14.0).max(1.0), line_h), txt, col, TextAlign::Left));
            }
        }
        Some(r)
    }
}

fn mk_label(dst_rect: ScreenRect, text_cp1252: Vec<u8>, color_argb: u32, align: TextAlign) -> UiDrawPrimitive {
    UiDrawPrimitive::TextLabel {
        dst_rect,
        text_cp1252,
        color_argb,
        shadow: true,
        align,
        check_zero: false,
    }
}
