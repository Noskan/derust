//! 2D screen-space `wgpu` pipeline (`ui_2d.wgsl`), samplers, vertex buffer,
//! and octagonal `RenderRectProgress2` cooldown fan geometry builder.

use crate::gpu::{
    BlendMode2D, MODE_SOLID, ScreenUniform2D, UiVertex2D, argb_to_rgba_f32, context::GpuContext, create_2d_target,
    write_texture_mip,
};

/// Embedded WGSL source for the unified 2D UI / sprite / dual-mask / glyph shader.
pub const UI_2D_WGSL: &str = include_str!("ui_2d.wgsl");

/// Builds `TriangleList` vertices replicating `RenderDevice::RenderRectProgress2`
/// (`RenderDevice_Rect.cpp:686-897`): a clockwise 8-octant cooldown fan starting at
/// 12 o'clock (`(x + width * 0.5, y)`) for `progress` in `0.0..=1.0`.
pub fn build_progress_fan_vertices(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    progress: f32,
    argb_color: u32,
) -> Vec<UiVertex2D> {
    if progress.is_nan() || progress <= 0.0 || width <= 0.0 || height <= 0.0 {
        return Vec::new();
    }
    let clamped = progress.clamp(0.0, 1.0);
    let ((hw, hh), (cx, cy)) = ((width * 0.5, height * 0.5), (x + width * 0.5, y + height * 0.5));
    let color_rgba = argb_to_rgba_f32(argb_color);
    #[rustfmt::skip]
    let anchors: [[f32; 2]; 9] = [
        [cx, cy - hh], [cx + hw, cy - hh], [cx + hw, cy], [cx + hw, cy + hh], [cx, cy + hh],
        [cx - hw, cy + hh], [cx - hw, cy], [cx - hw, cy - hh], [cx, cy - hh],
    ];
    let sector = (((clamped * 8.0).ceil() as usize).saturating_sub(1)).min(7);
    let t = ((clamped - (sector as f32) * 0.125) / 0.125).clamp(0.0, 1.0);
    let mk = |pos: [f32; 2]| UiVertex2D {
        pos,
        uv1: [0.0; 2],
        uv2: [0.0; 2],
        color_rgba,
        mode: MODE_SOLID,
    };

    let mut out = Vec::with_capacity((sector + 1) * 3);
    for (idx, pair) in anchors.windows(2).enumerate().take(sector + 1) {
        let p0 = pair[0];
        let p1 = if idx < sector {
            pair[1]
        } else {
            [p0[0] + (pair[1][0] - p0[0]) * t, p0[1] + (pair[1][1] - p0[1]) * t]
        };
        out.extend_from_slice(&[mk([cx, cy]), mk(p0), mk(p1)]);
    }
    out
}

/// Compiled `ui_2d.wgsl` render pipelines (`Alpha` + `Additive`), samplers, uniform buffer,
/// and `1x1` white fallback bind group.
pub struct Pipeline2D {
    alpha_pipeline: wgpu::RenderPipeline,
    additive_pipeline: wgpu::RenderPipeline,
    texture_bgl: wgpu::BindGroupLayout,
    screen_uniform_buf: wgpu::Buffer,
    screen_bind_group: wgpu::BindGroup,
    linear_sampler: wgpu::Sampler,
    nearest_sampler: wgpu::Sampler,
    white_tex_view: wgpu::TextureView,
    white_bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    vertex_capacity: usize,
}

impl Pipeline2D {
    /// Compiles `ui_2d.wgsl` against `ctx`'s color and `Depth24Plus` formats.
    pub fn for_context(ctx: &GpuContext) -> Self {
        Self::new(ctx.device(), ctx.queue(), ctx.color_format(), Some(ctx.depth_format()))
    }

    /// Compiles `ui_2d.wgsl` for the specified `color_format` and optional `depth_format`.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        color_format: wgpu::TextureFormat,
        depth_format: Option<wgpu::TextureFormat>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("ui_2d_shader"),
            source: wgpu::ShaderSource::Wgsl(UI_2D_WGSL.into()),
        });
        let uniform_size = core::mem::size_of::<ScreenUniform2D>() as u64;
        let screen_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("ui_2d_screen_bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: core::num::NonZeroU64::new(uniform_size),
                },
                count: None,
            }],
        });
        let texture_bgl = create_texture_bgl(device);
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui_2d_pipeline_layout"),
            bind_group_layouts: &[Some(&screen_bgl), Some(&texture_bgl)],
            immediate_size: 0,
        });

        let (alpha_b, add_b) = (
            blend_state(wgpu::BlendFactor::OneMinusSrcAlpha),
            blend_state(wgpu::BlendFactor::One),
        );
        let alpha_pipeline = build_pipeline(device, &layout, &shader, color_format, depth_format, alpha_b, "alpha");
        let additive_pipeline = build_pipeline(device, &layout, &shader, color_format, depth_format, add_b, "additive");

        let screen_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ui_2d_screen_uniform"),
            size: uniform_size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let screen_entry = wgpu::BindGroupEntry {
            binding: 0,
            resource: screen_uniform_buf.as_entire_binding(),
        };
        let screen_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui_2d_screen_bg"),
            layout: &screen_bgl,
            entries: &[screen_entry],
        });

        let linear_sampler = create_clamped_sampler(device, wgpu::FilterMode::Linear, "ui_2d_lin");
        let nearest_sampler = create_clamped_sampler(device, wgpu::FilterMode::Nearest, "ui_2d_near");
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let (white_tex, white_tex_view) =
            create_2d_target(device, "ui_2d_white_1x1", 1, 1, wgpu::TextureFormat::Rgba8Unorm, usage);
        write_texture_mip(queue, &white_tex, 0, (1, 1), (4, 1), &[255, 255, 255, 255]);
        let white_pair = (&white_tex_view, &nearest_sampler);
        let white_bind_group = make_tex_bg(device, &texture_bgl, white_pair, white_pair);
        let (vertex_capacity, vertex_buffer) = (1024_usize, create_vertex_buffer(device, 1024));

        Self {
            alpha_pipeline,
            additive_pipeline,
            texture_bgl,
            screen_uniform_buf,
            screen_bind_group,
            linear_sampler,
            nearest_sampler,
            white_tex_view,
            white_bind_group,
            vertex_buffer,
            vertex_capacity,
        }
    }

    /// Updates the screen viewport size uniform (`[width, height]` in physical pixels).
    pub fn update_viewport(&self, queue: &wgpu::Queue, width: f32, height: f32) {
        let vp = [width.max(1.0), height.max(1.0)];
        let data = ScreenUniform2D {
            viewport_size: vp,
            _pad: [0.0; 2],
        };
        queue.write_buffer(&self.screen_uniform_buf, 0, bytemuck::bytes_of(&data));
    }

    /// Uploads `vertices` into the dynamic GPU vertex buffer, growing capacity if needed.
    pub fn upload_vertices(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, vertices: &[UiVertex2D]) {
        if vertices.is_empty() {
            return;
        }
        if vertices.len() > self.vertex_capacity {
            self.vertex_capacity = vertices.len().next_power_of_two().max(1024);
            self.vertex_buffer = create_vertex_buffer(device, self.vertex_capacity);
        }
        queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(vertices));
    }

    /// Creates a `@group(1)` bind group pairing `primary_view` and optional `secondary_view`.
    pub fn create_texture_bind_group(
        &self,
        device: &wgpu::Device,
        p_view: &wgpu::TextureView,
        nearest: bool,
        s_view: Option<&wgpu::TextureView>,
    ) -> wgpu::BindGroup {
        let p_samp = if nearest {
            &self.nearest_sampler
        } else {
            &self.linear_sampler
        };
        let s_pair = (s_view.unwrap_or(&self.white_tex_view), &self.linear_sampler);
        make_tex_bg(device, &self.texture_bgl, (p_view, p_samp), s_pair)
    }

    /// Returns the compiled [`wgpu::RenderPipeline`] matching `blend_mode`.
    #[inline]
    pub fn pipeline_for(&self, blend_mode: BlendMode2D) -> &wgpu::RenderPipeline {
        match blend_mode {
            BlendMode2D::Alpha => &self.alpha_pipeline,
            BlendMode2D::Additive => &self.additive_pipeline,
        }
    }

    /// `@group(0)` screen-dimension uniform bind group.
    #[inline]
    pub fn screen_bind_group(&self) -> &wgpu::BindGroup {
        &self.screen_bind_group
    }

    /// Fallback `1x1` opaque white `@group(1)` bind group for untextured solid draws.
    #[inline]
    pub fn white_bind_group(&self) -> &wgpu::BindGroup {
        &self.white_bind_group
    }

    /// Dynamic GPU vertex buffer holding the latest [`Self::upload_vertices`] slice.
    #[inline]
    pub fn vertex_buffer(&self) -> &wgpu::Buffer {
        &self.vertex_buffer
    }
}

fn blend_state(dst_factor: wgpu::BlendFactor) -> wgpu::BlendState {
    let comp = |src_factor| wgpu::BlendComponent {
        src_factor,
        dst_factor,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState {
        color: comp(wgpu::BlendFactor::SrcAlpha),
        alpha: comp(wgpu::BlendFactor::One),
    }
}

fn create_texture_bgl(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let tex_ty = wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let samp_ty = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
    let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("ui_2d_tex_bgl"),
        entries: &[entry(0, tex_ty), entry(1, samp_ty), entry(2, tex_ty), entry(3, samp_ty)],
    })
}

fn build_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    depth_format: Option<wgpu::TextureFormat>,
    blend: wgpu::BlendState,
    label: &str,
) -> wgpu::RenderPipeline {
    let depth_stencil = depth_format.map(|df| wgpu::DepthStencilState {
        format: df,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        stencil: wgpu::StencilState::default(),
        bias: wgpu::DepthBiasState::default(),
    });
    let comp = wgpu::PipelineCompilationOptions::default();
    let target = wgpu::ColorTargetState {
        format,
        blend: Some(blend),
        write_mask: wgpu::ColorWrites::ALL,
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: comp.clone(),
            buffers: &[Some(UiVertex2D::buffer_layout())],
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: comp,
            targets: &[Some(target)],
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..Default::default()
        },
        depth_stencil,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    })
}

fn create_clamped_sampler(device: &wgpu::Device, filter: wgpu::FilterMode, label: &str) -> wgpu::Sampler {
    let clamp = wgpu::AddressMode::ClampToEdge;
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some(label),
        address_mode_u: clamp,
        address_mode_v: clamp,
        address_mode_w: clamp,
        mag_filter: filter,
        min_filter: filter,
        ..Default::default()
    })
}

fn make_tex_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    (p_view, p_samp): (&wgpu::TextureView, &wgpu::Sampler),
    (s_view, s_samp): (&wgpu::TextureView, &wgpu::Sampler),
) -> wgpu::BindGroup {
    use wgpu::BindingResource as R;
    let bge = |binding, resource| wgpu::BindGroupEntry { binding, resource };
    let entries = [
        bge(0, R::TextureView(p_view)),
        bge(1, R::Sampler(p_samp)),
        bge(2, R::TextureView(s_view)),
        bge(3, R::Sampler(s_samp)),
    ];
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("ui_2d_tex_bg"),
        layout,
        entries: &entries,
    })
}

fn create_vertex_buffer(device: &wgpu::Device, capacity_vertices: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("ui_2d_vertex_buffer"),
        size: (capacity_vertices.max(1) * core::mem::size_of::<UiVertex2D>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}
