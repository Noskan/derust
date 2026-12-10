//! Pure-Rust arena-indexed `*.rc.bin` 2D UI widget hierarchy and renderer-agnostic draw primitives.

#![forbid(unsafe_code)]

pub mod controls;
pub mod rc_tree;

use tmclient_assets::rc_bin_parser::{RcControlKind, RcControlRecord};
use tmclient_assets::tex_set_atlas::UiTextureAtlas;

pub use controls::{
    ButtonState, ControlPayload, EditableTextControl, GridControl, ListBoxControl, ListRowItem, ProgressBarControl,
    TextAlign, TextControl,
};
pub use rc_tree::WidgetArena;

/// Single node inside [`WidgetArena`], linked to parent and children strictly by arena indices.
#[derive(Debug, Clone, PartialEq)]
pub struct WidgetNode {
    pub id: i32,
    pub parent_id: i32,
    pub parent_idx: Option<usize>,
    pub children: Vec<usize>,
    pub kind: RcControlKind,
    pub texture_set: i32,
    pub design_rect: ScreenRect,
    pub local_rect: ScreenRect,
    pub color_argb: u32,
    pub visible: bool,
    pub enabled: bool,
    pub selectable: bool,
    pub always_on_top: bool,
    pub payload: ControlPayload,
}

/// Axis-aligned 2D rectangle in logical screen pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ScreenRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ScreenRect {
    /// Constructs a [`ScreenRect`] from position and dimensions.
    #[must_use]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    /// Returns `true` when `(px, py)` falls inside `[x, x + width) x [y, y + height)`.
    #[must_use]
    pub fn contains(self, px: f32, py: f32) -> bool {
        self.width > 0.0
            && self.height > 0.0
            && (self.x..self.x + self.width).contains(&px)
            && (self.y..self.y + self.height).contains(&py)
    }

    /// Translates the rectangle origin by `(dx, dy)`.
    #[must_use]
    pub fn offset(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.width, self.height)
    }
}

/// Semantic WYD hardware/sprite cursor styles mapped to `UITextureSetList` Set `0` (`SCursor`, `D5-04`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(usize)]
pub enum WydCursorKind {
    #[default]
    Hand = 0,
    AttackSword = 1,
    Pickup = 2,
    NpcTalk = 3,
}

/// High-level semantic UI interaction event emitted by [`WidgetArena`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetEvent {
    ButtonClicked(i32),
    CheckBoxToggled { id: i32, checked: bool },
    ListSelected { id: i32, row: usize },
    TextSubmitted(i32),
    GridCellClicked { id: i32, row: usize, col: usize },
}

/// Renderer-agnostic 2D draw command consumed by `ui_render::DrawBatcher2D`.
#[derive(Debug, Clone, PartialEq)]
pub enum UiDrawPrimitive {
    SolidRect {
        dst_rect: ScreenRect,
        color_argb: u32,
    },
    SpriteQuad {
        texture_index: i32,
        src_rect: [i32; 4],
        dst_rect: ScreenRect,
        color_argb: u32,
    },
    ProgressBar {
        dst_rect: ScreenRect,
        ratio: f32,
        fill_color_argb: u32,
        bg_color_argb: u32,
        style: i32,
        texture_set: i32,
    },
    TextLabel {
        dst_rect: ScreenRect,
        text_cp1252: Vec<u8>,
        color_argb: u32,
        shadow: bool,
        align: TextAlign,
        check_zero: bool,
    },
    Preview3D {
        dst_rect: ScreenRect,
        obj_index: i32,
    },
}

/// Slices `src` up to its first NUL (`0x00`) byte.
#[must_use]
pub fn trim_nul_bytes(src: &[u8]) -> &[u8] {
    &src[..src.iter().position(|&b| b == 0).unwrap_or(src.len())]
}

/// Convenience builder for [`RcControlRecord`] entries (`meta = [control_type, id, parent_id, tex]`).
#[must_use]
pub fn make_rc_record([ct, id, pid, tex]: [i32; 4], [sx, sy, w, h]: [i32; 4]) -> RcControlRecord {
    let mut r = RcControlRecord {
        color: -1,
        ..RcControlRecord::default()
    };
    (r.control_type, r.id, r.parent_id, r.texture_set_or_obj_index) = (ct, id, pid, tex);
    (r.start_x, r.start_y, r.width, r.height) = (sx, sy, w, h);
    r
}

/// Convenience builder for single-line `EditableText` (`CTRL_TYPE_EDITABLETEXT = 13`) records.
#[must_use]
pub fn make_edit_record([id, pid, max_len, pw]: [i32; 4], rect: [i32; 4]) -> RcControlRecord {
    let mut r = make_rc_record([13, id, pid, -2], rect);
    (r.param_a, r.param_b, r.param_d) = (1, 0xAA22_2222_u32 as i32, 1);
    (r.edit_max_len, r.edit_password) = (max_len, pw);
    r
}

pub(crate) fn build_widget_node(r: &RcControlRecord, ui_strings: Option<&[[u8; 64]]>) -> Option<WidgetNode> {
    let kind = RcControlKind::from_i32(r.control_type)?;
    let passive = matches!(
        kind,
        RcControlKind::Panel | RcControlKind::Text | RcControlKind::ProgressBar | RcControlKind::Obj3D
    );
    let local_rect = ScreenRect::new(r.start_x as f32, r.start_y as f32, r.width as f32, r.height as f32);
    Some(WidgetNode {
        id: r.id,
        parent_id: r.parent_id,
        parent_idx: None,
        children: Vec::new(),
        kind,
        texture_set: r.texture_set_or_obj_index,
        design_rect: local_rect,
        local_rect,
        color_argb: r.color as u32,
        visible: true,
        enabled: true,
        selectable: !passive && (kind != RcControlKind::ListBox || r.param_d != 0),
        always_on_top: false,
        payload: ControlPayload::from_record(kind, r, ui_strings),
    })
}

/// Resolves a `UITextureSetList` entry (`>= 0` or `< -2`, matching `RenderDevice_Geom.cpp:26,336`)
/// into a [`UiDrawPrimitive::SpriteQuad`].
#[must_use]
pub fn resolve_atlas_quad(
    atlas: &UiTextureAtlas,
    raw_set: i32,
    sub_idx: usize,
    dst: ScreenRect,
    color_argb: u32,
) -> Option<UiDrawPrimitive> {
    let slot = (raw_set >= 0)
        .then_some(raw_set as usize)
        .or_else(|| (raw_set < -2).then_some(raw_set.unsigned_abs() as usize))?;
    let coords = atlas.get_set(slot)?;
    let c = *coords.get(sub_idx.min(coords.len().checked_sub(1)?))?;
    if c.texture_index < 0 || c.width <= 0 || c.height <= 0 {
        return None;
    }
    let w = if dst.width > 0.0 { dst.width } else { c.width as f32 };
    let h = if dst.height > 0.0 { dst.height } else { c.height as f32 };
    let dst_rect = ScreenRect::new(dst.x + (c.dest_x as f32), dst.y + (c.dest_y as f32), w, h);
    Some(UiDrawPrimitive::SpriteQuad {
        texture_index: c.texture_index,
        src_rect: [c.start_x, c.start_y, c.width, c.height],
        dst_rect,
        color_argb,
    })
}

fn emit_bg(tex: i32, sub: usize, rect: ScreenRect, col: u32, atlas: &UiTextureAtlas, out: &mut Vec<UiDrawPrimitive>) {
    // `SControl.cpp:367` & `RenderDevice_Geom.cpp:26-63`: textured `.rc.bin` sprites (`tex >= 0`
    // or `tex < -2`) always draw at full `0xFFFF_FFFF` tint, ignoring `.rc.bin` `dwColor`
    // (which is `0x0000_0000` on 13 controls and `0x7777_7777` on 478 controls in `FieldScene2.bin`).
    if let Some(quad) = resolve_atlas_quad(atlas, tex, sub, rect, 0xFFFF_FFFF) {
        out.push(quad);
    } else if (tex == -2 || tex == -1 || atlas.get_set(0).is_none()) && (col & 0xFF00_0000) != 0 {
        out.push(UiDrawPrimitive::SolidRect {
            dst_rect: rect,
            color_argb: col,
        });
    }
}

fn emit_text_box(
    bcol: Option<u32>,
    text_cp1252: Vec<u8>,
    (color_argb, shadow, align, check_zero): (u32, bool, TextAlign, bool),
    dst_rect: ScreenRect,
    out: &mut Vec<UiDrawPrimitive>,
) {
    if let Some(col) = bcol.filter(|&c| (c & 0xFF00_0000) != 0) {
        out.push(UiDrawPrimitive::SolidRect {
            dst_rect,
            color_argb: col,
        });
    }
    if !text_cp1252.is_empty() {
        out.push(UiDrawPrimitive::TextLabel {
            dst_rect,
            text_cp1252,
            color_argb,
            shadow,
            align,
            check_zero,
        });
    }
}

pub(crate) fn emit_node_draw(
    node: &WidgetNode,
    rect: ScreenRect,
    atlas: &UiTextureAtlas,
    focused_caret: bool,
    out: &mut Vec<UiDrawPrimitive>,
) {
    let (ts, col) = (node.texture_set, node.color_argb);
    match &node.payload {
        ControlPayload::Panel { .. } | ControlPayload::Grid(_) => emit_bg(ts, 0, rect, col, atlas, out),
        ControlPayload::Button {
            state, caption_cp1252, ..
        } => {
            if ts == -2 {
                let fill = (col != 0xFFFF_FFFF && (col >> 24) > 0x02)
                    .then_some(col)
                    .or(match state {
                        ButtonState::Hover => Some(0x24FF_E4A0),
                        ButtonState::Pressed => Some(0x3800_0000),
                        _ => None,
                    });
                if let Some(fc) = fill {
                    out.push(UiDrawPrimitive::SolidRect {
                        dst_rect: rect,
                        color_argb: fc,
                    });
                }
            } else {
                emit_bg(ts, state.atlas_sub_index(), rect, col, atlas, out);
            }
            let trimmed: Vec<u8> = caption_cp1252.iter().copied().skip_while(|&b| b == b' ').collect();
            let has_real_atlas = atlas.get_set(0).is_some();
            // Match `SButton` (`SControl_Buttons.cpp:37, 181-191`): only `ts == -1 || ts == -2`
            // (or synthetic headless arenas without an atlas) draw permanent button captions;
            // textured icon buttons (`ts >= 0 || ts < -2`) treat `caption_cp1252` as hover `m_pAltText`.
            if ts == -1 || ts == -2 || !has_real_atlas {
                let st = (0xFFFF_FFFF, true, TextAlign::Center, false);
                emit_text_box(None, trimmed, st, rect, out);
            } else if !trimmed.is_empty() && matches!(state, ButtonState::Hover | ButtonState::Pressed) {
                let tw = ((trimmed.len() as f32) * 7.2 + 10.0).max(36.0);
                let tx = (rect.x + rect.width - 10.0).max(2.0);
                let tr = ScreenRect::new(tx, (rect.y - 18.0).max(2.0), tw, 16.0);
                let st = (0xFFFF_FFFF, true, TextAlign::Center, false);
                emit_text_box(Some(0xDD1E_222E), trimmed, st, tr, out);
            }
        }
        ControlPayload::CheckBox { checked } => emit_bg(ts, usize::from(*checked), rect, col, atlas, out),
        ControlPayload::ProgressBar(pb) => out.push(UiDrawPrimitive::ProgressBar {
            dst_rect: rect,
            ratio: pb.ratio(),
            fill_color_argb: pb.progress_color_argb,
            bg_color_argb: col,
            style: pb.style,
            texture_set: ts,
        }),
        ControlPayload::Text(tc) => {
            let bc = tc.border.then_some(tc.border_color_argb);
            let st = (col, tc.shadow, tc.align, tc.check_zero);
            emit_text_box(bc, tc.text_cp1252.clone(), st, rect, out);
        }
        ControlPayload::EditableText(ed) => {
            let bc = ed.border.then_some(ed.border_color_argb);
            emit_text_box(bc, ed.display_bytes(), (col, ed.shadow, ed.align, false), rect, out);
            if focused_caret {
                let caret_x = (rect.x + 2.0 + (ed.cursor_pos as f32) * 6.5).min(rect.x + rect.width - 3.0);
                let caret_h = (rect.height - 4.0).clamp(8.0, 14.0);
                let caret_y = rect.y + ((rect.height - caret_h) * 0.5).max(1.0);
                out.push(UiDrawPrimitive::SolidRect {
                    dst_rect: ScreenRect::new(caret_x, caret_y, 1.5, caret_h),
                    color_argb: 0xFFFF_EEAA,
                });
            }
        }
        ControlPayload::ListBox(lb) => {
            emit_bg(ts, 0, rect, col, atlas, out);
            let rh = lb.row_height_for(rect.height);
            let visible = lb.rows.iter().enumerate().skip(lb.scroll_offset);
            for (vis, (idx, it)) in visible.take(lb.visible_count).enumerate() {
                let rr = ScreenRect::new(rect.x, rect.y + (vis as f32) * rh, rect.width, rh);
                let sel_bg = (lb.selected_row == Some(idx)).then_some(0x7777_7777);
                let st = (it.color_argb, true, TextAlign::Left, false);
                emit_text_box(sel_bg, it.label_cp1252.clone(), st, rr, out);
                if let Some((cur, max_v, fill_color_argb)) = it.busy_bar {
                    let ratio = ((cur.clamp(0, max_v.max(1)) as f32) / (max_v.max(1) as f32)).clamp(0.0, 1.0);
                    let right_pad = if it.badge_tex_set.is_some() { 42.0 } else { 22.0 };
                    let dst_rect = ScreenRect::new(rr.x + rr.width - right_pad, rr.y + 5.0, 18.0, 6.0);
                    out.push(UiDrawPrimitive::ProgressBar {
                        dst_rect,
                        ratio,
                        fill_color_argb,
                        bg_color_argb: 0xFF22_2222,
                        style: 1,
                        texture_set: -1,
                    });
                }
                if let Some(bset) = it.badge_tex_set {
                    let br = ScreenRect::new(rr.x + rr.width - 22.0, rr.y + 1.0, 16.0, 16.0);
                    emit_bg(bset, 0, br, 0xFFFF_FFFF, atlas, out);
                }
            }
        }
        ControlPayload::Obj3D { obj_index } => out.push(UiDrawPrimitive::Preview3D {
            dst_rect: rect,
            obj_index: *obj_index,
        }),
    }
}

/// Serializes [`RcControlRecord`] items into exact little-endian `ReadRCBin` `.rc.bin` wire bytes.
#[must_use]
pub fn encode_rc_bin_records(records: &[RcControlRecord]) -> Vec<u8> {
    let mut out = Vec::with_capacity(records.len() * 64);
    for r in records {
        let Some(kind) = RcControlKind::from_i32(r.control_type) else {
            continue;
        };
        let (id, p, t, x, y) = (r.id, r.parent_id, r.texture_set_or_obj_index, r.start_x, r.start_y);
        let (w, h, col, a, b, c, d, e) = (
            r.width, r.height, r.color, r.param_a, r.param_b, r.param_c, r.param_d, r.param_e,
        );
        let (ml, pw) = (r.edit_max_len, r.edit_password);
        let ed = [13, id, p, t, x, y, w, h, col, a, b, d, e, ml, pw];
        let hdr: &[i32] = match kind {
            RcControlKind::Panel => &[1, id, p, t, x, y, w, h, col, a, b],
            RcControlKind::Button => &[2, id, p, t, x, y, w, h, col, b, c],
            RcControlKind::CheckBox => &[3, id, p, t, x, y, w, h, col],
            RcControlKind::ListBox => &[6, id, p, t, b, c, x, y, w, h, col, a, d, e],
            RcControlKind::ProgressBar => &[10, id, p, t, c, d, x, y, w, h, b, col, a],
            RcControlKind::Text => &[12, id, p, t, x, y, w, h, col, a, b, d, e, c],
            RcControlKind::EditableText => &ed,
            RcControlKind::Obj3D => &[15, id, p, t, x, y, w, h],
            RcControlKind::Grid => &[16, id, p, t, x, y, w, h, b, c, a],
        };
        for &word in hdr {
            out.extend_from_slice(&word.to_le_bytes());
        }
        if kind == RcControlKind::EditableText {
            let mut fixed = r.edit_initial_str;
            fixed[127] = 0;
            out.extend_from_slice(&fixed);
        }
    }
    out
}
