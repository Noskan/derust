//! Safe `egui-wgpu 0.36.2` overlay render pass (`EguiWgpuPass`) for the `[F5]` QoL Hub.
//!
//! Wraps [`egui_wgpu::Renderer`] in `100%` Safe Rust (`#![forbid(unsafe_code)]`), uploading font
//! and UI texture deltas, updating vertex/index/uniform buffers, and compositing tessellated
//! [`egui::ClippedPrimitive`] batches into a `wgpu::RenderPass<'static>` (`rp.forget_lifetime()`)
//! directly over the classic 2D HUD or an offscreen headless target (**Phase 3 — Wave 19 Part C**).

#![forbid(unsafe_code)]

use crate::gpu::GpuContext;

/// Safe `wgpu 30` + `egui_wgpu 0.36.2` renderer pass for [`super::qol_egui::QolEguiHub`].
pub struct EguiWgpuPass {
    renderer: egui_wgpu::Renderer,
    target_format: wgpu::TextureFormat,
    last_primitive_count: usize,
    total_textures_uploaded: usize,
    total_textures_freed: usize,
}

impl EguiWgpuPass {
    /// Creates an [`EguiWgpuPass`] with [`egui_wgpu::RendererOptions::default()`] targeting
    /// `output_color_format` (`Rgba8Unorm` or `Bgra8Unorm`).
    #[must_use]
    pub fn new(device: &wgpu::Device, output_color_format: wgpu::TextureFormat) -> Self {
        Self::with_options(device, output_color_format, egui_wgpu::RendererOptions::default())
    }

    /// Creates an [`EguiWgpuPass`] with explicit [`egui_wgpu::RendererOptions`].
    #[must_use]
    pub fn with_options(
        device: &wgpu::Device,
        output_color_format: wgpu::TextureFormat,
        options: egui_wgpu::RendererOptions,
    ) -> Self {
        let renderer = egui_wgpu::Renderer::new(device, output_color_format, options);
        Self {
            renderer,
            target_format: output_color_format,
            last_primitive_count: 0,
            total_textures_uploaded: 0,
            total_textures_freed: 0,
        }
    }

    /// Creates an [`EguiWgpuPass`] matched to an initialized [`GpuContext`].
    #[must_use]
    pub fn for_context(gpu: &GpuContext) -> Self {
        Self::new(gpu.device(), gpu.color_format())
    }

    /// Builds a sanitized [`egui_wgpu::ScreenDescriptor`] from physical pixel dimensions and DPI scale.
    #[must_use]
    pub fn screen_descriptor(width: u32, height: u32, pixels_per_point: f32) -> egui_wgpu::ScreenDescriptor {
        let ppp = if pixels_per_point.is_finite() && pixels_per_point > 0.0 {
            pixels_per_point
        } else {
            1.0
        };
        egui_wgpu::ScreenDescriptor {
            size_in_pixels: [width.max(1), height.max(1)],
            pixels_per_point: ppp,
        }
    }

    /// Uploads all newly created or modified font/UI textures in `textures_delta.set`.
    pub fn apply_textures_set(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        textures_delta: &egui::TexturesDelta,
    ) {
        for (id, deltas) in &textures_delta.set {
            for image_delta in deltas {
                self.renderer.update_texture(device, queue, *id, image_delta);
                self.total_textures_uploaded += 1;
            }
        }
    }

    /// Frees any retired `egui` textures listed in `textures_delta.free` after rendering.
    pub fn apply_textures_free(&mut self, textures_delta: &egui::TexturesDelta) {
        for id in &textures_delta.free {
            self.renderer.free_texture(id);
            self.total_textures_freed += 1;
        }
    }

    /// Uploads `textures_delta.set` and calls [`egui_wgpu::Renderer::update_buffers`] prior to opening
    /// the target render pass.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        primitives: &[egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
        screen: &egui_wgpu::ScreenDescriptor,
    ) -> Vec<wgpu::CommandBuffer> {
        self.apply_textures_set(device, queue, textures_delta);
        self.last_primitive_count = primitives.len();
        self.renderer.update_buffers(device, queue, encoder, primitives, screen)
    }

    /// Draws prepared `primitives` into an active `wgpu::RenderPass<'static>` obtained via
    /// [`wgpu::RenderPass::forget_lifetime`].
    pub fn render_into_pass(
        &self,
        render_pass: &mut wgpu::RenderPass<'static>,
        primitives: &[egui::ClippedPrimitive],
        screen: &egui_wgpu::ScreenDescriptor,
    ) {
        if !primitives.is_empty() {
            self.renderer.render(render_pass, primitives, screen);
        }
    }

    /// Prepares texture deltas and GPU buffers, encodes a dedicated overlay render pass onto
    /// `target_view` (`LoadOp::Load` when `clear_color` is `None` so it composites over the 2D HUD),
    /// renders via `rp.forget_lifetime()`, and frees retired textures.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_overlay_pass(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target_view: &wgpu::TextureView,
        clear_color: Option<wgpu::Color>,
        primitives: &[egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
        screen: &egui_wgpu::ScreenDescriptor,
    ) -> Vec<wgpu::CommandBuffer> {
        let user_cmds = self.prepare(device, queue, encoder, primitives, textures_delta, screen);
        if !primitives.is_empty() || clear_color.is_some() {
            let load = clear_color.map_or(wgpu::LoadOp::Load, wgpu::LoadOp::Clear);
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tmclient_qol_egui_pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let mut static_pass = pass.forget_lifetime();
            self.render_into_pass(&mut static_pass, primitives, screen);
        }
        self.apply_textures_free(textures_delta);
        user_cmds
    }

    /// Executes a complete headless offscreen `wgpu` submission on `gpu.offscreen_color_view()`,
    /// returning `false` only when `gpu` has no offscreen color attachment.
    pub fn submit_headless_frame(
        &mut self,
        gpu: &GpuContext,
        clear_color: Option<wgpu::Color>,
        primitives: &[egui::ClippedPrimitive],
        textures_delta: &egui::TexturesDelta,
        pixels_per_point: f32,
    ) -> bool {
        let Some(target_view) = gpu.offscreen_color_view() else {
            return false;
        };
        let (w, h) = gpu.dimensions();
        let screen = Self::screen_descriptor(w, h, pixels_per_point);
        let mut encoder = gpu.device().create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("tmclient_egui_headless_encoder"),
        });
        let mut cmds = self.encode_overlay_pass(
            gpu.device(),
            gpu.queue(),
            &mut encoder,
            target_view,
            clear_color,
            primitives,
            textures_delta,
            &screen,
        );
        cmds.push(encoder.finish());
        gpu.queue().submit(cmds);
        true
    }

    /// Output color attachment format configured on the underlying [`egui_wgpu::Renderer`].
    #[must_use]
    pub const fn target_format(&self) -> wgpu::TextureFormat {
        self.target_format
    }

    /// Clipped primitive count prepared during the most recent frame.
    #[must_use]
    pub const fn last_primitive_count(&self) -> usize {
        self.last_primitive_count
    }

    /// Cumulative number of font and UI texture deltas uploaded to `wgpu`.
    #[must_use]
    pub const fn total_textures_uploaded(&self) -> usize {
        self.total_textures_uploaded
    }

    /// Cumulative number of `egui` textures freed from `wgpu`.
    #[must_use]
    pub const fn total_textures_freed(&self) -> usize {
        self.total_textures_freed
    }

    /// Immutable access to the underlying [`egui_wgpu::Renderer`].
    #[must_use]
    pub const fn renderer(&self) -> &egui_wgpu::Renderer {
        &self.renderer
    }

    /// Mutable access to the underlying [`egui_wgpu::Renderer`] (for custom user texture registration).
    pub fn renderer_mut(&mut self) -> &mut egui_wgpu::Renderer {
        &mut self.renderer
    }
}
