//! Safe `SGridControlItem` visual metadata resolver (`SGrid.cpp:786-909`).

use tmclient_common::basedef_help::RawMixHelpView;
use tmclient_common::effects::{EF_GRID, EF_POS};
use tmclient_common::item_ability::get_item_ability;
use tmclient_common::item_sanc::{get_item_amount, get_item_color_effect, get_item_sanc, get_item_ten_color};
use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST};

use crate::grid_bits::item_grid_dimensions;

/// Resolved visual icon, cell footprint, refinement badge, and overlay label for a grid item.
///
/// # Examples
/// ```
/// use tmclient_common::basedef_help::{MIXHELP_ENTRY_BYTES, RawMixHelpView};
/// use tmclient_common::types::{Item, ItemListEntry, MAX_ITEMLIST};
/// use tmclient_inventory::item_visual::resolve_grid_item_visual;
///
/// let items = vec![ItemListEntry::default(); MAX_ITEMLIST];
/// let icons = vec![0i32; MAX_ITEMLIST];
/// let mut mix_raw = vec![0u8; 10010 * MIXHELP_ENTRY_BYTES];
/// let off = 10005 * MIXHELP_ENTRY_BYTES + 36;
/// mix_raw[off..off + 4].copy_from_slice(&12i32.to_le_bytes());
/// let mut virtual_item = Item::empty();
/// virtual_item.index = 10005;
///
/// let vis = resolve_grid_item_visual(&virtual_item, &items, &icons, RawMixHelpView::new(&mix_raw));
/// assert_eq!(vis.texture_set_index, 526);
/// assert_eq!(vis.texture_index, 11);
/// assert_eq!(vis.legend, 0);
/// ```
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridItemVisual {
    /// 3D mesh ID (`n3DObjIndex`, `0` when virtual item `>= 6500`).
    pub mesh_index: i16,
    /// Footprint width in grid cells (`1..=2`).
    pub cell_w: i32,
    /// Footprint height in grid cells (`1..=4`).
    pub cell_h: i32,
    /// Sprite texture set ID (`199` for skills, `526` for items).
    pub texture_set_index: i32,
    /// Zero-based sprite frame index (`nTextureIndex`).
    pub texture_index: i32,
    /// Border rarity / dye / `+10..+15` tint code (`sLegend`).
    pub legend: i16,
    /// Multi-texture glow sanc tier (`0..=9`, `sSanc`).
    pub sanc: i16,
    /// Inline ASCII stack/refinement badge (`"%2d"` or `"+%d"`).
    pub label_bytes: [u8; 16],
    /// Length of `label_bytes` before NUL.
    pub label_len: u8,
    /// Font color of `label_bytes` (`0xFFFFFFFF` or `0xFFFFFF55`).
    pub label_color: u32,
}

impl GridItemVisual {
    /// Returns the formatted badge slice (`""`, `" 5"`, `"+9"`, `"+11"`, etc.).
    #[must_use]
    pub fn label_slice(&self) -> &[u8] {
        &self.label_bytes[..usize::from(self.label_len)]
    }
}

fn write_two_digit_amount(buf: &mut [u8; 16], amount: i32) -> u8 {
    let s = format!("{amount:2}");
    let b = s.as_bytes();
    let n = b.len().min(15);
    buf[..n].copy_from_slice(&b[..n]);
    n as u8
}

fn write_plus_sanc(buf: &mut [u8; 16], sanc: i32) -> u8 {
    let s = format!("+{sanc}");
    let b = s.as_bytes();
    let n = b.len().min(15);
    buf[..n].copy_from_slice(&b[..n]);
    n as u8
}

/// Resolves all visual fields of `SGridControlItem::SGridControlItem` with full bounds safety.
///
/// Fixes the legacy out-of-bounds `g_pItemList[6500..11600]` and `g_itemicon[6500..11600]` reads
/// when constructing virtual `MixHelp` (`6501..11500`) or `Mission` (`11500..=11600`) items.
#[must_use]
pub fn resolve_grid_item_visual(
    item: &Item,
    items: &[ItemListEntry],
    item_icons: &[i32],
    mix_help: RawMixHelpView<'_>,
) -> GridItemVisual {
    let mut out = GridItemVisual {
        label_color: 0xFFFF_FFFF,
        ..GridItemVisual::default()
    };
    let idx = i32::from(item.index);
    if !(0..=11600).contains(&idx) {
        return out;
    }
    let uidx = idx as usize;
    let in_item_list = uidx < MAX_ITEMLIST && uidx < items.len();

    out.mesh_index = if in_item_list { items[uidx].index_mesh } else { 0 };

    let size_idx = get_item_ability(items, item, EF_GRID);
    let (cw, ch) = item_grid_dimensions(size_idx);
    out.cell_w = cw;
    out.cell_h = ch;

    if (5000..=5102).contains(&idx) || (5400..=5447).contains(&idx) {
        out.texture_set_index = 199;
        out.texture_index = if in_item_list {
            i32::from(items[uidx].index_texture)
        } else {
            0
        };
        return out;
    }

    out.texture_set_index = 526;
    out.texture_index = if idx > 6500 && idx < 11500 {
        mix_help.icon_at(uidx) - 1
    } else if (11500..=11600).contains(&idx) {
        let m_idx = idx - 11500;
        if m_idx >= 50 { 13 } else { m_idx + 900 }
    } else {
        item_icons.get(uidx).copied().unwrap_or(0) - 1
    };

    let mut amount = get_item_amount(item);
    if (2330..2390).contains(&idx) {
        amount = 0;
    }
    if amount > 0 {
        out.label_len = write_two_digit_amount(&mut out.label_bytes, amount);
    }

    out.legend = if in_item_list { items[uidx].grade } else { 0 };
    let unique = if in_item_list { items[uidx].unique } else { 0 };

    let mut multi_tex = get_item_sanc(item);
    let item_pos = get_item_ability(items, item, EF_POS);

    if multi_tex > 0 && item_pos > 0 {
        out.label_bytes = [0u8; 16];
        out.label_len = write_plus_sanc(&mut out.label_bytes, multi_tex);
        out.label_color = if !(1..=9).contains(&multi_tex) {
            0xFFFF_FF55
        } else {
            0xFFFF_FFFF
        };
    }

    if multi_tex > 12 {
        multi_tex = 12;
    }
    if (unique == 51 || out.legend != 0) && out.legend <= 4 && multi_tex > 9 {
        let ten = (get_item_ten_color(item) & 0xFF) as i16;
        out.legend = ten + 4;
    }
    if multi_tex > 9 {
        multi_tex = 9;
    }
    if item_pos > 0 {
        out.sanc = multi_tex as i16;
    }

    let col_eff = get_item_color_effect(item);
    if (116..=125).contains(&col_eff) {
        out.legend = col_eff as i16;
    }
    if (2330..2390).contains(&idx) {
        out.legend = 0;
    }
    out
}
