//! Stateful 2D control payloads (`Panel`, `Button`, `CheckBox`, `ListBox`, `ProgressBar`,
//! `Text`, `EditableText`, `Obj3D`, `Grid`) backing [`super::rc_tree::WidgetArena`].

#![forbid(unsafe_code)]

use tmclient_assets::rc_bin_parser::{RcControlKind, RcControlRecord};

use super::trim_nul_bytes;

/// Horizontal text alignment modes matching legacy `SText::TEXT_ALIGN_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum TextAlign {
    #[default]
    Left = 0,
    Center = 1,
    Right = 2,
    NoMargin = 3,
    Battle = 4,
}

impl TextAlign {
    /// Converts a raw `BinText` / `BinEdit` `nAlignType` value into [`TextAlign`].
    #[must_use]
    pub const fn from_raw(raw: i32) -> Self {
        match raw {
            1 => Self::Center,
            2 => Self::Right,
            3 => Self::NoMargin,
            4 => Self::Battle,
            _ => Self::Left,
        }
    }
}

/// Visual interaction state of a 3-state (+ selected/disabled) `SButton`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum ButtonState {
    #[default]
    Normal = 0,
    Hover = 1,
    Pressed = 2,
    Selected = 3,
    Disabled = 4,
}

impl ButtonState {
    /// Maps the button state to its `UITextureSetList` sub-rectangle slot index.
    #[must_use]
    pub const fn atlas_sub_index(self) -> usize {
        self as usize
    }
}

/// Single display row inside a [`ListBoxControl`] (`SListBoxItem` / `SListBoxServerItem`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListRowItem {
    pub label_cp1252: Vec<u8>,
    pub color_argb: u32,
    pub badge_tex_set: Option<i32>,
    pub busy_bar: Option<(i32, i32, u32)>,
    pub connected: bool,
}

impl ListRowItem {
    /// Creates a plain text row with no badge or inline progress bar.
    #[must_use]
    pub fn plain(label: &[u8], color_argb: u32) -> Self {
        Self {
            label_cp1252: trim_nul_bytes(label).to_vec(),
            color_argb,
            badge_tex_set: None,
            busy_bar: None,
            connected: true,
        }
    }
}

/// Scrollable and selectable list box model (`CTRL_TYPE_LISTBOX`).
#[derive(Debug, Clone, PartialEq)]
pub struct ListBoxControl {
    pub rows: Vec<ListRowItem>,
    pub max_count: usize,
    pub visible_count: usize,
    pub scroll_offset: usize,
    pub selected_row: Option<usize>,
    pub fill_type: i32,
    pub selectable: bool,
    pub has_scrollbar: bool,
}

impl ListBoxControl {
    /// Builds a [`ListBoxControl`] from a parsed [`RcControlRecord`].
    #[must_use]
    pub fn from_record(rec: &RcControlRecord) -> Self {
        Self {
            rows: Vec::new(),
            max_count: rec.param_b.clamp(1, 1000) as usize,
            visible_count: rec.param_c.max(1) as usize,
            scroll_offset: 0,
            selected_row: None,
            fill_type: rec.param_a,
            selectable: rec.param_d != 0,
            has_scrollbar: rec.param_e != 0,
        }
    }

    /// Replaces the row list (truncating to `max_count`) and clamps selection.
    pub fn set_rows(&mut self, mut rows: Vec<ListRowItem>) {
        rows.truncate(self.max_count);
        self.rows = rows;
        self.scroll_offset = 0;
        if self.selected_row.is_some_and(|s| s >= self.rows.len()) {
            self.selected_row = None;
        }
    }

    /// Computes the logical pixel height of each visible row inside `box_height`.
    #[must_use]
    pub fn row_height_for(&self, box_height: f32) -> f32 {
        if self.visible_count == 0 || box_height <= 0.0 {
            16.0
        } else {
            (box_height / (self.visible_count as f32)).clamp(12.0, 32.0)
        }
    }

    /// Resolves a local `rel_y` offset inside `box_height` to a valid row index.
    #[must_use]
    pub fn hit_test_row(&self, rel_y: f32, box_height: f32) -> Option<usize> {
        if !self.selectable || rel_y < 0.0 || rel_y >= box_height {
            return None;
        }
        let vis_slot = (rel_y / self.row_height_for(box_height)) as usize;
        let idx = self.scroll_offset + vis_slot;
        (vis_slot < self.visible_count && idx < self.rows.len()).then_some(idx)
    }
}

/// Static or dynamic text label state (`CTRL_TYPE_TEXT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextControl {
    pub text_cp1252: Vec<u8>,
    pub align: TextAlign,
    pub shadow: bool,
    pub border: bool,
    pub border_color_argb: u32,
    pub check_zero: bool,
}

/// Single-line CP1252 editable input field with cursor navigation & optional `*` password masking (`CTRL_TYPE_EDITABLETEXT`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableTextControl {
    raw_bytes: Vec<u8>,
    pub cursor_pos: usize,
    pub max_len: usize,
    pub password_mask: bool,
    pub align: TextAlign,
    pub shadow: bool,
    pub border: bool,
    pub border_color_argb: u32,
}

impl EditableTextControl {
    /// Initializes an [`EditableTextControl`] from a parsed [`RcControlRecord`].
    #[must_use]
    pub fn from_record(rec: &RcControlRecord) -> Self {
        let max_len = if rec.edit_max_len > 0 {
            (rec.edit_max_len as usize).min(127)
        } else {
            127
        };
        let init: Vec<u8> = trim_nul_bytes(&rec.edit_initial_str)
            .iter()
            .take(max_len)
            .map(|&b| if b == b'_' { b' ' } else { b })
            .collect();
        let raw_bytes = if init.as_slice() == b" " { Vec::new() } else { init };
        let cursor_pos = raw_bytes.len();
        Self {
            raw_bytes,
            cursor_pos,
            max_len,
            password_mask: rec.edit_password != 0,
            align: TextAlign::from_raw(rec.param_e),
            shadow: rec.param_d != 0,
            border: rec.param_a != 0,
            border_color_argb: rec.param_b as u32,
        }
    }

    /// Returns the unmasked CP1252 byte buffer currently entered in this field.
    #[must_use]
    pub fn raw_bytes(&self) -> &[u8] {
        &self.raw_bytes
    }

    /// Returns the visual CP1252 string (`'*'`-masked when `password_mask` is enabled).
    #[must_use]
    pub fn display_bytes(&self) -> Vec<u8> {
        if self.password_mask {
            vec![b'*'; self.raw_bytes.len()]
        } else {
            self.raw_bytes.clone()
        }
    }

    /// Returns the visual CP1252 string with an optional `|` caret inserted at `cursor_pos`.
    #[must_use]
    pub fn display_bytes_with_caret(&self, show_caret: bool) -> Vec<u8> {
        let mut out = self.display_bytes();
        if show_caret {
            let pos = self.cursor_pos.min(out.len());
            out.insert(pos, b'|');
        }
        out
    }

    /// Replaces the text contents, truncating at the first NUL byte and `max_len`.
    pub fn set_bytes(&mut self, bytes: &[u8]) {
        let clean = trim_nul_bytes(bytes);
        self.raw_bytes.clear();
        self.raw_bytes
            .extend_from_slice(&clean[..clean.len().min(self.max_len)]);
        self.cursor_pos = self.raw_bytes.len();
    }

    /// Inserts one printable CP1252 byte at `cursor_pos` if `len < max_len`.
    pub fn insert_cp1252(&mut self, byte: u8) -> bool {
        let ok = ((0x20..=0x7E).contains(&byte) || byte >= 0x80) && self.raw_bytes.len() < self.max_len;
        if ok {
            let pos = self.cursor_pos.min(self.raw_bytes.len());
            self.raw_bytes.insert(pos, byte);
            self.cursor_pos = pos + 1;
        }
        ok
    }

    /// Deletes the byte immediately before `cursor_pos` (`VK_BACK`), returning `true` if removed.
    pub fn backspace(&mut self) -> bool {
        let pos = self.cursor_pos.min(self.raw_bytes.len());
        if pos == 0 {
            return false;
        }
        self.raw_bytes.remove(pos - 1);
        self.cursor_pos = pos - 1;
        true
    }

    /// Deletes the byte at `cursor_pos` (`VK_DELETE`), returning `true` if removed.
    pub fn delete_forward(&mut self) -> bool {
        let pos = self.cursor_pos.min(self.raw_bytes.len());
        if pos >= self.raw_bytes.len() {
            return false;
        }
        self.raw_bytes.remove(pos);
        true
    }

    pub fn move_left(&mut self) {
        self.cursor_pos = self.cursor_pos.min(self.raw_bytes.len()).saturating_sub(1);
    }

    pub fn move_right(&mut self) {
        self.cursor_pos = (self.cursor_pos + 1).min(self.raw_bytes.len());
    }

    pub fn move_home(&mut self) {
        self.cursor_pos = 0;
    }

    pub fn move_end(&mut self) {
        self.cursor_pos = self.raw_bytes.len();
    }
}

/// Linear or vertical progress bar state (`CTRL_TYPE_PROGRESSBAR`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProgressBarControl {
    pub current: i32,
    pub max_val: i32,
    pub progress_color_argb: u32,
    pub style: i32,
}

impl ProgressBarControl {
    /// Returns normalized fill progress in `0.0..=1.0`.
    #[must_use]
    pub fn ratio(&self) -> f32 {
        let denom = self.max_val.max(1);
        ((self.current.clamp(0, denom) as f32) / (denom as f32)).clamp(0.0, 1.0)
    }
}

/// 2D inventory/skill cell matrix metadata (`CTRL_TYPE_GRID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GridControl {
    pub rows: usize,
    pub cols: usize,
    pub grid_type: i32,
}

impl GridControl {
    /// Resolves local `(rel_x, rel_y)` coordinates inside `(width, height)` to `(row, col)`.
    #[must_use]
    pub fn hit_test_cell(&self, rel_x: f32, rel_y: f32, width: f32, height: f32) -> Option<(usize, usize)> {
        if rel_x < 0.0 || rel_y < 0.0 || rel_x >= width || rel_y >= height || width <= 0.0 || height <= 0.0 {
            return None;
        }
        let col = ((rel_x / (width / (self.cols as f32))) as usize).min(self.cols - 1);
        let row = ((rel_y / (height / (self.rows as f32))) as usize).min(self.rows - 1);
        Some((row, col))
    }
}

/// Variant-specific state stored inside each [`super::rc_tree::WidgetNode`].
#[derive(Debug, Clone, PartialEq)]
pub enum ControlPayload {
    Panel {
        fill_type: i32,
        pickable: bool,
    },
    Button {
        state: ButtonState,
        sound_id: i32,
        caption_cp1252: Vec<u8>,
    },
    CheckBox {
        checked: bool,
    },
    ListBox(ListBoxControl),
    ProgressBar(ProgressBarControl),
    Text(TextControl),
    EditableText(EditableTextControl),
    Obj3D {
        obj_index: i32,
    },
    Grid(GridControl),
}

impl ControlPayload {
    /// Constructs the typed payload for `kind` from `rec` and optional `UIString.txt` table.
    #[must_use]
    pub fn from_record(kind: RcControlKind, rec: &RcControlRecord, ui_strings: Option<&[[u8; 64]]>) -> Self {
        let ui_str = |idx: i32| -> Vec<u8> {
            let Some(s) = ui_strings.and_then(|t| usize::try_from(idx).ok().and_then(|u| t.get(u))) else {
                return Vec::new();
            };
            let v: Vec<u8> = trim_nul_bytes(s)
                .iter()
                .map(|&b| if b == b'_' { b' ' } else { b })
                .collect();
            if v.as_slice() == b" " { Vec::new() } else { v }
        };
        match kind {
            RcControlKind::Panel => Self::Panel {
                fill_type: rec.param_a,
                pickable: rec.param_b != 0,
            },
            RcControlKind::Button => Self::Button {
                state: ButtonState::Normal,
                sound_id: rec.param_b,
                caption_cp1252: ui_str(rec.param_c),
            },
            RcControlKind::CheckBox => Self::CheckBox { checked: false },
            RcControlKind::ListBox => Self::ListBox(ListBoxControl::from_record(rec)),
            RcControlKind::ProgressBar => {
                let max_val = rec.param_d.max(1);
                Self::ProgressBar(ProgressBarControl {
                    current: rec.param_c.clamp(0, max_val),
                    max_val,
                    progress_color_argb: rec.param_b as u32,
                    style: rec.param_a,
                })
            }
            RcControlKind::Text => Self::Text(TextControl {
                text_cp1252: ui_str(rec.param_c),
                align: TextAlign::from_raw(rec.param_e),
                shadow: rec.param_d != 0,
                border: rec.param_a != 0,
                border_color_argb: rec.param_b as u32,
                check_zero: false,
            }),
            RcControlKind::EditableText => Self::EditableText(EditableTextControl::from_record(rec)),
            RcControlKind::Obj3D => Self::Obj3D {
                obj_index: rec.texture_set_or_obj_index,
            },
            RcControlKind::Grid => Self::Grid(GridControl {
                rows: rec.param_b.max(1) as usize,
                cols: rec.param_c.max(1) as usize,
                grid_type: rec.param_a,
            }),
        }
    }
}
