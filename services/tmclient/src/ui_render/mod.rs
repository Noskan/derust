//! CP1252 Windows-1252 font atlas (`TMFont2`), floating damage sprite layout (`TMFont3`),
//! and sorted 2D screen-space draw batcher (`DrawBatcher2D`).

use std::ops::Range;

use tmclient_assets::tex_set_atlas::UiTextureAtlas;

use crate::gpu::{BlendMode2D, TextureHandle};

pub mod batch_2d;
pub mod font_atlas;
pub mod prim_bridge;

pub use batch_2d::{DrawBatcher2D, TextRunStyle2D};
pub use font_atlas::{Cp1252FontAtlas, FONT_ATLAS_DIM, GLYPH_CELL_DIM, GlyphMetrics};

/// Single coalesced GPU draw call emitted by [`DrawBatcher2D::finalize_batches`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawCommand2D {
    /// Explicit painter layer (`0` by default).
    pub layer: u16,
    /// Active blend pipeline (`Alpha` = `EF_DEFAULT`, `Additive` = `EF_BRIGHT`).
    pub blend_mode: BlendMode2D,
    /// Primary texture handle bound at `@group(1) @binding(0)`.
    pub primary_tex: TextureHandle,
    /// Secondary mask texture handle bound at `@group(1) @binding(2)`.
    pub secondary_tex: TextureHandle,
    /// Contiguous `TriangleList` vertex slice inside the finalized vertex buffer.
    pub vertex_range: Range<u32>,
}

/// Single-texture sprite quad specification (`FVF 324` / `RenderRectTex`).
#[derive(Debug, Clone, Copy)]
pub struct TexturedQuad2D {
    /// Primary texture handle.
    pub texture: TextureHandle,
    /// Destination screen rectangle `[x, y, width, height]` in pixels.
    pub dst_rect: [f32; 4],
    /// Normalized UV rectangle `[u0, v0, u1, v1]`.
    pub uv_rect: [f32; 4],
    /// Packed `0xAARRGGBB` tint color.
    pub argb_color: u32,
    /// Clockwise rotation angle in radians around the destination center (`0.0` = axis-aligned).
    pub rotation_rad: f32,
    /// Blend pipeline mode.
    pub blend_mode: BlendMode2D,
}

/// Dual-texture masked quad specification (`FVF 580` / `RenderRectTex2*` & minimap mask).
#[derive(Debug, Clone, Copy)]
pub struct DualTexturedQuad2D {
    /// Stage-0 base texture handle.
    pub primary_tex: TextureHandle,
    /// Stage-1 alpha/color mask texture handle.
    pub secondary_tex: TextureHandle,
    /// Destination screen rectangle `[x, y, width, height]` in pixels.
    pub dst_rect: [f32; 4],
    /// Normalized Stage-0 UV rectangle `[u0, v0, u1, v1]`.
    pub uv1_rect: [f32; 4],
    /// Normalized Stage-1 mask UV rectangle `[u0, v0, u1, v1]`.
    pub uv2_rect: [f32; 4],
    /// Packed `0xAARRGGBB` tint color.
    pub argb_color: u32,
    /// Blend pipeline mode.
    pub blend_mode: BlendMode2D,
}

/// Windows-1252 `0x80..=0x9F` codepoint mapping (`'\0'` marks the 5 undefined C1 bytes).
pub const CP1252_C1_CHARS: [char; 32] = [
    '\u{20AC}', '\0', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}',
    '\u{0160}', '\u{2039}', '\u{0152}', '\0', '\u{017D}', '\0', '\0', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}',
    '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}', '\u{0153}', '\0', '\u{017E}',
    '\u{0178}',
];

/// Converts a single Windows-1252 byte (`0x00..=0xFF`) into its Unicode [`char`],
/// returning `None` for control bytes (`< 0x20`, `0x7F`) and undefined C1 slots.
#[inline]
pub fn cp1252_byte_to_char(byte: u8) -> Option<char> {
    match byte {
        0x00..=0x1F | 0x7F => None,
        0x20..=0x7E | 0xA0..=0xFF => char::from_u32(u32::from(byte)),
        0x80..=0x9F => {
            let ch = CP1252_C1_CHARS[usize::from(byte - 0x80)];
            (ch != '\0').then_some(ch)
        }
    }
}

/// Encodes a UTF-8 string into Windows-1252 bytes, replacing unrepresentable characters with `'?'`.
pub fn utf8_to_cp1252(text: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let code = ch as u32;
        if (0x20..=0x7E).contains(&code) || (0xA0..=0xFF).contains(&code) || ch == '\n' || ch == '\t' {
            out.push(code as u8);
        } else if let Some(pos) = CP1252_C1_CHARS.iter().position(|&c| c == ch && c != '\0') {
            out.push(0x80 + pos as u8);
        } else {
            out.push(b'?');
        }
    }
    out
}

#[rustfmt::skip]
const ASCII_8X8: [u64; 95] = [
    0x0000_0000_0000_0000, 0x0018_1800_1818_1818, 0x0000_0000_0024_6C6C, 0x006C_FE6C_6CFE_6C00, 0x0030_7C06_3860_7C30,
    0x008C_4C20_1008_6462, 0x003B_6EDC_7638_6C38, 0x0000_0000_0030_1818, 0x000C_1830_3030_180C, 0x0030_180C_0C0C_1830,
    0x0000_663C_FF3C_6600, 0x0000_1818_7E18_1800, 0x0030_1818_0000_0000, 0x0000_0000_7E00_0000, 0x0000_1818_0000_0000,
    0x0000_6030_180C_0600, 0x003C_6666_6666_663C, 0x007E_1818_1818_3818, 0x007E_6030_0C06_663C, 0x003C_6606_1C06_663C,
    0x000C_0C7E_4C2C_1C0C, 0x003C_6606_067C_607E, 0x003C_6666_7C60_301C, 0x0030_3018_0C06_667E, 0x003C_6666_3C66_663C,
    0x0070_180C_3E66_663C, 0x0000_1818_0018_1800, 0x0030_1818_0018_1800, 0x000C_1830_6030_180C, 0x0000_007E_007E_0000,
    0x0030_180C_060C_1830, 0x0018_0018_0C06_663C, 0x003C_606E_6E6E_663C, 0x0066_667E_6666_3C18, 0x007C_6666_7C66_667C,
    0x003C_6660_6060_663C, 0x0078_6C66_6666_6C78, 0x007E_6060_7860_607E, 0x0060_6060_7860_607E, 0x003E_666E_6060_663C,
    0x0066_6666_7E66_6666, 0x003C_1818_1818_183C, 0x0038_6C0C_0C0C_0C1E, 0x0066_6C78_7078_6C66, 0x007E_6060_6060_6060,
    0x00C6_C6D6_FEFE_EE82, 0x00C6_CEFE_F6E6_C6C6, 0x003C_6666_6666_663C, 0x0060_607C_6666_667C, 0x0036_5C66_6666_663C,
    0x0066_6C7C_6666_667C, 0x003C_6606_3C60_663C, 0x0018_1818_1818_187E, 0x003C_6666_6666_6666, 0x0018_3C66_6666_6666,
    0x00C6_EEFE_D6C6_C6C6, 0x00C6_6C38_386C_C6C6, 0x0018_1818_3C66_6666, 0x007E_6030_180C_067E, 0x003C_3030_3030_303C,
    0x0000_060C_1830_6000, 0x003C_0C0C_0C0C_0C3C, 0x0000_0000_006C_3810, 0x00FF_0000_0000_0000, 0x0000_0000_000C_1830,
    0x003E_663E_063C_0000, 0x007C_6666_7C60_6060, 0x003C_6660_663C_0000, 0x003E_6666_3E06_0606, 0x003C_607E_663C_0000,
    0x0030_3030_7C30_361C, 0x3C06_3E66_663E_0000, 0x0066_6666_7C60_6060, 0x003C_1818_1838_0018, 0x386C_0C0C_0C0C_1C00,
    0x0066_6C78_6C66_6060, 0x003C_1818_1818_1838, 0x00D6_D6FE_FECC_0000, 0x0066_6666_7C00_0000, 0x003C_6666_663C_0000,
    0x6060_7C66_667C_0000, 0x0606_3E66_663E_0000, 0x0060_6066_7C00_0000, 0x007C_063C_603E_0000, 0x001C_3630_7C30_3000,
    0x003E_6666_6666_0000, 0x0018_3C66_6600_0000, 0x006C_FED6_C6C6_0000, 0x0066_3C18_3C66_0000, 0x3C06_3E66_6666_0000,
    0x007E_3018_0C7E_0000, 0x000E_1818_7018_180E, 0x0018_1818_0018_1818, 0x0070_1818_0E18_1870, 0x0000_0000_3B6E_0000,
];

const ACCENT_R0: [u8; 8] = [0x00, 0x0C, 0x30, 0x18, 0x32, 0x00, 0x18, 0x24];
const ACCENT_R1: [u8; 8] = [0x00, 0x18, 0x18, 0x24, 0x4C, 0x24, 0x24, 0x18];
const HIGH_BASE: &[u8; 128] = b"E?,f\".++^%S<O?Z??''\"\"*--~Ts>o?zY !cL$Y|S\"Ca<--R_o+23'uP.,1o>????AAAAAAACEEEEIIIIDNOOOOOxOUUUUYTsaaaaaaaceeeeiiiidnooooo/ouuuuyty";
const HIGH_ACCENT: [u8; 128] = [
    9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 7, 5, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 1, 3, 4, 5, 6, 0, 8, 2, 1, 3, 5,
    2, 1, 3, 5, 9, 4, 2, 1, 3, 4, 5, 0, 9, 2, 1, 3, 5, 1, 0, 0, 2, 1, 3, 4, 5, 6, 0, 8, 2, 1, 3, 5, 2, 1, 3, 5, 0, 4,
    2, 1, 3, 4, 5, 0, 9, 2, 1, 3, 5, 1, 0, 5,
];

/// Generates a crisp `8x16` proportional bitmap (`16` row masks + pixel advance) for any CP1252 byte.
pub(crate) fn fallback_cp1252_bitmap(byte: u8) -> ([u8; 16], f32) {
    if byte == b' ' || byte == 0xA0 {
        return ([0; 16], 4.0);
    }
    if byte == b'\t' {
        return ([0; 16], 12.0);
    }
    if byte < 0x20 || byte == 0x7F {
        return ([0; 16], 0.0);
    }
    let (base, acc) = if byte < 0x80 {
        (byte, 0_u8)
    } else {
        (
            HIGH_BASE[usize::from(byte - 0x80)],
            HIGH_ACCENT[usize::from(byte - 0x80)],
        )
    };
    let mut rows = [0_u8; 16];
    let custom = match byte {
        0x80 => Some(0x003C_60F8_60F8_663C),
        0xA3 => Some(0x007E_3230_7C30_361C),
        0xA9 => Some(0x003C_4299_A599_423C),
        0xAE => Some(0x003C_429D_A5BD_423C),
        0xB0 => Some(0x0000_0000_0018_2418),
        0xB1 => Some(0x007E_0018_187E_1818),
        0xDF => Some(0x006C_666C_6666_6C38),
        0xF7 => Some(0x0000_1800_7E00_1800),
        _ => None,
    };
    let (packed, y_off) = if let Some(sym) = custom {
        (sym, 3_usize)
    } else {
        let y = if matches!(base, b'g' | b'j' | b'p' | b'q' | b'y' | b',' | b';') {
            5
        } else {
            3
        };
        (ASCII_8X8[usize::from(base.clamp(0x20, 0x7E) - 0x20)], y)
    };
    for (r_idx, slot) in rows.iter_mut().skip(y_off).take(8).enumerate() {
        *slot |= ((packed >> (r_idx * 8)) & 0xFF) as u8;
    }
    if custom.is_none() {
        if (1..=7).contains(&acc) {
            let ay = if base.is_ascii_lowercase() { 2 } else { 0 };
            (rows[ay], rows[ay + 1]) = (
                rows[ay] | ACCENT_R0[usize::from(acc)],
                rows[ay + 1] | ACCENT_R1[usize::from(acc)],
            );
        } else if acc == 8 {
            (rows[10], rows[11], rows[12]) = (rows[10] | 0x18, rows[11] | 0x0C, rows[12] | 0x18);
        } else if acc == 9 {
            rows[6] |= 0x7E;
        }
    }
    if base.is_ascii_digit() && acc == 0 {
        return (rows, 7.0);
    }
    let union_mask = rows.iter().fold(0_u8, |m, &r| m | r);
    if union_mask == 0 {
        return (rows, 4.0);
    }
    let (lpad, rpad) = (
        union_mask.leading_zeros().min(7) as u8,
        union_mask.trailing_zeros().min(7) as u8,
    );
    for r in &mut rows {
        *r <<= lpad;
    }
    (rows, f32::from(8_u8.saturating_sub(lpad + rpad).max(1) + 1))
}

/// Parameters for `TMFont3` floating combat damage / critical / miss sprite runs (`UI sets 137..141`).
#[derive(Debug, Clone)]
pub struct DamageNumber2D<'a> {
    /// Raw ASCII damage string (e.g. `"1245"`, `"C9999"`, `"m"`, `"?"`).
    pub text: &'a [u8],
    /// Screen origin `(x, y)` in pixels.
    pub origin_px: [f32; 2],
    /// Legacy `TMFont3::m_nType` (`0` = `TMFont2` text fallback, `1..=6` = UI sprite sets `137..141`).
    pub damage_type: u8,
    /// Current animation scale multiplier (`m_fCurrScale`, e.g. `1.0`).
    pub curr_scale: f32,
    /// Normalized fade progress in `0.0..=1.0` (`0.0` = full alpha, `1.0` = transparent).
    pub visual_progress: f32,
}

/// Resolved sprite quad emitted by [`layout_tmfont3_damage`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TmFont3SpriteQuad {
    /// Index into `UITextureListN.bin` (`TextureCategory::Ui`).
    pub ui_texture_index: u32,
    /// Source texel sub-rectangle `[start_x, start_y, width, height]`.
    pub src_rect: [f32; 4],
    /// Screen center `[center_x, center_y]` and scaled `[width, height]`.
    pub dst_center_wh: [f32; 4],
    /// Packed `0xAARRGGBB` tint with fade alpha.
    pub argb_color: u32,
}

/// Maps `TMFont3` `damage_type` (`1..=6`) to `(ui_texture_set_index, base_scale)`.
#[inline]
pub const fn tmfont3_set_and_scale(damage_type: u8) -> Option<(usize, f32)> {
    match damage_type {
        1 => Some((137, 0.6)),
        2 => Some((138, 0.7)),
        3 => Some((139, 0.7)),
        4 => Some((140, 0.7)),
        5 => Some((141, 1.1)),
        6 => Some((141, 0.8)),
        _ => None,
    }
}

/// Resolves `TMFont3` (`TMFont3.cpp:54-290`) floating damage digits into sprite quads from UI sets `137..141`.
pub fn layout_tmfont3_damage(ui_atlas: &UiTextureAtlas, dmg: &DamageNumber2D<'_>) -> Vec<TmFont3SpriteQuad> {
    let Some((set_idx, base_scale)) = tmfont3_set_and_scale(dmg.damage_type) else {
        return Vec::new();
    };
    let Some(coords) = ui_atlas.get_set(set_idx) else {
        return Vec::new();
    };
    let text_len = dmg.text.iter().position(|&b| b == 0).unwrap_or(dmg.text.len()).min(11);
    if text_len == 0 {
        return Vec::new();
    }
    let slice = &dmg.text[..text_len];
    let map_char = |b: u8| match b {
        b'0'..=b'9' => Some(usize::from(b - b'0')),
        b'+' => Some(10),
        b'-' => Some(12),
        b':' => Some(13),
        _ => None,
    };

    let mut slots: Vec<(Option<usize>, i32, u8)> = Vec::with_capacity(text_len);
    if slice[0] == b'm' {
        slots.push((Some(11), 0, b'm'));
    } else if slice[0] == b'?' {
        let q_idx = match set_idx {
            137 => 14,
            140 => 12,
            _ => 11,
        };
        slots.push((Some(q_idx), 0, b'?'));
    } else if slice[0] == b'E' || slice[0] == b'C' {
        let (p_idx, skip) = if slice[0] == b'E' {
            (11_usize, 2_usize)
        } else {
            (15_usize, 1_usize)
        };
        let mut sx = coords.get(p_idx).map_or(0, |r| (r.width as f32 * base_scale) as i32);
        slots.push((Some(p_idx), 0, slice[0]));
        for &ch in slice.iter().skip(1 + skip) {
            let ci = map_char(ch);
            slots.push((ci, sx, ch));
            sx += ci
                .and_then(|k| coords.get(k))
                .map_or(5, |r| (r.width as f32 * base_scale) as i32);
        }
    } else {
        let mut sx = 0_i32;
        for &ch in slice {
            let ci = map_char(ch);
            slots.push((ci, sx, ch));
            sx += ci
                .and_then(|k| coords.get(k))
                .map_or(5, |r| (r.width as f32 * base_scale) as i32);
        }
    }

    let (n_len, scale) = (slots.len(), dmg.curr_scale.max(0.05));
    let half_len = (n_len as f32 * 0.5) - 1.0;
    let alpha = ((1.0 - dmg.visual_progress.clamp(0.0, 1.0)) * 255.0).round() as u32;
    let argb_color = (alpha << 24) | 0x00FF_FFFF;

    let mut quads = Vec::with_capacity(n_len);
    for (idx, &(coord_opt, slot_x, raw_ch)) in slots.iter().enumerate() {
        let Some(r) = coord_opt.and_then(|ci| coords.get(ci)).filter(|r| r.texture_index >= 0) else {
            continue;
        };
        let temp = if half_len.abs() < f32::EPSILON {
            0.0
        } else {
            (idx as f32 - half_len) / half_len
        };
        let is_big = matches!(dmg.damage_type, 5 | 6);
        let spread = (-temp * r.width as f32 * half_len) * if is_big { 1.3 - scale } else { 0.3 * (0.55 - scale) };
        let cx =
            (slot_x + r.dest_x) as f32 + spread + dmg.origin_px[0] + if raw_ch == b'1' && !is_big { -3.0 } else { 0.0 };
        quads.push(TmFont3SpriteQuad {
            ui_texture_index: r.texture_index as u32,
            src_rect: [r.start_x as f32, r.start_y as f32, r.width as f32, r.height as f32],
            dst_center_wh: [
                cx,
                r.dest_y as f32 + dmg.origin_px[1],
                r.width as f32 * scale,
                r.height as f32 * scale,
            ],
            argb_color,
        });
    }
    quads
}
