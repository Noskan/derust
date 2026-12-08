//! Unified `TmClientEngine` runtime and `winit 0.30` `ApplicationHandler` / `--headless` driver.

#![forbid(unsafe_code)]

use std::{io, net::ToSocketAddrs, sync::Arc};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Window, WindowAttributes, WindowId};

pub use crate::{ClientAppError, ClientLaunchOptions, HeadlessRunReport};
use crate::{
    audio::{AudioConfig, AudioEngine},
    bootstrap::ClientBootstrapData,
    bridge_2d::{BatchRenderCtx, SceneBridge2D},
    clock_input::{ClientClock, InputBridge, MouseButtonId},
    gpu::{GpuContext, GpuError, GpuTextureCache, Pipeline2D},
    map_winit_key_to_vk,
    net_pump::NetPump,
    ui_render::{Cp1252FontAtlas, DrawBatcher2D},
    vfs::AssetVfs,
};

/// Stereo `f32` audio samples mixed per 60 Hz frame tick (`735` stereo frames = `1,470` `f32` samples).
pub const AUDIO_SAMPLES_PER_TICK: usize = (44_100 / 60) * 2;

/// Unified pure-Rust WYD client engine integrating VFS, tables, network, audio, scenes, and 2D GPU batching.
pub struct TmClientEngine {
    pub vfs: AssetVfs,
    pub bootstrap: ClientBootstrapData,
    pub clock: ClientClock,
    pub input: InputBridge,
    pub audio: AudioEngine,
    pub font_atlas: Cp1252FontAtlas,
    pub tex_cache: GpuTextureCache,
    pub batcher: DrawBatcher2D,
    pub scene_bridge: SceneBridge2D,
    pub net_pump: Option<NetPump>,
    gpu: Option<(GpuContext, Pipeline2D)>,
    audio_scratch: Vec<f32>,
    tick_count: u64,
}

impl TmClientEngine {
    /// Boots the unified client engine from `opts` (initializing headless `wgpu` if `opts.headless`).
    pub fn boot(opts: &ClientLaunchOptions) -> Result<Self, ClientAppError> {
        let vfs = AssetVfs::from_dirs(&opts.base_dir, opts.overlay_dir.as_deref())?;
        let bootstrap = ClientBootstrapData::load(&vfs);
        let mut input = InputBridge::new();
        input.set_mouse_capture_flags(bootstrap.config.camera_rot != 0, false);

        let ((sfx_cb, bgm_cb), c) = (bootstrap.audio_volumes_centibels(), &bootstrap.config);
        let cfg = AudioConfig::from_centibels(c.sound_level >= 0, c.music_level >= 0, sfx_cb, bgm_cb);
        let (mut audio, font_atlas) = (AudioEngine::new(cfg), Cp1252FontAtlas::new_bitmap_fallback());
        let gpu = opts
            .headless
            .then(GpuContext::new_headless_if_available)
            .flatten()
            .map(|ctx| {
                let pipe = Pipeline2D::for_context(&ctx);
                (ctx, pipe)
            });
        let mut tex_cache = GpuTextureCache::new(gpu.as_ref().is_some_and(|(g, _)| g.supports_bc_compression), 20);
        let _ = font_atlas.upload_to_cache(&mut tex_cache, gpu.as_ref().map(|(g, p)| (g.device(), g.queue(), p)));
        let scene_bridge = SceneBridge2D::boot(&vfs, &bootstrap, &mut audio, &mut tex_cache);
        let net_pump = opts.connect_addr.as_deref().map(NetPump::connect).transpose()?;

        Ok(Self {
            vfs,
            bootstrap,
            clock: ClientClock::new(),
            input,
            audio,
            font_atlas,
            tex_cache,
            batcher: DrawBatcher2D::new(),
            scene_bridge,
            net_pump,
            gpu,
            audio_scratch: vec![0.0_f32; AUDIO_SAMPLES_PER_TICK],
            tick_count: 0,
        })
    }

    /// Connects (or reconnects) the non-blocking [`NetPump`] to `addr`.
    pub fn connect_tcp<A: ToSocketAddrs>(&mut self, addr: A) -> io::Result<()> {
        self.net_pump = Some(NetPump::connect(addr)?);
        Ok(())
    }

    /// Attaches a windowed `wgpu` swapchain surface for [`winit::window::Window`].
    pub fn attach_window_gpu(&mut self, window: Arc<Window>, width: u32, height: u32) -> Result<(), GpuError> {
        let ctx = GpuContext::new_with_window(window, width, height)?;
        let pipe = Pipeline2D::for_context(&ctx);
        let _ = self
            .font_atlas
            .upload_to_cache(&mut self.tex_cache, Some((ctx.device(), ctx.queue(), &pipe)));
        self.gpu = Some((ctx, pipe));
        Ok(())
    }

    /// Resizes the active GPU swapchain or offscreen target.
    pub fn resize_viewport(&mut self, width: u32, height: u32) {
        if let Some((ctx, _)) = &mut self.gpu {
            ctx.resize(width, height);
        }
    }

    /// Returns `true` when backed by an initialized `wgpu` device.
    #[must_use]
    pub const fn has_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    /// Latest mixed stereo `f32` audio frame slice (`AUDIO_SAMPLES_PER_TICK` samples).
    #[must_use]
    pub fn last_audio_samples(&self) -> &[f32] {
        &self.audio_scratch
    }

    /// Total frame ticks executed so far.
    #[must_use]
    pub const fn tick_count(&self) -> u64 {
        self.tick_count
    }

    /// Advances one deterministic client tick (`input -> scene/net -> 2D batcher -> audio -> offscreen GPU`).
    pub fn step_tick(&mut self, explicit_now_ms: Option<u32>) -> io::Result<usize> {
        let now_ms = explicit_now_ms.unwrap_or_else(|| self.clock.now_ms());
        let snap = self.input.take_frame_snapshot();
        self.scene_bridge
            .step_frame(&snap, now_ms, &mut self.clock, self.net_pump.as_mut(), &mut self.audio)?;
        let gpu = self.gpu.as_ref().map(|(c, p)| (c.device(), c.queue(), p));
        let mut rc = BatchRenderCtx {
            font: &self.font_atlas,
            cache: &mut self.tex_cache,
            vfs: Some(&self.vfs),
            gpu,
            now_ms,
        };
        let prims = self.scene_bridge.emit_and_batch(&mut self.batcher, &mut rc);
        self.audio.mix_stereo_interleaved(&mut self.audio_scratch);
        let _ = self.tex_cache.evict_expired_soa(now_ms);
        if let Some((ctx, pipe)) = &mut self.gpu
            && ctx.is_headless()
            && let Some(view) = ctx.offscreen_color_view()
        {
            submit_2d_pass(ctx, pipe, &mut self.tex_cache, &mut self.batcher, view);
        }
        self.tick_count += 1;
        Ok(prims)
    }

    /// Renders the latest finalized 2D batches onto the active `winit` swapchain surface.
    pub fn render_window_frame(&mut self) -> Result<bool, GpuError> {
        let Some((ctx, pipe)) = &mut self.gpu else {
            return Ok(false);
        };
        let Some(frame) = ctx.acquire_surface_frame()? else {
            return Ok(false);
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        submit_2d_pass(ctx, pipe, &mut self.tex_cache, &mut self.batcher, &view);
        ctx.queue().present(frame);
        Ok(true)
    }

    /// Executes `ticks` deterministic 16 ms frame ticks and returns a [`HeadlessRunReport`].
    pub fn run_headless_ticks(&mut self, ticks: u32) -> io::Result<HeadlessRunReport> {
        let (total, base_ms, mut last_prims) = (ticks.max(1), self.clock.now_ms(), 0_usize);
        for step in 0..total {
            last_prims = self.step_tick(Some(base_ms.wrapping_add(step.saturating_mul(16))))?;
        }
        let (verts, cmds) = self.batcher.finalize_batches();
        Ok(HeadlessRunReport {
            ticks_executed: total,
            indexed_files: self.vfs.file_count(),
            final_phase: self.scene_bridge.phase(),
            last_draw_primitives: last_prims,
            last_batched_vertices: verts.len(),
            last_draw_commands: cmds.len(),
            offscreen_gpu_rendered: self.gpu.as_ref().is_some_and(|(c, _)| c.is_headless()),
            bgm_playing: self.audio.bgm().is_playing(),
        })
    }
}

/// `winit 0.30` [`ApplicationHandler`] driving [`TmClientEngine`] inside an interactive desktop window.
pub struct WinitClientApp {
    engine: TmClientEngine,
    window: Option<Arc<Window>>,
    init_error: Option<ClientAppError>,
}

impl WinitClientApp {
    /// Wraps an initialized [`TmClientEngine`] for execution on a `winit` [`EventLoop`](winit::event_loop::EventLoop).
    #[must_use]
    pub const fn new(engine: TmClientEngine) -> Self {
        Self {
            engine,
            window: None,
            init_error: None,
        }
    }

    /// Consumes the handler and surfaces any fatal surface/window initialization error.
    pub fn into_result(mut self) -> Result<TmClientEngine, ClientAppError> {
        self.init_error.take().map_or(Ok(self.engine), Err)
    }
}

impl ApplicationHandler for WinitClientApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let cfg = &self.engine.bootstrap.config;
        let sz = LogicalSize::new(f64::from(cfg.screen_width), f64::from(cfg.screen_height));
        let mut attrs = WindowAttributes::default()
            .with_title("WYD DeRust Client")
            .with_inner_size(sz);
        if !self.engine.bootstrap.is_windowed() {
            attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(None)));
        }
        match event_loop.create_window(attrs) {
            Ok(win) => {
                let (psz, arc) = (win.inner_size(), Arc::new(win));
                match self.engine.attach_window_gpu(Arc::clone(&arc), psz.width, psz.height) {
                    Ok(()) => self.window = Some(arc),
                    Err(e) => (self.init_error = Some(ClientAppError::Gpu(e)), event_loop.exit()).1,
                }
            }
            Err(e) => {
                (
                    self.init_error = Some(ClientAppError::Window(e.to_string())),
                    event_loop.exit(),
                )
                    .1
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        if self.window.as_ref().is_none_or(|w| w.id() != window_id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(sz) => self.engine.resize_viewport(sz.width, sz.height),
            WindowEvent::RedrawRequested => {
                let _ = self.engine.step_tick(None);
                if matches!(self.engine.render_window_frame(), Err(GpuError::SurfaceLost(_))) {
                    event_loop.exit();
                }
            }
            other => route_window_input(&mut self.engine.input, other),
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(win) = &self.window {
            win.request_redraw();
        }
    }
}

fn route_window_input(input: &mut InputBridge, event: WindowEvent) {
    match event {
        WindowEvent::Focused(false) => input.reset_all(),
        WindowEvent::ModifiersChanged(m) => {
            input.set_modifiers(m.state().alt_key(), m.state().control_key(), m.state().shift_key());
        }
        WindowEvent::CursorMoved { position, .. } => input.on_cursor_moved(position.x as i32, position.y as i32),
        WindowEvent::MouseInput { state, button, .. } => {
            let b = match button {
                MouseButton::Left => Some(MouseButtonId::Left),
                MouseButton::Right => Some(MouseButtonId::Right),
                MouseButton::Middle => Some(MouseButtonId::Middle),
                _ => None,
            };
            if let Some(btn) = b {
                input.on_mouse_button(btn, state == ElementState::Pressed);
            }
        }
        WindowEvent::MouseWheel { delta, .. } => {
            let dy = match delta {
                MouseScrollDelta::LineDelta(_, y) => (y * 120.0) as i32,
                MouseScrollDelta::PixelDelta(p) => p.y as i32,
            };
            input.on_mouse_wheel(dy);
        }
        WindowEvent::KeyboardInput { event: kev, .. } => {
            let down = kev.state == ElementState::Pressed;
            if let Some(vk) = map_winit_key_to_vk(&kev.logical_key) {
                let _ = if down {
                    input.on_key_down(vk)
                } else {
                    input.on_key_up(vk)
                };
            }
            if down && let Some(txt) = &kev.text {
                txt.chars().for_each(|ch| _ = input.push_char(ch));
            }
        }
        _ => {}
    }
}

fn submit_2d_pass(
    ctx: &GpuContext,
    pipe: &mut Pipeline2D,
    cache: &mut GpuTextureCache,
    batcher: &mut DrawBatcher2D,
    view: &wgpu::TextureView,
) {
    let (w, h) = ctx.dimensions();
    let mut enc = ctx
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let c_att = wgpu::RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: wgpu::Operations {
            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            store: wgpu::StoreOp::Store,
        },
    };
    let d_att = wgpu::RenderPassDepthStencilAttachment {
        view: ctx.depth_view(),
        depth_ops: Some(wgpu::Operations {
            load: wgpu::LoadOp::Clear(1.0),
            store: wgpu::StoreOp::Discard,
        }),
        stencil_ops: None,
    };
    {
        let desc = wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(c_att)],
            depth_stencil_attachment: Some(d_att),
            ..Default::default()
        };
        let mut rpass = enc.begin_render_pass(&desc);
        batcher.render_in_pass(ctx.device(), ctx.queue(), pipe, cache, [w as f32, h as f32], &mut rpass);
    }
    ctx.queue().submit(core::iter::once(enc.finish()));
}
