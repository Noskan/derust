//! Safe deserializer for WYD binary UI scene layout files (`TMScene::ReadRCBin`,
//! `UI\FieldScene2.bin`, `SelCharScene2.bin`, `SelServerScene2.bin`, `DemoScene.bin`).
//!
//! ## Latent Bugs Eliminated
//! - **Unchecked `g_UIString[nStringIndex]` array indexing** (`TMScene_Resources.cpp:201,258`).
//! - **Unterminated 128-byte `BinEdit::szString` passed as C string** (`TMScene_Resources.cpp:313`).
//! - **`FILE*` descriptor leak on unknown `CONTROL_TYPE`** (`TMScene_Resources.cpp:522`).

use crate::binary_cursor::BinaryCursor;
use crate::error::AssetError;

/// Discriminant matching `enum class CONTROL_TYPE : int` in `client/src/ui/SControl.h`.
#[repr(i32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RcControlKind {
    /// `CTRL_TYPE_PANEL` (`1`, `40` payload bytes).
    Panel = 1,
    /// `CTRL_TYPE_BUTTON` (`2`, `40` payload bytes).
    Button = 2,
    /// `CTRL_TYPE_CHECKBOX` (`3`, `32` payload bytes).
    CheckBox = 3,
    /// `CTRL_TYPE_LISTBOX` (`6`, `52` payload bytes).
    ListBox = 6,
    /// `CTRL_TYPE_PROGRESSBAR` (`10`, `48` payload bytes).
    ProgressBar = 10,
    /// `CTRL_TYPE_TEXT` (`12`, `52` payload bytes).
    Text = 12,
    /// `CTRL_TYPE_EDITABLETEXT` (`13`, `184` payload bytes).
    EditableText = 13,
    /// `CTRL_TYPE_3DOBJ` (`15`, `28` payload bytes).
    Obj3D = 15,
    /// `CTRL_TYPE_GRID` (`16`, `40` payload bytes).
    Grid = 16,
}

impl RcControlKind {
    /// Maps a raw 32-bit `CONTROL_TYPE` tag to [`RcControlKind`].
    #[inline]
    pub const fn from_i32(tag: i32) -> Option<Self> {
        match tag {
            1 => Some(Self::Panel),
            2 => Some(Self::Button),
            3 => Some(Self::CheckBox),
            6 => Some(Self::ListBox),
            10 => Some(Self::ProgressBar),
            12 => Some(Self::Text),
            13 => Some(Self::EditableText),
            15 => Some(Self::Obj3D),
            16 => Some(Self::Grid),
            _ => None,
        }
    }
}

/// Flattened, C-ABI-friendly representation of any binary UI control record in `UIBinary.h`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RcControlRecord {
    /// Raw `CONTROL_TYPE` discriminant (`1, 2, 3, 6, 10, 12, 13, 15, 16`).
    pub control_type: i32,
    /// Control identifier (`nID`).
    pub id: i32,
    /// Parent control identifier (`0` = top-level scene container).
    pub parent_id: i32,
    /// `UITextureSetList` index (`n3DObjIndex` for `CTRL_TYPE_3DOBJ`).
    pub texture_set_or_obj_index: i32,
    /// X coordinate relative to parent (`nStartX`).
    pub start_x: i32,
    /// Y coordinate relative to parent (`nStartY`).
    pub start_y: i32,
    /// Width in logical pixels (`nWidth`).
    pub width: i32,
    /// Height in logical pixels (`nHeight`).
    pub height: i32,
    /// Primary ARGB color or font color (`nColor` / `nFontColor`).
    pub color: i32,
    /// Fill mode, border flag, progress style, or grid item type (`nFillType` / `nBorder` / `nType`).
    pub param_a: i32,
    /// Pickable flag, sound ID, border color, row count, or max count.
    pub param_b: i32,
    /// String table index, column count, visible count, or current progress value.
    pub param_c: i32,
    /// Text type, select flag, or max progress value.
    pub param_d: i32,
    /// Alignment type or scroll flag.
    pub param_e: i32,
    /// Max input length (`BinEdit::nMaxStringLength`).
    pub edit_max_len: i32,
    /// Password mask flag (`BinEdit::nPassword`).
    pub edit_password: i32,
    /// Guaranteed NUL-terminated 128-byte initial text buffer (`BinEdit::szString`, byte 127 = `0`).
    pub edit_initial_str: [u8; 128],
}

impl Default for RcControlRecord {
    fn default() -> Self {
        Self {
            control_type: 0,
            id: 0,
            parent_id: 0,
            texture_set_or_obj_index: -1,
            start_x: 0,
            start_y: 0,
            width: 0,
            height: 0,
            color: 0,
            param_a: 0,
            param_b: 0,
            param_c: 0,
            param_d: 0,
            param_e: 0,
            edit_max_len: 0,
            edit_password: 0,
            edit_initial_str: [0_u8; 128],
        }
    }
}

/// Decodes a complete scene UI layout `.bin` slice (`FieldScene2.bin`, `SelCharScene2.bin`, etc.)
/// into a reusable `Vec<RcControlRecord>`.
///
/// # Examples
///
/// ```
/// use tmclient_assets::rc_bin_parser::{RcControlRecord, parse_rc_bin_into};
///
/// // 1 CTRL_TYPE_PANEL (tag = 1) + 10 little-endian i32 fields = 44 bytes:
/// let mut bin = Vec::new();
/// for v in [1_i32, 65538, 0, -2, 10, 20, 240, 270, -1, 1, 1] {
///     bin.extend_from_slice(&v.to_le_bytes());
/// }
/// let mut out = Vec::new();
/// parse_rc_bin_into(&bin, &mut out).unwrap();
/// assert_eq!(out.len(), 1);
/// assert_eq!((out[0].id, out[0].width, out[0].height), (65538, 240, 270));
/// ```
pub fn parse_rc_bin_into(buf: &[u8], out: &mut Vec<RcControlRecord>) -> Result<usize, AssetError> {
    out.clear();
    let mut cur = BinaryCursor::new(buf);

    while !cur.is_empty() {
        let tag_offset = cur.position();
        let raw_tag = cur.read_i32_le("ReadRCBin CONTROL_TYPE")?;
        let Some(kind) = RcControlKind::from_i32(raw_tag) else {
            return Err(AssetError::UnsupportedControlType {
                control_type: raw_tag,
                offset: tag_offset,
            });
        };

        let mut rec = RcControlRecord {
            control_type: raw_tag,
            ..RcControlRecord::default()
        };

        match kind {
            RcControlKind::Panel => {
                rec.id = cur.read_i32_le("BinPanel nID")?;
                rec.parent_id = cur.read_i32_le("BinPanel nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinPanel nTextureSetIndex")?;
                rec.start_x = cur.read_i32_le("BinPanel nStartX")?;
                rec.start_y = cur.read_i32_le("BinPanel nStartY")?;
                rec.width = cur.read_i32_le("BinPanel nWidth")?;
                rec.height = cur.read_i32_le("BinPanel nHeight")?;
                rec.color = cur.read_i32_le("BinPanel nColor")?;
                rec.param_a = cur.read_i32_le("BinPanel nFillType")?;
                rec.param_b = cur.read_i32_le("BinPanel nPickable")?;
            }
            RcControlKind::Grid => {
                rec.id = cur.read_i32_le("BinGrid nID")?;
                rec.parent_id = cur.read_i32_le("BinGrid nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinGrid nTextureSetIndex")?;
                rec.start_x = cur.read_i32_le("BinGrid nStartX")?;
                rec.start_y = cur.read_i32_le("BinGrid nStartY")?;
                rec.width = cur.read_i32_le("BinGrid nWidth")?;
                rec.height = cur.read_i32_le("BinGrid nHeight")?;
                rec.param_b = cur.read_i32_le("BinGrid nRowCount")?;
                rec.param_c = cur.read_i32_le("BinGrid nColumnCount")?;
                rec.param_a = cur.read_i32_le("BinGrid nType")?;
            }
            RcControlKind::Obj3D => {
                rec.id = cur.read_i32_le("Bin3DObj nID")?;
                rec.parent_id = cur.read_i32_le("Bin3DObj nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("Bin3DObj n3DObjIndex")?;
                rec.start_x = cur.read_i32_le("Bin3DObj nStartX")?;
                rec.start_y = cur.read_i32_le("Bin3DObj nStartY")?;
                rec.width = cur.read_i32_le("Bin3DObj nWidth")?;
                rec.height = cur.read_i32_le("Bin3DObj nHeight")?;
            }
            RcControlKind::Button => {
                rec.id = cur.read_i32_le("BinButton nID")?;
                rec.parent_id = cur.read_i32_le("BinButton nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinButton nTextureSetIndex")?;
                rec.start_x = cur.read_i32_le("BinButton nStartX")?;
                rec.start_y = cur.read_i32_le("BinButton nStartY")?;
                rec.width = cur.read_i32_le("BinButton nWidth")?;
                rec.height = cur.read_i32_le("BinButton nHeight")?;
                rec.color = cur.read_i32_le("BinButton nColor")?;
                rec.param_b = cur.read_i32_le("BinButton nSound")?;
                rec.param_c = cur.read_i32_le("BinButton nStringIndex")?;
            }
            RcControlKind::Text => {
                rec.id = cur.read_i32_le("BinText nID")?;
                rec.parent_id = cur.read_i32_le("BinText nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinText nTextureSetIndex")?;
                rec.start_x = cur.read_i32_le("BinText nStartX")?;
                rec.start_y = cur.read_i32_le("BinText nStartY")?;
                rec.width = cur.read_i32_le("BinText nWidth")?;
                rec.height = cur.read_i32_le("BinText nHeight")?;
                rec.color = cur.read_i32_le("BinText nFontColor")?;
                rec.param_a = cur.read_i32_le("BinText nBorder")?;
                rec.param_b = cur.read_i32_le("BinText nBorderColor")?;
                rec.param_d = cur.read_i32_le("BinText nTextType")?;
                rec.param_e = cur.read_i32_le("BinText nAlignType")?;
                rec.param_c = cur.read_i32_le("BinText nStringIndex")?;
            }
            RcControlKind::EditableText => {
                rec.id = cur.read_i32_le("BinEdit nID")?;
                rec.parent_id = cur.read_i32_le("BinEdit nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinEdit nTextureSetIndex")?;
                rec.start_x = cur.read_i32_le("BinEdit nStartX")?;
                rec.start_y = cur.read_i32_le("BinEdit nStartY")?;
                rec.width = cur.read_i32_le("BinEdit nWidth")?;
                rec.height = cur.read_i32_le("BinEdit nHeight")?;
                rec.color = cur.read_i32_le("BinEdit nFontColor")?;
                rec.param_a = cur.read_i32_le("BinEdit nBorder")?;
                rec.param_b = cur.read_i32_le("BinEdit nBorderColor")?;
                rec.param_d = cur.read_i32_le("BinEdit nTextType")?;
                rec.param_e = cur.read_i32_le("BinEdit nAlignType")?;
                rec.edit_max_len = cur.read_i32_le("BinEdit nMaxStringLength")?;
                rec.edit_password = cur.read_i32_le("BinEdit nPassword")?;
                let sbytes = cur.read_cstr_bytes(128, 127, "BinEdit szString")?;
                rec.edit_initial_str[..sbytes.len()].copy_from_slice(sbytes);
                rec.edit_initial_str[sbytes.len()] = 0;
            }
            RcControlKind::ProgressBar => {
                rec.id = cur.read_i32_le("BinProgress nID")?;
                rec.parent_id = cur.read_i32_le("BinProgress nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinProgress nTextureSetIndex")?;
                rec.param_c = cur.read_i32_le("BinProgress nCurrent")?;
                rec.param_d = cur.read_i32_le("BinProgress nMaxValue")?;
                rec.start_x = cur.read_i32_le("BinProgress nStartX")?;
                rec.start_y = cur.read_i32_le("BinProgress nStartY")?;
                rec.width = cur.read_i32_le("BinProgress nWidth")?;
                rec.height = cur.read_i32_le("BinProgress nHeight")?;
                rec.param_b = cur.read_i32_le("BinProgress nProgressColor")?;
                rec.color = cur.read_i32_le("BinProgress nColor")?;
                rec.param_a = cur.read_i32_le("BinProgress nStyle")?;
            }
            RcControlKind::CheckBox => {
                rec.id = cur.read_i32_le("BinCheckBox nID")?;
                rec.parent_id = cur.read_i32_le("BinCheckBox nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinCheckBox nTextureSetIndex")?;
                rec.start_x = cur.read_i32_le("BinCheckBox nStartX")?;
                rec.start_y = cur.read_i32_le("BinCheckBox nStartY")?;
                rec.width = cur.read_i32_le("BinCheckBox nWidth")?;
                rec.height = cur.read_i32_le("BinCheckBox nHeight")?;
                rec.color = cur.read_i32_le("BinCheckBox nColor")?;
            }
            RcControlKind::ListBox => {
                rec.id = cur.read_i32_le("BinListBox nID")?;
                rec.parent_id = cur.read_i32_le("BinListBox nParentID")?;
                rec.texture_set_or_obj_index = cur.read_i32_le("BinListBox nTextureSetIndex")?;
                rec.param_b = cur.read_i32_le("BinListBox nMaxCount")?;
                rec.param_c = cur.read_i32_le("BinListBox nVisibleCount")?;
                rec.start_x = cur.read_i32_le("BinListBox nStartX")?;
                rec.start_y = cur.read_i32_le("BinListBox nStartY")?;
                rec.width = cur.read_i32_le("BinListBox nWidth")?;
                rec.height = cur.read_i32_le("BinListBox nHeight")?;
                rec.color = cur.read_i32_le("BinListBox nColor")?;
                rec.param_a = cur.read_i32_le("BinListBox nFillType")?;
                rec.param_d = cur.read_i32_le("BinListBox nSelect")?;
                rec.param_e = cur.read_i32_le("BinListBox nScroll")?;
            }
        }
        out.push(rec);
    }
    Ok(out.len())
}

/// Convenience allocating wrapper around [`parse_rc_bin_into`].
pub fn parse_rc_bin(buf: &[u8]) -> Result<Vec<RcControlRecord>, AssetError> {
    let mut out = Vec::new();
    parse_rc_bin_into(buf, &mut out)?;
    Ok(out)
}
