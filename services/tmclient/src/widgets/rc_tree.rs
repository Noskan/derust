//! Arena-indexed (`Vec<WidgetNode>`, zero raw pointers) UI widget hierarchy, top-down
//! z-order mouse hit-testing, Tab focus cycling, and renderer-agnostic draw emission.

#![forbid(unsafe_code)]

use tmclient_assets::error::AssetError;
use tmclient_assets::rc_bin_parser::{RcControlKind, RcControlRecord, parse_rc_bin};
use tmclient_assets::tex_set_atlas::UiTextureAtlas;

pub use super::WidgetNode;
use super::controls::{ButtonState, ControlPayload, ListRowItem};
use super::{ScreenRect, UiDrawPrimitive, WidgetEvent, build_widget_node, emit_node_draw, trim_nul_bytes};

/// Memory-safe 2D UI control tree backed by a flat `Vec<WidgetNode>`.
#[derive(Debug, Clone, Default)]
pub struct WidgetArena {
    pub nodes: Vec<WidgetNode>,
    roots: Vec<usize>,
    focused_idx: Option<usize>,
    pressed_idx: Option<usize>,
    hovered_idx: Option<usize>,
    caret_visible: bool,
}

impl WidgetArena {
    /// Parses a binary `.rc.bin` layout via [`parse_rc_bin`] and builds a linked [`WidgetArena`].
    pub fn from_rc_bin(buf: &[u8], ui_strings: Option<&[[u8; 64]]>) -> Result<Self, AssetError> {
        Ok(Self::from_records(&parse_rc_bin(buf)?, ui_strings))
    }

    /// Populates a [`WidgetArena`] from already-parsed [`RcControlRecord`] entries.
    #[must_use]
    pub fn from_records(records: &[RcControlRecord], ui_strings: Option<&[[u8; 64]]>) -> Self {
        let mut nodes: Vec<_> = records
            .iter()
            .filter_map(|r| build_widget_node(r, ui_strings))
            .collect();
        let meta: Vec<_> = nodes.iter().map(|n| (n.id, n.parent_id, n.kind)).collect();
        let mut roots = Vec::new();
        for (idx, &(id, pid, _)) in meta.iter().enumerate() {
            // Prefer a preceding Panel node on duplicate `.rc.bin` IDs (e.g. `65686`, `73729`)
            // so panel children never attach to a sibling Button sharing the same numeric ID.
            let p_prev_panel = (pid != 0)
                .then(|| {
                    meta[..idx]
                        .iter()
                        .rposition(|x| x.0 == pid && x.2 == RcControlKind::Panel)
                })
                .flatten();
            let p_prev = (pid != 0)
                .then(|| meta[..idx].iter().rposition(|x| x.0 == pid))
                .flatten();
            let p_any_panel = (pid != 0)
                .then(|| {
                    meta.iter()
                        .position(|x| x.0 == pid && x.0 != id && x.2 == RcControlKind::Panel)
                })
                .flatten();
            let p_any = (pid != 0)
                .then(|| meta.iter().position(|x| x.0 == pid && x.0 != id))
                .flatten();
            if let Some(pidx) = p_prev_panel.or(p_prev).or(p_any_panel).or(p_any) {
                nodes[idx].parent_idx = Some(pidx);
                nodes[pidx].children.push(idx);
            } else {
                roots.push(idx);
            }
        }
        Self {
            nodes,
            roots,
            ..Self::default()
        }
    }

    /// Number of controls stored in the arena.
    #[must_use]
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Returns `true` when the arena has zero controls.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Finds the arena index of the first control matching `id`.
    #[must_use]
    pub fn find_idx(&self, id: i32) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id)
    }

    /// Finds the arena index of the first control matching both `id` and `kind`
    /// (resolving `.rc.bin` duplicate IDs such as `65686`, `65687`, `73729`).
    #[must_use]
    pub fn find_idx_by_kind(&self, id: i32, kind: RcControlKind) -> Option<usize> {
        self.nodes.iter().position(|n| n.id == id && n.kind == kind)
    }

    /// Borrows the control with `id`, if present.
    #[must_use]
    pub fn get(&self, id: i32) -> Option<&WidgetNode> {
        self.find_idx(id).map(|i| &self.nodes[i])
    }

    /// Borrows the control matching both `id` and `kind`, if present.
    #[must_use]
    pub fn get_by_kind(&self, id: i32, kind: RcControlKind) -> Option<&WidgetNode> {
        self.find_idx_by_kind(id, kind).map(|i| &self.nodes[i])
    }

    /// Mutably borrows the control with `id`, if present.
    pub fn get_mut(&mut self, id: i32) -> Option<&mut WidgetNode> {
        self.find_idx(id).map(|i| &mut self.nodes[i])
    }

    /// Mutably borrows the control matching both `id` and `kind`, if present.
    pub fn get_mut_by_kind(&mut self, id: i32, kind: RcControlKind) -> Option<&mut WidgetNode> {
        self.find_idx_by_kind(id, kind).map(|i| &mut self.nodes[i])
    }

    /// Resolves the absolute screen-space rectangle of the control matching `id` and `kind`.
    #[must_use]
    pub fn screen_rect_by_id_and_kind(&self, id: i32, kind: RcControlKind) -> Option<ScreenRect> {
        self.find_idx_by_kind(id, kind).map(|i| self.screen_rect(i))
    }

    /// Resolves the absolute screen-space rectangle of `idx` by summing ancestor offsets.
    #[must_use]
    pub fn screen_rect(&self, idx: usize) -> ScreenRect {
        let Some(base) = self.nodes.get(idx) else {
            return ScreenRect::default();
        };
        let (mut rect, mut cur) = (base.local_rect, base.parent_idx);
        for _ in 0..self.nodes.len() {
            let Some(pidx) = cur else { break };
            rect = rect.offset(self.nodes[pidx].local_rect.x, self.nodes[pidx].local_rect.y);
            cur = self.nodes[pidx].parent_idx;
        }
        rect
    }

    /// Resolves the absolute screen-space rectangle of control `id`.
    #[must_use]
    pub fn screen_rect_by_id(&self, id: i32) -> Option<ScreenRect> {
        self.find_idx(id).map(|i| self.screen_rect(i))
    }

    fn chain_pred(&self, idx: usize, pred: fn(&WidgetNode) -> bool) -> bool {
        let mut cur = Some(idx);
        for _ in 0..=self.nodes.len() {
            let Some(i) = cur else { return true };
            let Some(n) = self.nodes.get(i).filter(|n| pred(n)) else {
                return false;
            };
            cur = n.parent_idx;
        }
        false
    }

    /// Returns `true` if `idx` and every ancestor in its parent chain are `visible`.
    #[must_use]
    pub fn is_effectively_visible(&self, idx: usize) -> bool {
        self.chain_pred(idx, |n| n.visible)
    }

    /// Returns `true` if `idx` and every ancestor in its parent chain are `enabled`.
    #[must_use]
    pub fn is_effectively_enabled(&self, idx: usize) -> bool {
        self.chain_pred(idx, |n| n.enabled)
    }

    fn can_focus(&self, i: usize) -> bool {
        self.nodes[i].kind == RcControlKind::EditableText
            && self.is_effectively_visible(i)
            && self.is_effectively_enabled(i)
    }

    /// Returns the control `id` of the currently focused `EditableText`, if any.
    #[must_use]
    pub fn focused_id(&self) -> Option<i32> {
        self.focused_idx.and_then(|i| self.nodes.get(i)).map(|n| n.id)
    }

    /// Sets keyboard focus to `id` (when it is a visible & enabled `EditableText`) or clears focus.
    pub fn set_focused_id(&mut self, id: Option<i32>) -> bool {
        let Some(tid) = id else {
            self.focused_idx = None;
            return true;
        };
        let hit = self.find_idx(tid).filter(|&i| self.can_focus(i));
        if hit.is_some() {
            self.focused_idx = hit;
        }
        hit.is_some()
    }

    /// Cycles keyboard focus (`VK_TAB`) across visible and enabled `EditableText` controls.
    pub fn cycle_focus_tab(&mut self) -> Option<i32> {
        let cands: Vec<usize> = (0..self.nodes.len()).filter(|&i| self.can_focus(i)).collect();
        let Some(&first) = cands.first() else {
            self.focused_idx = None;
            return None;
        };
        let cur_pos = self.focused_idx.and_then(|c| cands.iter().position(|&x| x == c));
        let next = cur_pos.map_or(first, |p| cands[(p + 1) % cands.len()]);
        self.focused_idx = Some(next);
        Some(self.nodes[next].id)
    }

    /// Updates `visible` on control `id`, clearing focus/press state if hidden.
    pub fn set_visible(&mut self, id: i32, visible: bool) -> bool {
        let Some(idx) = self.find_idx(id) else { return false };
        self.nodes[idx].visible = visible;
        self.focused_idx = self.focused_idx.filter(|&f| self.is_effectively_visible(f));
        self.pressed_idx = self.pressed_idx.filter(|&p| self.is_effectively_visible(p));
        true
    }

    /// Updates `enabled` on control `id`, syncing button visual state automatically.
    pub fn set_enabled(&mut self, id: i32, enabled: bool) -> bool {
        use ButtonState as BS;
        let Some(idx) = self.find_idx(id) else { return false };
        self.nodes[idx].enabled = enabled;
        if let ControlPayload::Button { state, .. } = &mut self.nodes[idx].payload {
            *state = if enabled { BS::Normal } else { BS::Disabled };
        }
        true
    }

    /// Sets CP1252 text on a `Text`, `EditableText`, or `Button` control.
    pub fn set_text_bytes(&mut self, id: i32, text: &[u8]) -> bool {
        let Some(node) = self.get_mut(id) else { return false };
        let clean = trim_nul_bytes(text);
        match &mut node.payload {
            ControlPayload::Text(tc) => tc.text_cp1252 = clean.to_vec(),
            ControlPayload::Button { caption_cp1252, .. } => *caption_cp1252 = clean.to_vec(),
            ControlPayload::EditableText(ed) => ed.set_bytes(clean),
            _ => return false,
        }
        true
    }

    /// Reads the raw CP1252 bytes of a `Text`, `EditableText`, or `Button` control.
    #[must_use]
    pub fn text_bytes(&self, id: i32) -> Option<&[u8]> {
        match &self.get(id)?.payload {
            ControlPayload::Text(tc) => Some(&tc.text_cp1252),
            ControlPayload::Button { caption_cp1252, .. } => Some(caption_cp1252),
            ControlPayload::EditableText(ed) => Some(ed.raw_bytes()),
            _ => None,
        }
    }

    /// Replaces the rows of a `ListBox` control.
    pub fn set_list_rows(&mut self, id: i32, rows: Vec<ListRowItem>) -> bool {
        let Some(ControlPayload::ListBox(lb)) = self.get_mut(id).map(|n| &mut n.payload) else {
            return false;
        };
        lb.set_rows(rows);
        true
    }

    /// Returns the currently selected row of a `ListBox` control.
    #[must_use]
    pub fn selected_list_row(&self, id: i32) -> Option<usize> {
        match &self.get(id)?.payload {
            ControlPayload::ListBox(lb) => lb.selected_row,
            _ => None,
        }
    }

    fn visible_draw_order(&self) -> Vec<usize> {
        // Pre-order LIFO sibling traversal matching C++ `TreeNode::AddChild` (`TreeNode.cpp:120-128`,
        // head-insertion into `m_pDown`): later records in `.rc.bin` (panel backgrounds like
        // `66436`, `1543`, `1283`, `65890`, `1054274`, `6105`/`6106`) draw FIRST (underneath),
        // while earlier siblings (buttons, texts, edits) draw LAST (on top) and win `hit_test()`.
        let (mut out, mut stack) = (Vec::with_capacity(self.nodes.len()), Vec::new());
        let top = |r: &usize, t: bool| self.nodes[*r].visible && self.nodes[*r].always_on_top == t;
        for pass_top in [false, true] {
            stack.extend(self.roots.iter().copied().filter(|r| top(r, pass_top)));
            while let Some(idx) = stack.pop() {
                if self.nodes[idx].visible {
                    out.push(idx);
                    stack.extend(self.nodes[idx].children.iter().copied());
                }
            }
        }
        out
    }

    /// Performs top-down z-order mouse hit-testing at `(x, y)` in screen coordinates.
    #[must_use]
    pub fn hit_test(&self, x: f32, y: f32) -> Option<usize> {
        self.visible_draw_order()
            .into_iter()
            .rev()
            .find(|&i| self.nodes[i].selectable && self.screen_rect(i).contains(x, y))
    }

    /// Returns `true` when `(x, y)` lies over any visible interactive widget or visible opaque/textured
    /// `Panel` (excluding `passthrough_panel_ids`), matching `SControl.cpp:260-335` without hardcoded rects.
    #[must_use]
    pub fn blocks_world_mouse(&self, x: f32, y: f32, passthrough_panel_ids: &[i32]) -> bool {
        for i in self.visible_draw_order().into_iter().rev() {
            let n = &self.nodes[i];
            let r = self.screen_rect(i);
            if r.width <= 0.0 || r.height <= 0.0 || !r.contains(x, y) {
                continue;
            }
            if n.selectable {
                return true;
            }
            if n.kind == RcControlKind::Panel && !passthrough_panel_ids.contains(&n.id) {
                let has_surface = n.texture_set >= 0 || n.texture_set < -2 || (n.color_argb & 0xFF00_0000) != 0;
                if has_surface {
                    return true;
                }
            }
        }
        false
    }

    /// Updates hover/pressed 3-state button visuals for cursor move to `(x, y)`.
    pub fn on_mouse_move(&mut self, x: f32, y: f32) {
        use ButtonState as BS;
        let (hit, pressed) = (self.hit_test(x, y), self.pressed_idx);
        self.hovered_idx = hit;
        let en_flags: Vec<bool> = (0..self.nodes.len()).map(|i| self.is_effectively_enabled(i)).collect();
        for (idx, (node, en)) in self.nodes.iter_mut().zip(en_flags).enumerate() {
            if let ControlPayload::Button { state, .. } = &mut node.payload
                && (!en || *state != BS::Selected)
            {
                let is_pressed = Some(idx) == pressed;
                let hov = if is_pressed { BS::Pressed } else { BS::Hover };
                let live = if Some(idx) == hit { hov } else { BS::Normal };
                *state = if en { live } else { BS::Disabled };
            }
        }
    }

    /// Processes a left-mouse-button press at `(x, y)`.
    pub fn on_mouse_down(&mut self, x: f32, y: f32) -> Option<WidgetEvent> {
        self.on_mouse_move(x, y);
        let idx = self.hit_test(x, y).filter(|&i| self.is_effectively_enabled(i))?;
        let (rect, id) = (self.screen_rect(idx), self.nodes[idx].id);
        match &mut self.nodes[idx].payload {
            ControlPayload::Button { state, .. } => {
                self.pressed_idx = Some(idx);
                if *state != ButtonState::Selected {
                    *state = ButtonState::Pressed;
                }
                None
            }
            ControlPayload::EditableText(_) => {
                self.focused_idx = Some(idx);
                None
            }
            ControlPayload::CheckBox { checked } => {
                *checked = !*checked;
                Some(WidgetEvent::CheckBoxToggled { id, checked: *checked })
            }
            ControlPayload::ListBox(lb) => lb
                .hit_test_row(y - rect.y, rect.height)
                .inspect(|&r| lb.selected_row = Some(r))
                .map(|row| WidgetEvent::ListSelected { id, row }),
            ControlPayload::Grid(g) => g
                .hit_test_cell(x - rect.x, y - rect.y, rect.width, rect.height)
                .map(|(row, col)| WidgetEvent::GridCellClicked { id, row, col }),
            _ => None,
        }
    }

    /// Processes a left-mouse-button release at `(x, y)`, emitting [`WidgetEvent::ButtonClicked`].
    pub fn on_mouse_up(&mut self, x: f32, y: f32) -> Option<WidgetEvent> {
        let (pressed, hit) = (self.pressed_idx.take(), self.hit_test(x, y));
        self.on_mouse_move(x, y);
        let idx = pressed.filter(|&i| Some(i) == hit && self.nodes[i].kind == RcControlKind::Button)?;
        let active = self.is_effectively_visible(idx) && self.is_effectively_enabled(idx);
        active.then_some(WidgetEvent::ButtonClicked(self.nodes[idx].id))
    }

    /// Processes one CP1252 character or control byte (`'\t'`, `'\r'`, `'\x08'`, or printable glyph).
    pub fn on_char_cp1252(&mut self, byte: u8) -> Option<WidgetEvent> {
        if byte == b'\t' {
            let _ = self.cycle_focus_tab();
            return None;
        }
        let idx = self.focused_idx.filter(|&i| self.can_focus(i))?;
        if byte == b'\r' || byte == b'\n' {
            return Some(WidgetEvent::TextSubmitted(self.nodes[idx].id));
        }
        if let ControlPayload::EditableText(ed) = &mut self.nodes[idx].payload {
            match byte {
                8 => _ = ed.backspace(),
                b => _ = ed.insert_cp1252(b),
            }
        }
        None
    }

    /// Updates the 500ms blinking caret visibility phase for focused `EditableText` controls.
    pub fn set_caret_blink(&mut self, now_ms: u32) {
        self.caret_visible = (now_ms / 500).is_multiple_of(2);
    }

    /// Processes navigation/editing keys (`Left`, `Right`, `Home`, `End`, `Delete`) on the focused `EditableText`.
    pub fn on_nav_key(&mut self, vk: u8) -> bool {
        let Some(idx) = self.focused_idx.filter(|&i| self.can_focus(i)) else {
            return false;
        };
        let ControlPayload::EditableText(ed) = &mut self.nodes[idx].payload else {
            return false;
        };
        match vk {
            0x23 => ed.move_end(),
            0x24 => ed.move_home(),
            0x25 => ed.move_left(),
            0x27 => ed.move_right(),
            0x2E => _ = ed.delete_forward(),
            _ => return false,
        }
        true
    }

    /// Returns the non-password CP1252 bytes of the focused `EditableText` for `Ctrl+C` copy.
    #[must_use]
    pub fn focused_copy_bytes(&self) -> Option<Vec<u8>> {
        let idx = self.focused_idx.filter(|&i| self.can_focus(i))?;
        match &self.nodes[idx].payload {
            ControlPayload::EditableText(ed) if !ed.password_mask => Some(ed.raw_bytes().to_vec()),
            _ => None,
        }
    }

    /// Inserts CP1252 bytes into the focused `EditableText` for `Ctrl+V` paste.
    pub fn paste_into_focused(&mut self, bytes: &[u8]) -> usize {
        let Some(idx) = self.focused_idx.filter(|&i| self.can_focus(i)) else {
            return 0;
        };
        let ControlPayload::EditableText(ed) = &mut self.nodes[idx].payload else {
            return 0;
        };
        bytes.iter().filter(|&&b| ed.insert_cp1252(b)).count()
    }

    /// Appends renderer-agnostic [`UiDrawPrimitive`] commands for all visible controls in painter's order.
    pub fn emit_draw_primitives(&self, atlas: &UiTextureAtlas, out: &mut Vec<UiDrawPrimitive>) {
        for idx in self.visible_draw_order() {
            let show_caret = self.caret_visible && self.focused_idx == Some(idx);
            emit_node_draw(&self.nodes[idx], self.screen_rect(idx), atlas, show_caret, out);
        }
    }
}
