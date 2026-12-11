//! Translator from renderer-agnostic [`UiDrawPrimitive`] commands into [`DrawBatcher2D`].

#![forbid(unsafe_code)]

use tmclient_assets::tex_policy::TextureCategory;

use crate::{
    gpu::{BlendMode2D, GpuTextureCache, TextureHandle, textures::GpuUploadCtx},
    try_upload_vfs_ui_tex,
    ui_render::{Cp1252FontAtlas, DrawBatcher2D, TextRunStyle2D, TexturedQuad2D},
    vfs::AssetVfs,
    widgets::{ScreenRect, TextAlign, UiDrawPrimitive, resolve_atlas_quad},
};

/// Borrowed font, texture cache, VFS, and optional GPU upload resources for 2D primitive batching.
pub struct BatchRenderCtx<'a> {
    pub font: &'a Cp1252FontAtlas,
    pub cache: &'a mut GpuTextureCache,
    pub vfs: Option<&'a AssetVfs>,
    pub gpu: GpuUploadCtx<'a>,
    pub now_ms: u32,
}

/// Translates renderer-agnostic [`UiDrawPrimitive`] commands into [`DrawBatcher2D`].
pub fn translate_primitives_to_batcher(
    primitives: &[UiDrawPrimitive],
    batcher: &mut DrawBatcher2D,
    rc: &mut BatchRenderCtx<'_>,
) {
    for prim in primitives {
        rc.emit(batcher, prim);
    }
}

impl BatchRenderCtx<'_> {
    fn emit(&mut self, b: &mut DrawBatcher2D, prim: &UiDrawPrimitive) {
        match prim {
            UiDrawPrimitive::SolidRect {
                dst_rect: r,
                color_argb: c,
            } => {
                b.push_solid_rect(r.x, r.y, r.width, r.height, *c, BlendMode2D::Alpha);
            }
            UiDrawPrimitive::SpriteQuad {
                texture_index,
                src_rect,
                dst_rect,
                color_argb,
            } => {
                self.emit_sprite(b, *texture_index, *src_rect, *dst_rect, *color_argb);
            }
            UiDrawPrimitive::ProgressBar {
                dst_rect: r,
                ratio,
                fill_color_argb: fc,
                bg_color_argb: bg,
                style,
                texture_set,
            } => {
                if *texture_set < 0 && (*bg & 0xFF00_0000) != 0 {
                    b.push_solid_rect(r.x, r.y, r.width, r.height, *bg, BlendMode2D::Alpha);
                }
                let p = ratio.clamp(0.0, 1.0);
                if p <= 0.0 {
                    return;
                }
                if *style == 2 && *texture_set < 0 {
                    b.push_progress_fan(r.x, r.y, r.width, r.height, p, *fc);
                    return;
                }
                let fill = if *style == 3 {
                    ScreenRect::new(r.x, r.y + r.height * (1.0 - p), r.width, r.height * p)
                } else {
                    ScreenRect::new(r.x, r.y, r.width * p, r.height)
                };
                if let Some(mut sq) = resolve_atlas_quad(self.cache.ui_atlas(), *texture_set, 0, fill, 0xFFFF_FFFF) {
                    // `D5-12` (`SControl_Buttons.cpp:416-431`): slice source UV width/height proportionally
                    // to `p` on textured progress bars so sprites clip cleanly without squashing!
                    if let UiDrawPrimitive::SpriteQuad { ref mut src_rect, .. } = sq {
                        if *style == 3 {
                            let new_h = ((src_rect[3] as f32) * p).round().max(1.0) as i32;
                            src_rect[1] += src_rect[3] - new_h;
                            src_rect[3] = new_h;
                        } else {
                            src_rect[2] = ((src_rect[2] as f32) * p).round().max(1.0) as i32;
                        }
                    }
                    self.emit(b, &sq);
                } else {
                    b.push_solid_rect(fill.x, fill.y, fill.width, fill.height, *fc, BlendMode2D::Alpha);
                }
            }
            UiDrawPrimitive::TextLabel {
                dst_rect: r,
                text_cp1252,
                color_argb,
                shadow,
                align,
                check_zero,
            } => {
                let st = TextRunStyle2D {
                    color_argb: *color_argb,
                    shade_argb: shadow.then_some(0xFF00_0000),
                    check_zero: *check_zero,
                    ..Default::default()
                };
                let lh = self.font.line_height_px().max(10.0);
                let max_w = if r.width > 12.0 { r.width - 2.0 } else { f32::INFINITY };
                let tw = self.font.measure_cp1252_width(text_cp1252, 1.0);
                let multiline = r.height >= lh * 1.9 && tw > max_w;
                if multiline {
                    let lines = wrap_cp1252_to_width(
                        self.font,
                        text_cp1252,
                        max_w,
                        ((r.height / lh).floor() as usize).clamp(1, 6),
                    );
                    let total_h = (lines.len() as f32) * lh;
                    let start_y = r.y + ((r.height - total_h) * 0.5).max(0.0);
                    for (li, line) in lines.into_iter().enumerate() {
                        let lw = self.font.measure_cp1252_width(line, 1.0);
                        let tx = aligned_text_x(*r, lw, *align);
                        b.push_cp1252_text(self.font, tx, start_y + (li as f32) * lh, line, &st);
                    }
                } else {
                    // WYD `.rc.bin` stores placeholder widths (`30..50px`) on short single-line labels
                    // (`Coin`, `Exp`, `"Conectar"`, `"Criar Personagem"`); only clip when a run massively
                    // overflows its box so classic `.rc.bin` captions are never truncated mid-word.
                    let clip_limit = (max_w * 1.6).max(96.0);
                    let clipped = if tw > clip_limit {
                        clip_cp1252_to_width(self.font, text_cp1252, max_w)
                    } else {
                        text_cp1252.as_slice()
                    };
                    let cw = self.font.measure_cp1252_width(clipped, 1.0);
                    let tx = aligned_text_x(*r, cw, *align).round();
                    let ty = (r.y + ((r.height - lh) * 0.5).max(0.0)).round();
                    b.push_cp1252_text(self.font, tx, ty, clipped, &st);
                }
            }
            UiDrawPrimitive::Preview3D { .. } => {}
        }
    }

    fn emit_sprite(&mut self, b: &mut DrawBatcher2D, ti: i32, [sx, sy, sw, sh]: [i32; 4], r: ScreenRect, col: u32) {
        if ti < 0 {
            if (col & 0xFF00_0000) != 0 {
                b.push_solid_rect(r.x, r.y, r.width, r.height, col, BlendMode2D::Alpha);
            }
            return;
        }
        let handle = TextureHandle::from_category(TextureCategory::Ui, ti as u32);
        if self.cache.get(handle).is_none() {
            try_upload_vfs_ui_tex(self.cache, self.vfs, self.gpu, ti as usize, self.now_ms);
        }
        self.cache.touch(handle, self.now_ms);
        let (dw, dh) = (
            (sx.max(0) + sw.max(1)).max(256) as u32,
            (sy.max(0) + sh.max(1)).max(256) as u32,
        );
        let (tw, th) = self.cache.dimensions(handle).unwrap_or((dw, dh));
        let (fw, fh) = (tw.max(1) as f32, th.max(1) as f32);
        let uv_rect = [
            sx as f32 / fw,
            sy as f32 / fh,
            (sx + sw) as f32 / fw,
            (sy + sh) as f32 / fh,
        ];
        b.push_textured_quad(&TexturedQuad2D {
            texture: handle,
            dst_rect: [r.x, r.y, r.width, r.height],
            uv_rect,
            argb_color: col,
            rotation_rad: 0.0,
            blend_mode: BlendMode2D::Alpha,
        });
    }
}

#[inline]
fn aligned_text_x(r: ScreenRect, tw: f32, align: TextAlign) -> f32 {
    match align {
        TextAlign::Left => r.x + 2.0,
        TextAlign::NoMargin => r.x,
        TextAlign::Center | TextAlign::Battle => r.x + (r.width - tw) * 0.5,
        TextAlign::Right => r.x + (r.width - tw - 2.0).max(0.0),
    }
}

fn clip_cp1252_to_width<'a>(font: &Cp1252FontAtlas, bytes: &'a [u8], max_w: f32) -> &'a [u8] {
    if !max_w.is_finite() {
        return bytes;
    }
    let mut acc = 0.0_f32;
    let mut end = 0_usize;
    for (idx, &b) in bytes.iter().enumerate() {
        if b == 0 || b == b'\n' || b == b'\r' {
            break;
        }
        let adv = font.glyph(b).advance_px;
        if end > 0 && acc + adv > max_w {
            break;
        }
        acc += adv;
        end = idx + 1;
    }
    &bytes[..end]
}

fn wrap_cp1252_to_width<'a>(font: &Cp1252FontAtlas, bytes: &'a [u8], max_w: f32, max_lines: usize) -> Vec<&'a [u8]> {
    let nul = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let mut rem = &bytes[..nul];
    let mut out = Vec::with_capacity(max_lines.min(6));
    while !rem.is_empty() && out.len() < max_lines {
        if let Some(nl) = rem.iter().position(|&b| b == b'\n') {
            let line = rem[..nl].strip_suffix(b"\r").unwrap_or(&rem[..nl]);
            let mut sub = line;
            while !sub.is_empty() && out.len() < max_lines {
                let cut = split_width_idx(font, sub, max_w);
                out.push(&sub[..cut]);
                sub = sub[cut..].trim_ascii_start();
            }
            rem = &rem[nl + 1..];
            continue;
        }
        let cut = split_width_idx(font, rem, max_w);
        out.push(&rem[..cut]);
        rem = rem[cut..].trim_ascii_start();
    }
    out
}

fn split_width_idx(font: &Cp1252FontAtlas, line: &[u8], max_w: f32) -> usize {
    let mut acc = 0.0_f32;
    let mut last_space = None;
    for (i, &b) in line.iter().enumerate() {
        let adv = font.glyph(b).advance_px;
        if b == b' ' {
            last_space = Some(i);
        }
        if i > 0 && acc + adv > max_w {
            return last_space.filter(|&sp| sp > 0).unwrap_or(i);
        }
        acc += adv;
    }
    line.len()
}
