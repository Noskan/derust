//! Windows-1252 (`CP1252`) `512x512` `R8Unorm` glyph atlas replacing GDI `TMFont2`.
//!
//! Rasterizes all 256 CP1252 codepoints into a single `16x16` grid of `32x32` cells
//! using either an embedded crisp proportional bitmap fallback or vector TrueType/OpenType
//! outlines via `skrifa`, preserving `measure_cp1252_width` and 3-line `41/42`-byte legacy wrap.

use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use tmclient_common::strings::{c_str_bytes, is_clear_string};

use crate::{
    gpu::{GpuTextureCache, TextureHandle, textures::GpuUploadCtx},
    ui_render::{cp1252_byte_to_char, fallback_cp1252_bitmap, utf8_to_cp1252},
    vfs::AssetVfs,
};

/// Width and height in pixels (`512x512`) of the shared `R8Unorm` CP1252 glyph atlas.
pub const FONT_ATLAS_DIM: u32 = 512;
/// Width and height in pixels (`32x32`) reserved for each of the `256` (`16x16`) CP1252 slots.
pub const GLYPH_CELL_DIM: u32 = 32;

/// Per-glyph atlas UV coordinates and screen-space layout metrics.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct GlyphMetrics {
    /// Top-left normalized atlas UV `[u0, v0]`.
    pub uv_min: [f32; 2],
    /// Bottom-right normalized atlas UV `[u1, v1]`.
    pub uv_max: [f32; 2],
    /// Rasterized quad `[width, height]` in unscaled pixels.
    pub size_px: [f32; 2],
    /// Top-left offset `[dx, dy]` relative to the line pen origin.
    pub offset_px: [f32; 2],
    /// Horizontal cursor advance in unscaled pixels.
    pub advance_px: f32,
}

/// Pre-rasterized `512x512` `R8Unorm` Windows-1252 font atlas covering bytes `0x00..=0xFF`.
#[derive(Debug, Clone)]
pub struct Cp1252FontAtlas {
    pixels: Vec<u8>,
    glyphs: [GlyphMetrics; 256],
    line_height_px: f32,
}

impl Default for Cp1252FontAtlas {
    fn default() -> Self {
        Self::new_bitmap_fallback()
    }
}

impl Cp1252FontAtlas {
    /// Builds the deterministic embedded proportional CP1252 `512x512` `R8Unorm` bitmap atlas.
    pub fn new_bitmap_fallback() -> Self {
        let mut pixels = vec![0_u8; (FONT_ATLAS_DIM * FONT_ATLAS_DIM) as usize];
        let mut glyphs = [GlyphMetrics::default(); 256];
        for (code, slot) in glyphs.iter_mut().enumerate() {
            *slot = stamp_fallback_cell(&mut pixels, code as u8);
        }
        Self {
            pixels,
            glyphs,
            line_height_px: 14.0,
        }
    }

    /// Rasterizes all 256 Windows-1252 glyphs from a `.ttf`/`.otf` font via `skrifa` at `px_size`
    /// (falling back to the embedded CP1252 bitmap for unmapped glyphs or control bytes).
    pub fn from_ttf_bytes(ttf_bytes: &[u8], px_size: f32) -> Result<Self, String> {
        let font = FontRef::new(ttf_bytes).map_err(|e| format!("invalid TTF/OTF font: {e}"))?;
        let clamped_px = px_size.clamp(8.0, 26.0);
        let (size, loc) = (Size::new(clamped_px), LocationRef::default());
        let (g_metrics, gl_metrics) = (font.metrics(size, loc), font.glyph_metrics(size, loc));
        let (charmap, outlines) = (font.charmap(), font.outline_glyphs());

        let ascent = if g_metrics.ascent > 0.0 {
            g_metrics.ascent
        } else {
            clamped_px * 0.8
        };
        let baseline_y = (ascent.ceil() + 2.0).clamp(6.0, (GLYPH_CELL_DIM - 4) as f32);
        let line_height_px = (ascent - g_metrics.descent + g_metrics.leading).ceil().max(clamped_px);

        let mut pixels = vec![0_u8; (FONT_ATLAS_DIM * FONT_ATLAS_DIM) as usize];
        let mut glyphs = [GlyphMetrics::default(); 256];

        for (code, slot) in glyphs.iter_mut().enumerate() {
            let byte = code as u8;
            let Some((ch, gid)) = cp1252_byte_to_char(byte).and_then(|c| charmap.map(c).map(|g| (c, g))) else {
                *slot = stamp_fallback_cell(&mut pixels, byte);
                continue;
            };
            let adv = gl_metrics.advance_width(gid).unwrap_or(clamped_px * 0.5).max(1.0);
            if ch.is_whitespace() {
                *slot = GlyphMetrics {
                    advance_px: adv.round().max(3.0),
                    ..Default::default()
                };
                continue;
            }
            let mut pen = CellOutlinePen::new(2.0, baseline_y);
            let drew = outlines
                .get(gid)
                .is_some_and(|o| o.draw(DrawSettings::unhinted(size, loc), &mut pen).is_ok());
            *slot = if drew && !pen.segments.is_empty() {
                rasterize_pen_into_cell(&mut pixels, byte, &pen.segments, adv)
            } else {
                stamp_fallback_cell(&mut pixels, byte)
            };
        }
        Ok(Self {
            pixels,
            glyphs,
            line_height_px,
        })
    }

    /// Loads the best available TrueType font from VFS (`UI/*.ttf`, `font/*.ttf`), then the
    /// embedded `epaint_default_fonts::UBUNTU_LIGHT` vector TTF, falling back cleanly to the
    /// deterministic bitmap atlas if rasterization fails (`D5-10`).
    #[must_use]
    pub fn load_best_available(vfs: &AssetVfs, px_size: f32) -> Self {
        for candidate in ["UI/font.ttf", "UI/wyd.ttf", "font/font.ttf", "font/default.ttf"] {
            if let Ok(bytes) = vfs.read(candidate)
                && let Ok(atlas) = Self::from_ttf_bytes(&bytes, px_size)
            {
                return atlas;
            }
        }
        Self::from_ttf_bytes(epaint_default_fonts::UBUNTU_LIGHT, px_size)
            .unwrap_or_else(|_| Self::new_bitmap_fallback())
    }

    /// Raw `512x512` `R8Unorm` coverage byte slice (`262,144` bytes).
    #[inline]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// Atlas lookup metrics for a single Windows-1252 byte.
    #[inline]
    pub fn glyph(&self, cp1252_byte: u8) -> &GlyphMetrics {
        &self.glyphs[usize::from(cp1252_byte)]
    }

    /// Unscaled vertical line pitch in pixels (matching `RenderDevice::m_nFontSize + 1`).
    #[inline]
    pub const fn line_height_px(&self) -> f32 {
        self.line_height_px
    }

    /// Measures the rendered pixel width of a single-line CP1252 byte string (`TMFont2::GetRenderedWidth`).
    pub fn measure_cp1252_width(&self, cp1252_bytes: &[u8], scale: f32) -> f32 {
        let eff = if scale > 0.0 { scale } else { 1.0 };
        c_str_bytes(cp1252_bytes)
            .iter()
            .take_while(|&&b| b != b'\n' && b != b'\r')
            .map(|&b| self.glyphs[usize::from(b)].advance_px)
            .sum::<f32>()
            * eff
    }

    /// Encodes `text` as CP1252 and returns its rendered pixel width at `scale`.
    pub fn measure_utf8_width(&self, text: &str, scale: f32) -> f32 {
        self.measure_cp1252_width(&utf8_to_cp1252(text), scale)
    }

    /// Extracts the `32x32` `R8Unorm` cell bytes for `cp1252_byte` (useful for glyph tests).
    pub fn extract_cell_pixels(&self, cp1252_byte: u8) -> Vec<u8> {
        let (cx, cy) = cell_origin(cp1252_byte);
        let mut out = Vec::with_capacity((GLYPH_CELL_DIM * GLYPH_CELL_DIM) as usize);
        for row in 0..GLYPH_CELL_DIM {
            let start = ((cy + row) * FONT_ATLAS_DIM + cx) as usize;
            out.extend_from_slice(&self.pixels[start..start + GLYPH_CELL_DIM as usize]);
        }
        out
    }

    /// Uploads this `512x512` `R8Unorm` atlas into `cache` under [`TextureHandle::FONT_ATLAS`].
    pub fn upload_to_cache(&self, cache: &mut GpuTextureCache, gpu: GpuUploadCtx<'_>) -> TextureHandle {
        cache.upload_r8_font_atlas(gpu, FONT_ATLAS_DIM, FONT_ATLAS_DIM, &self.pixels)
    }

    /// Replicates `TMFont2::SetText` (`TMFont2.cpp:67-116`) 3-line `41/42`-byte legacy line wrap
    /// using [`is_clear_string`] at boundary index `41` (`')'`).
    pub fn wrap_tmfont2_lines(cp1252_bytes: &[u8]) -> Vec<&[u8]> {
        let mut rem = c_str_bytes(cp1252_bytes);
        if rem.is_empty() {
            return Vec::new();
        }
        let mut lines = Vec::with_capacity(3);
        for line_idx in 0..3_usize {
            if rem.len() <= 42 || line_idx == 2 {
                lines.push(rem);
                break;
            }
            let cut = if is_clear_string(rem, 41) != 0 { 42 } else { 41 };
            lines.push(&rem[..cut]);
            rem = &rem[cut..];
        }
        lines
    }
}

#[inline]
const fn cell_origin(byte: u8) -> (u32, u32) {
    ((byte as u32 % 16) * GLYPH_CELL_DIM, (byte as u32 / 16) * GLYPH_CELL_DIM)
}

fn stamp_fallback_cell(atlas: &mut [u8], byte: u8) -> GlyphMetrics {
    let (rows, advance_px) = fallback_cp1252_bitmap(byte);
    let (cx, cy) = cell_origin(byte);
    let (pad_x, pad_y, gw, gh) = (2_u32, 2_u32, 8_u32, 14_u32);
    for (ry, &mask) in rows.iter().take(gh as usize).enumerate() {
        let ay = cy + pad_y + ry as u32;
        for rx in 0..gw {
            if ((mask >> (7 - rx)) & 1) != 0 {
                atlas[(ay * FONT_ATLAS_DIM + cx + pad_x + rx) as usize] = 255;
            }
        }
    }
    let inv = 1.0 / FONT_ATLAS_DIM as f32;
    GlyphMetrics {
        uv_min: [(cx + pad_x) as f32 * inv, (cy + pad_y) as f32 * inv],
        uv_max: [(cx + pad_x + gw) as f32 * inv, (cy + pad_y + gh) as f32 * inv],
        size_px: [gw as f32, gh as f32],
        offset_px: [0.0, 0.0],
        advance_px,
    }
}

struct CellOutlinePen {
    origin_x: f32,
    baseline_y: f32,
    start: [f32; 2],
    curr: [f32; 2],
    segments: Vec<([f32; 2], [f32; 2])>,
}

impl CellOutlinePen {
    fn new(origin_x: f32, baseline_y: f32) -> Self {
        Self {
            origin_x,
            baseline_y,
            start: [0.0; 2],
            curr: [0.0; 2],
            segments: Vec::new(),
        }
    }

    #[inline]
    fn map(&self, x: f32, y: f32) -> [f32; 2] {
        [self.origin_x + x, self.baseline_y - y]
    }

    fn push_to(&mut self, pt: [f32; 2]) {
        if (pt[0] - self.curr[0]).abs() > 1e-4 || (pt[1] - self.curr[1]).abs() > 1e-4 {
            self.segments.push((self.curr, pt));
        }
        self.curr = pt;
    }
}

impl OutlinePen for CellOutlinePen {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.map(x, y);
        (self.start, self.curr) = (p, p);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.push_to(self.map(x, y));
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (p0, c, p2) = (self.curr, self.map(cx0, cy0), self.map(x, y));
        for step in 1..=4_u8 {
            let (t, u) = (f32::from(step) * 0.25, 1.0 - f32::from(step) * 0.25);
            let q = |i: usize| u * u * p0[i] + 2.0 * u * t * c[i] + t * t * p2[i];
            self.push_to([q(0), q(1)]);
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let (p0, c0, c1, p3) = (self.curr, self.map(cx0, cy0), self.map(cx1, cy1), self.map(x, y));
        for step in 1..=6_u8 {
            let (t, u) = (f32::from(step) / 6.0, 1.0 - f32::from(step) / 6.0);
            let cb =
                |i: usize| u * u * u * p0[i] + 3.0 * u * u * t * c0[i] + 3.0 * u * t * t * c1[i] + t * t * t * p3[i];
            self.push_to([cb(0), cb(1)]);
        }
    }

    fn close(&mut self) {
        self.push_to(self.start);
    }
}

fn rasterize_pen_into_cell(
    atlas: &mut [u8],
    byte: u8,
    segments: &[([f32; 2], [f32; 2])],
    advance_px: f32,
) -> GlyphMetrics {
    let min_x = segments.iter().fold(f32::INFINITY, |m, &(a, b)| m.min(a[0]).min(b[0]));
    let shift_x = if min_x < 1.0 { 1.0 - min_x } else { 0.0 };
    let (cx, cy, cell) = (cell_origin(byte).0, cell_origin(byte).1, GLYPH_CELL_DIM as usize);
    let mut hits = vec![0_u8; cell * cell];
    let mut crossings: Vec<(f32, i32)> = Vec::with_capacity(16);

    for py in 0..cell {
        for sub_y in 0..4_u8 {
            let scan_y = py as f32 + (f32::from(sub_y) + 0.5) * 0.25;
            crossings.clear();
            for &(a, b) in segments {
                if (a[1] <= scan_y && b[1] > scan_y) || (b[1] <= scan_y && a[1] > scan_y) {
                    let x = a[0] + (b[0] - a[0]) * ((scan_y - a[1]) / (b[1] - a[1])) + shift_x;
                    crossings.push((x, if b[1] > a[1] { 1 } else { -1 }));
                }
            }
            if crossings.is_empty() {
                continue;
            }
            crossings.sort_by(|l, r| l.0.total_cmp(&r.0));
            for (px, hit_slot) in hits[py * cell..(py + 1) * cell].iter_mut().enumerate() {
                for sub_x in 0..4_u8 {
                    let sample_x = px as f32 + (f32::from(sub_x) + 0.5) * 0.25;
                    let w: i32 = crossings
                        .iter()
                        .take_while(|&&(cx_p, _)| cx_p <= sample_x)
                        .map(|&(_, d)| d)
                        .sum();
                    *hit_slot += u8::from(w != 0);
                }
            }
        }
    }

    let (mut x0, mut y0, mut x1, mut y1) = (GLYPH_CELL_DIM, GLYPH_CELL_DIM, 0_u32, 0_u32);
    for (idx, &count) in hits.iter().enumerate() {
        if count > 0 {
            let (px, py) = ((idx % cell) as u32, (idx / cell) as u32);
            // Gamma-boost thin Light TTF stems (`powf(0.58)`) so 12px UI glyphs match crisp GDI/ClearType legibility.
            let cov = (f32::from(count) / 16.0).powf(0.58);
            atlas[((cy + py) * FONT_ATLAS_DIM + cx + px) as usize] = (cov * 255.0).round().clamp(0.0, 255.0) as u8;
            (x0, y0, x1, y1) = (x0.min(px), y0.min(py), x1.max(px + 1), y1.max(py + 1));
        }
    }
    if x1 <= x0 || y1 <= y0 {
        return GlyphMetrics {
            advance_px: advance_px.round().max(1.0),
            ..Default::default()
        };
    }
    let inv = 1.0 / FONT_ATLAS_DIM as f32;
    GlyphMetrics {
        uv_min: [(cx + x0) as f32 * inv, (cy + y0) as f32 * inv],
        uv_max: [(cx + x1) as f32 * inv, (cy + y1) as f32 * inv],
        size_px: [(x1 - x0) as f32, (y1 - y0) as f32],
        offset_px: [(x0 as f32 - 2.0 - shift_x).round(), y0 as f32 - 2.0],
        advance_px: advance_px.round().max(1.0),
    }
}
