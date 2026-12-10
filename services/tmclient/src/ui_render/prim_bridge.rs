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
                if *style == 2 {
                    b.push_progress_fan(r.x, r.y, r.width, r.height, p, *fc);
                    return;
                }
                let fill = if *style == 3 {
                    ScreenRect::new(r.x, r.y + r.height * (1.0 - p), r.width, r.height * p)
                } else {
                    ScreenRect::new(r.x, r.y, r.width * p, r.height)
                };
                if let Some(sq) = resolve_atlas_quad(self.cache.ui_atlas(), *texture_set, 0, fill, *fc) {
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
                let tw = self.font.measure_cp1252_width(text_cp1252, 1.0);
                let tx = match align {
                    TextAlign::Left => r.x + 2.0,
                    TextAlign::NoMargin => r.x,
                    TextAlign::Center | TextAlign::Battle => r.x + ((r.width - tw) * 0.5).max(0.0),
                    TextAlign::Right => r.x + r.width - tw - 2.0,
                };
                let ty = r.y + ((r.height - self.font.line_height_px()) * 0.5).max(0.0);
                let st = TextRunStyle2D {
                    color_argb: *color_argb,
                    shade_argb: shadow.then_some(0xFF00_0000),
                    check_zero: *check_zero,
                    ..Default::default()
                };
                b.push_cp1252_text(self.font, tx, ty, text_cp1252, &st);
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
