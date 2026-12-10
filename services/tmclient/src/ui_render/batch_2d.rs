//! Sorted 2D draw batcher (`DrawBatcher2D`) grouping solid rects, single-texture sprites,
//! dual-texture masks (`FVF 580`), octagonal cooldown fans, `TMFont2` CP1252 text runs,
//! and `TMFont3` floating damage digits by `(layer, BlendMode2D, TextureHandle)`.

use tmclient_assets::{tex_policy::TextureCategory, tex_set_atlas::UiTextureAtlas};
use tmclient_common::strings::c_str_bytes;

use crate::{
    gpu::{
        BlendMode2D, GpuTextureCache, MODE_DUAL_TEX_MASK, MODE_FONT_R8, MODE_SINGLE_TEX, MODE_SOLID, Pipeline2D,
        TextureHandle, UiVertex2D, argb_to_rgba_f32, build_progress_fan_vertices,
    },
    ui_render::{
        Cp1252FontAtlas, DamageNumber2D, DrawCommand2D, DualTexturedQuad2D, GlyphMetrics, TexturedQuad2D,
        layout_tmfont3_damage, utf8_to_cp1252,
    },
};

/// Styling options for `TMFont2` CP1252 text runs.
#[derive(Debug, Clone, Copy)]
pub struct TextRunStyle2D {
    /// Foreground `0xAARRGGBB` text color.
    pub color_argb: u32,
    /// Optional `(+1, +1)` drop-shadow `0xAARRGGBB` color (`Some(0xFF00_0000)` in `TMFont2`).
    pub shade_argb: Option<u32>,
    /// Uniform glyph scale multiplier (`1.0` = native pixel size).
    pub scale: f32,
    /// Replicates `TMFont2` `bCheckZero` (`'/'` slash drawn over every `'0'` digit).
    pub check_zero: bool,
    /// Enables legacy 3-line `41/42`-byte `TMFont2` wrapping (`true` = multi-line stacked).
    pub wrap_legacy_3lines: bool,
    /// Blend pipeline mode (`Alpha` by default).
    pub blend_mode: BlendMode2D,
}

impl Default for TextRunStyle2D {
    fn default() -> Self {
        Self {
            color_argb: 0xFFFF_FFFF,
            shade_argb: Some(0xFF00_0000),
            scale: 1.0,
            check_zero: false,
            wrap_legacy_3lines: false,
            blend_mode: BlendMode2D::Alpha,
        }
    }
}

#[derive(Clone)]
struct PendingSpan {
    key: (u16, BlendMode2D, TextureHandle, TextureHandle),
    vtx_start: u32,
    vtx_count: u32,
}

/// Frame-level 2D batch collector sorting primitives by `(layer, BlendMode2D, TextureHandle)`
/// and rendering coalesced `TriangleList` batches through [`Pipeline2D`].
#[derive(Default)]
pub struct DrawBatcher2D {
    current_layer: u16,
    raw_vertices: Vec<UiVertex2D>,
    pending: Vec<PendingSpan>,
    sorted_vertices: Vec<UiVertex2D>,
    commands: Vec<DrawCommand2D>,
    dirty: bool,
    finalize_sort_count: u64,
}

impl DrawBatcher2D {
    /// Creates an empty 2D draw batcher with pre-allocated scratch buffers.
    pub fn new() -> Self {
        Self::default()
    }

    /// Resets all queued geometry and draw commands for a new frame.
    pub fn clear(&mut self) {
        self.current_layer = 0;
        self.raw_vertices.clear();
        self.pending.clear();
        self.sorted_vertices.clear();
        self.commands.clear();
        self.dirty = false;
    }

    /// Returns `true` when no 2D spans have been queued since the last [`Self::clear`].
    #[inline]
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }

    /// Returns the number of coalesced [`DrawCommand2D`] batches produced by the last [`Self::finalize_batches`].
    #[inline]
    #[must_use]
    pub fn command_count(&self) -> usize {
        self.commands.len()
    }

    /// Cumulative count of actual sort+coalesce passes executed by [`Self::finalize_batches`].
    #[inline]
    #[must_use]
    pub const fn finalize_sort_count(&self) -> u64 {
        self.finalize_sort_count
    }

    /// Sets the painter z-layer applied to subsequent `push_*` calls (`0` by default).
    #[inline]
    pub fn set_layer(&mut self, layer: u16) {
        self.current_layer = layer;
    }

    /// Queues an untextured solid rectangle (`MODE_SOLID`).
    pub fn push_solid_rect(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32, blend: BlendMode2D) {
        if w > 0.0 && h > 0.0 {
            let (key, c) = (
                (blend, TextureHandle::NONE, TextureHandle::NONE),
                quad_corners([x, y, w, h], 0.0),
            );
            self.push_quad_raw(key, c, [0.0; 4], [0.0; 4], argb, MODE_SOLID);
        }
    }

    /// Queues a single-textured sprite quad (`MODE_SINGLE_TEX` / `FVF 324`).
    pub fn push_textured_quad(&mut self, q: &TexturedQuad2D) {
        if q.dst_rect[2] > 0.0 && q.dst_rect[3] > 0.0 {
            let c = quad_corners(q.dst_rect, q.rotation_rad);
            let key = (q.blend_mode, q.texture, TextureHandle::NONE);
            self.push_quad_raw(key, c, q.uv_rect, [0.0; 4], q.argb_color, MODE_SINGLE_TEX);
        }
    }

    /// Queues a dual-textured masked quad (`MODE_DUAL_TEX_MASK` / `FVF 580`), fixing the
    /// legacy `RenderDevice_Rect.cpp:426,506,586` wrong-buffer stride bug.
    pub fn push_dual_textured_quad(&mut self, q: &DualTexturedQuad2D) {
        if q.dst_rect[2] > 0.0 && q.dst_rect[3] > 0.0 {
            let c = quad_corners(q.dst_rect, 0.0);
            let key = (q.blend_mode, q.primary_tex, q.secondary_tex);
            self.push_quad_raw(key, c, q.uv1_rect, q.uv2_rect, q.argb_color, MODE_DUAL_TEX_MASK);
        }
    }

    /// Queues an octagonal cooldown fan (`RenderRectProgress2`, `progress` in `0.0..=1.0`).
    pub fn push_progress_fan(&mut self, x: f32, y: f32, w: f32, h: f32, progress: f32, argb: u32) {
        let verts = build_progress_fan_vertices(x, y, w, h, progress, argb);
        self.push_span(BlendMode2D::Alpha, TextureHandle::NONE, TextureHandle::NONE, &verts);
    }

    /// Queues a CP1252 byte string using `atlas` (`MODE_FONT_R8`), supporting `(+1, +1)`
    /// `TMFont2` drop shadows, `bCheckZero` (`'/'` over `'0'`), and 3-line `41/42`-byte wrapping.
    pub fn push_cp1252_text(&mut self, atlas: &Cp1252FontAtlas, x: f32, y: f32, bytes: &[u8], style: &TextRunStyle2D) {
        let trimmed = c_str_bytes(bytes);
        if trimmed.is_empty() {
            return;
        }
        let scale = if style.scale > 0.0 { style.scale } else { 1.0 };
        let lines = if style.wrap_legacy_3lines {
            Cp1252FontAtlas::wrap_tmfont2_lines(trimmed)
        } else {
            vec![trimmed]
        };
        let pitch = atlas.line_height_px() * scale;

        if let Some(shade) = style.shade_argb {
            for (idx, line) in lines.iter().enumerate() {
                let pos = (x + 1.0, y + 1.0 + (idx as f32) * pitch);
                self.emit_glyph_line(atlas, pos, line, scale, shade, style);
            }
        }
        for (idx, line) in lines.iter().enumerate() {
            let pos = (x, y + (idx as f32) * pitch);
            self.emit_glyph_line(atlas, pos, line, scale, style.color_argb, style);
        }
    }

    /// Convenience UTF-8 wrapper around [`Self::push_cp1252_text`].
    pub fn push_utf8_text(&mut self, atlas: &Cp1252FontAtlas, x: f32, y: f32, text: &str, style: &TextRunStyle2D) {
        self.push_cp1252_text(atlas, x, y, &utf8_to_cp1252(text), style);
    }

    /// Queues `TMFont3` floating damage digits (`UI sets 137..141`), falling back to `atlas`
    /// `TMFont2` text when `dmg.damage_type == 0`.
    pub fn push_tmfont3_damage(
        &mut self,
        font_atlas: &Cp1252FontAtlas,
        ui_atlas: &UiTextureAtlas,
        cache: &GpuTextureCache,
        dmg: &DamageNumber2D<'_>,
    ) {
        if dmg.damage_type == 0 {
            let alpha = ((1.0 - dmg.visual_progress.clamp(0.0, 1.0)) * 255.0).round() as u32;
            let style = TextRunStyle2D {
                color_argb: (alpha << 24) | 0x00FF_FFFF,
                shade_argb: Some(alpha << 24),
                scale: dmg.curr_scale.max(0.5),
                ..TextRunStyle2D::default()
            };
            self.push_cp1252_text(font_atlas, dmg.origin_px[0], dmg.origin_px[1], dmg.text, &style);
            return;
        }
        for sq in layout_tmfont3_damage(ui_atlas, dmg) {
            let handle = TextureHandle::from_category(TextureCategory::Ui, sq.ui_texture_index);
            let (tw, th) = cache.dimensions(handle).unwrap_or((256, 256));
            let (fw, fh) = (tw.max(1) as f32, th.max(1) as f32);
            let ([sx, sy, sw, sh], [cx, cy, dw, dh]) = (sq.src_rect, sq.dst_center_wh);
            self.push_textured_quad(&TexturedQuad2D {
                texture: handle,
                dst_rect: [cx - dw * 0.5, cy - dh * 0.5, dw, dh],
                uv_rect: [sx / fw, sy / fh, (sx + sw) / fw, (sy + sh) / fh],
                argb_color: sq.argb_color,
                rotation_rad: 0.0,
                blend_mode: BlendMode2D::Alpha,
            });
        }
    }

    /// Sorts queued spans stably by `(layer, BlendMode2D, primary_tex, secondary_tex)` and
    /// coalesces adjacent identical keys into minimal [`DrawCommand2D`] slices.
    pub fn finalize_batches(&mut self) -> (&[UiVertex2D], &[DrawCommand2D]) {
        if !self.dirty {
            return (&self.sorted_vertices, &self.commands);
        }
        self.dirty = false;
        self.finalize_sort_count = self.finalize_sort_count.wrapping_add(1);
        self.sorted_vertices.clear();
        self.commands.clear();
        let mut order: Vec<usize> = (0..self.pending.len()).collect();
        order.sort_by_key(|&idx| self.pending[idx].key.0);

        for idx in order {
            let span = &self.pending[idx];
            let (v_start, v_end) = (span.vtx_start as usize, (span.vtx_start + span.vtx_count) as usize);
            let dst_start = self.sorted_vertices.len() as u32;
            self.sorted_vertices
                .extend_from_slice(&self.raw_vertices[v_start..v_end]);
            let dst_end = self.sorted_vertices.len() as u32;
            let (layer, blend_mode, primary_tex, secondary_tex) = span.key;

            if let Some(last) = self.commands.last_mut()
                && (last.layer, last.blend_mode, last.primary_tex, last.secondary_tex) == span.key
                && last.vertex_range.end == dst_start
            {
                last.vertex_range.end = dst_end;
            } else {
                let vertex_range = dst_start..dst_end;
                self.commands.push(DrawCommand2D {
                    layer,
                    blend_mode,
                    primary_tex,
                    secondary_tex,
                    vertex_range,
                });
            }
        }
        (&self.sorted_vertices, &self.commands)
    }

    /// Finalizes batches, uploads vertices to `pipeline`, and records all 2D draw calls into `rpass`.
    pub fn render_in_pass(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipeline: &mut Pipeline2D,
        cache: &mut GpuTextureCache,
        viewport: [f32; 2],
        rpass: &mut wgpu::RenderPass<'_>,
    ) {
        self.finalize_batches();
        if self.commands.is_empty() {
            return;
        }
        for cmd in &self.commands {
            if !cmd.secondary_tex.is_none() {
                cache.prepare_dual_bind_group(device, pipeline, cmd.primary_tex, cmd.secondary_tex);
            }
        }
        pipeline.update_viewport(queue, viewport[0], viewport[1]);
        pipeline.upload_vertices(device, queue, &self.sorted_vertices);
        rpass.set_bind_group(0, pipeline.screen_bind_group(), &[]);
        rpass.set_vertex_buffer(0, pipeline.vertex_buffer().slice(..));

        let mut active_blend: Option<BlendMode2D> = None;
        for cmd in &self.commands {
            if active_blend != Some(cmd.blend_mode) {
                rpass.set_pipeline(pipeline.pipeline_for(cmd.blend_mode));
                active_blend = Some(cmd.blend_mode);
            }
            let bg = cache.get_bind_group(pipeline, cmd.primary_tex, cmd.secondary_tex);
            rpass.set_bind_group(1, bg, &[]);
            rpass.draw(cmd.vertex_range.clone(), 0..1);
        }
    }

    fn emit_glyph_line(
        &mut self,
        atlas: &Cp1252FontAtlas,
        (start_x, y): (f32, f32),
        line: &[u8],
        scale: f32,
        argb: u32,
        style: &TextRunStyle2D,
    ) {
        let mut cx = start_x;
        let slash = *atlas.glyph(b'/');
        for &b in line.iter().take_while(|&&ch| ch != b'\n' && ch != b'\r') {
            let g = *atlas.glyph(b);
            self.emit_one_glyph(&g, cx, y, scale, argb, style.blend_mode);
            if style.check_zero && b == b'0' {
                let sx = cx + (g.advance_px - slash.advance_px) * 0.5 * scale;
                self.emit_one_glyph(&slash, sx, y, scale, argb, style.blend_mode);
            }
            cx += g.advance_px * scale;
        }
    }

    fn emit_one_glyph(&mut self, g: &GlyphMetrics, x: f32, y: f32, s: f32, argb: u32, blend: BlendMode2D) {
        if g.size_px[0] > 0.0 && g.size_px[1] > 0.0 {
            let dst = [
                x + g.offset_px[0] * s,
                y + g.offset_px[1] * s,
                g.size_px[0] * s,
                g.size_px[1] * s,
            ];
            let uv = [g.uv_min[0], g.uv_min[1], g.uv_max[0], g.uv_max[1]];
            self.push_quad_raw(
                (blend, TextureHandle::FONT_ATLAS, TextureHandle::NONE),
                quad_corners(dst, 0.0),
                uv,
                [0.0; 4],
                argb,
                MODE_FONT_R8,
            );
        }
    }

    fn push_quad_raw(
        &mut self,
        (blend, p_tex, s_tex): (BlendMode2D, TextureHandle, TextureHandle),
        corners: [[f32; 2]; 4],
        uv1: [f32; 4],
        uv2: [f32; 4],
        argb: u32,
        mode: u32,
    ) {
        let color_rgba = argb_to_rgba_f32(argb);
        let uvs1 = [[uv1[0], uv1[1]], [uv1[2], uv1[1]], [uv1[2], uv1[3]], [uv1[0], uv1[3]]];
        let uvs2 = [[uv2[0], uv2[1]], [uv2[2], uv2[1]], [uv2[2], uv2[3]], [uv2[0], uv2[3]]];
        let mk = |i: usize| UiVertex2D {
            pos: corners[i],
            uv1: uvs1[i],
            uv2: uvs2[i],
            color_rgba,
            mode,
        };
        self.push_span(blend, p_tex, s_tex, &[mk(0), mk(1), mk(2), mk(0), mk(2), mk(3)]);
    }

    fn push_span(&mut self, blend: BlendMode2D, p_tex: TextureHandle, s_tex: TextureHandle, verts: &[UiVertex2D]) {
        if !verts.is_empty() {
            let (vtx_start, vtx_count) = (self.raw_vertices.len() as u32, verts.len() as u32);
            self.raw_vertices.extend_from_slice(verts);
            self.pending.push(PendingSpan {
                key: (self.current_layer, blend, p_tex, s_tex),
                vtx_start,
                vtx_count,
            });
            self.dirty = true;
        }
    }
}

fn quad_corners([x, y, w, h]: [f32; 4], angle_rad: f32) -> [[f32; 2]; 4] {
    if angle_rad.abs() <= 1e-4 {
        return [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
    }
    let (rx, ry) = (w * 0.5, h * 0.5);
    let ((cx, cy), (s, c)) = ((x + rx, y + ry), angle_rad.sin_cos());
    let rot = |lx: f32, ly: f32| [lx * c - ly * s + cx, lx * s + ly * c + cy];
    [rot(-rx, -ry), rot(rx, -ry), rot(rx, ry), rot(-rx, ry)]
}
