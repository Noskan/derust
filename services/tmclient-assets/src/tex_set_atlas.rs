//! Safe parser for `UI\UITextureSetList.txt` control sub-rectangle atlases and
//! 10x10 item icon sheet coordinate projection (`GetItemIconSheetCoord`).
//!
//! ## Latent Bugs Eliminated
//! - **Negative `SetIndex` array underflow** (`TextureManager.cpp:579`): legacy code only
//!   checked `if (nSetIndex >= MAX_UI_TEXTURE_SET_LIST)` (`600`), allowing negative indices
//!   to write before `m_UITextureSetList`.
//! - **Duplicate `SetIndex` memory leak** (`TextureManager.cpp:586`): overwriting an already
//!   populated `SetIndex` leaked the previous `new ControlTextureCoord[]` allocation.
//! - **Unbounded `fscanf("%s")` into `char szSetName[128]`** (`TextureManager.cpp:576`).

/// Maximum UI texture set slots in `TextureManager::m_UITextureSetList`.
pub const MAX_UI_TEXTURE_SETS: usize = 600;
/// Exclusive upper bound on 1-based item icon sheet indices (`itemicon01.wyt..itemicon99.wyt`).
pub const MAX_ITEM_ICON_SHEET: i32 = 100;

/// Single sub-rectangle coordinate entry matching C++ `ControlTextureCoord` (`28` bytes).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextureCoordRect {
    /// Index into `UITextureListN.bin` (`-1` for item icon sheets).
    pub texture_index: i32,
    /// Source X pixel offset inside the atlas sheet.
    pub start_x: i32,
    /// Source Y pixel offset inside the atlas sheet.
    pub start_y: i32,
    /// Source rectangle width in pixels.
    pub width: i32,
    /// Source rectangle height in pixels.
    pub height: i32,
    /// Destination X offset relative to the UI control origin.
    pub dest_x: i32,
    /// Destination Y offset relative to the UI control origin.
    pub dest_y: i32,
}

/// Flat, single-allocation UI texture set bank storing up to `600` control coordinate lists.
///
/// # Examples
///
/// ```
/// use tmclient_assets::tex_set_atlas::{UiTextureAtlas, compute_item_icon_coord};
///
/// let sample = "[Cursor]\r\nSetIndex: 0\r\nItemCount: 2\r\n0,0,0,32,32,0,0\r\n0,32,0,32,32,1,2\r\n";
/// let atlas = UiTextureAtlas::parse_text(sample);
/// let set0 = atlas.get_set(0).unwrap();
/// assert_eq!(set0.len(), 2);
/// assert_eq!(set0[1].start_x, 32);
///
/// let (sheet, rect) = compute_item_icon_coord(115, 1000).unwrap();
/// assert_eq!(sheet, 2);
/// assert_eq!((rect.start_x, rect.start_y, rect.width), (400, 100, 100));
/// ```
#[derive(Debug, Clone)]
pub struct UiTextureAtlas {
    arena: Vec<TextureCoordRect>,
    offsets: Vec<u32>,
    counts: Vec<u16>,
    present: Vec<bool>,
}

impl Default for UiTextureAtlas {
    fn default() -> Self {
        Self {
            arena: Vec::new(),
            offsets: vec![0; MAX_UI_TEXTURE_SETS],
            counts: vec![0; MAX_UI_TEXTURE_SETS],
            present: vec![false; MAX_UI_TEXTURE_SETS],
        }
    }
}

impl UiTextureAtlas {
    /// Parses `UITextureSetList.txt` into a flat arena without heap-per-set allocations.
    /// Out-of-range `SetIndex` blocks (`< 0` or `>= 600`) have their coordinate lines
    /// safely consumed and skipped without corrupting memory.
    pub fn parse_text(text: &str) -> Self {
        let mut atlas = Self {
            arena: Vec::with_capacity(2048),
            ..Self::default()
        };
        let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty()).peekable();

        while let Some(_header_name) = lines.next() {
            let Some(set_line) = lines.next() else {
                break;
            };
            let Some(cnt_line) = lines.next() else {
                break;
            };
            let Some(set_idx) = parse_prefixed_i32(set_line, "SetIndex:") else {
                break;
            };
            let Some(item_cnt) = parse_prefixed_i32(cnt_line, "ItemCount:") else {
                break;
            };
            let to_read = item_cnt.max(0) as usize;
            let start = atlas.arena.len();
            let valid_slot = usize::try_from(set_idx).ok().filter(|&idx| idx < MAX_UI_TEXTURE_SETS);

            let mut parsed_count = 0_u16;
            for _ in 0..to_read {
                let Some(coord_line) = lines.next() else {
                    break;
                };
                if let Some(rect) = parse_csv7(coord_line)
                    && valid_slot.is_some()
                {
                    atlas.arena.push(rect);
                    parsed_count = parsed_count.saturating_add(1);
                }
            }

            if let Some(slot) = valid_slot {
                atlas.present[slot] = true;
                atlas.offsets[slot] = start as u32;
                atlas.counts[slot] = parsed_count;
            }
        }
        atlas
    }

    /// Returns `true` if `set_index` was defined in `UITextureSetList.txt`.
    #[inline]
    pub fn is_present(&self, set_index: usize) -> bool {
        self.present.get(set_index).copied().unwrap_or(false)
    }

    /// Returns the coordinate slice for `set_index`, or `None` if undefined / out of range.
    #[inline]
    pub fn get_set(&self, set_index: usize) -> Option<&[TextureCoordRect]> {
        if !self.is_present(set_index) {
            return None;
        }
        let start = self.offsets[set_index] as usize;
        let end = start + usize::from(self.counts[set_index]);
        self.arena.get(start..end)
    }

    /// Total number of `TextureCoordRect` items stored in the contiguous arena.
    #[inline]
    pub fn total_coords(&self) -> usize {
        self.arena.len()
    }
}

#[inline]
fn parse_prefixed_i32(line: &str, prefix: &str) -> Option<i32> {
    let rest = line.strip_prefix(prefix)?.trim();
    rest.parse::<i32>().ok()
}

#[inline]
fn parse_csv7(line: &str) -> Option<TextureCoordRect> {
    let mut vals = [0_i32; 7];
    let mut count = 0;
    for part in line.split(',') {
        if count >= 7 {
            return None;
        }
        vals[count] = part.trim().parse::<i32>().ok()?;
        count += 1;
    }
    if count != 7 {
        return None;
    }
    Some(TextureCoordRect {
        texture_index: vals[0],
        start_x: vals[1],
        start_y: vals[2],
        width: vals[3],
        height: vals[4],
        dest_x: vals[5],
        dest_y: vals[6],
    })
}

/// Projects a 1-based WYD item icon index onto `(sheet_number, TextureCoordRect)`
/// on a `10x10` icon sheet of pixel width `sheet_width` (defaulting to `1000` when `<= 0`).
#[inline]
pub fn compute_item_icon_coord(icon_index: i32, sheet_width: i32) -> Option<(i32, TextureCoordRect)> {
    if icon_index <= 0 {
        return None;
    }
    let zero = icon_index - 1;
    let sheet = zero / 100 + 1;
    if !(1..MAX_ITEM_ICON_SHEET).contains(&sheet) {
        return None;
    }
    let slot = zero % 100;
    let effective_w = if sheet_width > 0 { sheet_width } else { 1000 };
    let cell = (effective_w / 10).max(1);
    Some((
        sheet,
        TextureCoordRect {
            texture_index: -1,
            start_x: (slot % 10) * cell,
            start_y: (slot / 10) * cell,
            width: cell,
            height: cell,
            dest_x: 0,
            dest_y: 0,
        },
    ))
}
