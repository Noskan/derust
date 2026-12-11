//! Unified `TmClientEngine` runtime and `--headless` / windowed frame driver.

#![forbid(unsafe_code)]

use std::{fs, io, net::ToSocketAddrs, path::Path, sync::Arc, time::Instant};
use winit::window::Window;

pub use crate::{ClientAppError, ClientLaunchOptions, HeadlessRunReport, app_winit::WinitClientApp};
use crate::{
    audio::{AudioConfig, AudioEngine, DesktopAudioOutput},
    bootstrap::ClientBootstrapData,
    bridge_2d::{ActiveSceneState, BatchRenderCtx, SceneBridge2D, SceneStepEnv},
    clock_input::{ClientClock, InputBridge},
    gpu::{
        DEFAULT_HEADLESS_SIZE, DecodedRgbaImage, GpuContext, GpuError, GpuTextureCache, Pipeline2D, encode_rgba8_to_png,
    },
    net_pump::NetPump,
    scenes::field_3d_gpu::{FrameRenderStats3D, WorldRenderer3D},
    ui_render::{Cp1252FontAtlas, DrawBatcher2D},
    vfs::AssetVfs,
};

/// Stereo `f32` audio samples mixed per 60 Hz frame tick (`735` stereo frames = `1,470` `f32` samples).
pub const AUDIO_SAMPLES_PER_TICK: usize = (44_100 / 60) * 2;

/// Unified pure-Rust WYD client engine integrating VFS, tables, network, audio, 2D/3D scenes, and `wgpu`.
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
    connect_addr: Option<String>,
    persist_dir: std::path::PathBuf,
    gpu: Option<(GpuContext, Pipeline2D, WorldRenderer3D)>,
    desktop_audio: Option<DesktopAudioOutput>,
    audio_scratch: Vec<f32>,
    last_audio_instant: Option<Instant>,
    audio_rem_numer: u64,
    last_step_ms: u32,
    tick_count: u64,
    scale_factor: f64,
    minimized: bool,
    window_focused: bool,
    saved_focus_audio: Option<(bool, bool)>,
}

impl TmClientEngine {
    /// Boots the unified client engine from `opts` (initializing headless `wgpu` if `opts.headless`).
    pub fn boot(opts: &ClientLaunchOptions) -> Result<Self, ClientAppError> {
        let mut vfs = AssetVfs::from_dirs(&opts.base_dir, opts.overlay_dir.as_deref())?;
        if std::env::var_os("DERUST_AUDIT").is_some() {
            vfs.enable_miss_tracking();
        }
        let bootstrap = ClientBootstrapData::load(&vfs);
        let mut input = InputBridge::new();
        input.set_mouse_capture_flags(bootstrap.config.camera_rot != 0, false);

        let ((sfx_cb, bgm_cb), c) = (bootstrap.audio_volumes_centibels(), &bootstrap.config);
        // `D1-13` (`NewApp.cpp:240-248`): `Config.bin` level `0` means muted (`> 0`, NOT `>= 0`!).
        let cfg = AudioConfig::from_centibels(c.sound_level > 0, c.music_level > 0, sfx_cb, bgm_cb);
        let (mut audio, font_atlas) = (AudioEngine::new(cfg), Cp1252FontAtlas::load_best_available(&vfs, 13.0));
        let desktop_audio = (!opts.headless)
            .then(DesktopAudioOutput::try_new)
            .flatten()
            .map(|(out, sink)| {
                audio.bgm_mut().set_sink(Box::new(sink));
                out
            });
        let gpu = opts
            .headless
            .then(GpuContext::new_headless_if_available)
            .flatten()
            .map(|ctx| {
                let (pipe, mut w3d) = (Pipeline2D::for_context(&ctx), WorldRenderer3D::for_context(&ctx));
                w3d.set_font_atlas(font_atlas.clone());
                (ctx, pipe, w3d)
            });
        let mut tex_cache = GpuTextureCache::new(gpu.as_ref().is_some_and(|(g, ..)| g.supports_bc_compression), 64);
        let _ = font_atlas.upload_to_cache(&mut tex_cache, gpu.as_ref().map(|(g, p, _)| (g.device(), g.queue(), p)));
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
            connect_addr: opts.connect_addr.clone(),
            persist_dir: opts.overlay_dir.clone().unwrap_or_else(|| opts.base_dir.clone()),
            gpu,
            desktop_audio,
            audio_scratch: vec![0.0_f32; AUDIO_SAMPLES_PER_TICK],
            last_audio_instant: None,
            audio_rem_numer: 0,
            last_step_ms: 0,
            tick_count: 0,
            scale_factor: 1.0,
            minimized: false,
            window_focused: true,
            saved_focus_audio: None,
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
        let (pipe, mut w3d) = (Pipeline2D::for_context(&ctx), WorldRenderer3D::for_context(&ctx));
        w3d.set_scale_factor(self.scale_factor as f32);
        w3d.set_font_atlas(self.font_atlas.clone());
        let _ = self
            .font_atlas
            .upload_to_cache(&mut self.tex_cache, Some((ctx.device(), ctx.queue(), &pipe)));
        self.scene_bridge.set_custom_cursor_enabled(true);
        self.gpu = Some((ctx, pipe, w3d));
        self.minimized = width == 0 || height == 0;
        Ok(())
    }

    /// Returns the active WYD cursor style (`Hand`, `AttackSword`, `Pickup`, `NpcTalk`).
    #[must_use]
    pub fn active_cursor_kind(&self) -> crate::widgets::WydCursorKind {
        self.scene_bridge.active_cursor_kind()
    }

    /// Returns `true` when the custom WYD cursor sprite (`SetIndex: 0`) is rendered in-GPU.
    #[must_use]
    pub const fn uses_custom_cursor_sprite(&self) -> bool {
        self.scene_bridge.uses_custom_cursor_sprite()
    }

    /// Updates the display HiDPI scale factor (logical ↔ physical pixel ratio).
    pub fn set_scale_factor(&mut self, scale_factor: f64) {
        if scale_factor.is_finite() && scale_factor > 0.0 {
            self.scale_factor = scale_factor.clamp(0.5, 4.0);
            if let Some((_, _, w3d)) = &mut self.gpu {
                w3d.set_scale_factor(self.scale_factor as f32);
            }
            if let Some(field) = self.scene_bridge.field_scene_mut() {
                field.ui.qol.set_pixels_per_point(self.scale_factor as f32);
            }
        }
    }

    /// Active display HiDPI scale factor (`1.0` in headless mode or standard-DPI windows).
    #[must_use]
    pub const fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    /// Returns `true` when the desktop window is currently minimized (`0x0` physical size).
    #[must_use]
    pub const fn is_minimized(&self) -> bool {
        self.minimized
    }

    /// Handles OS window focus changes (`D1-13`): silences BGM/SFX while unfocused and restores on focus regain.
    pub fn set_window_focused(&mut self, focused: bool) {
        if self.window_focused == focused {
            return;
        }
        self.window_focused = focused;
        if !focused {
            self.input.reset_all();
            let cur = *self.audio.config();
            self.saved_focus_audio = Some((cur.sfx_enabled, cur.bgm_enabled));
            if cur.sfx_enabled || cur.bgm_enabled {
                let mut muted = cur;
                muted.sfx_enabled = false;
                muted.bgm_enabled = false;
                self.audio.set_config(muted);
            }
        } else if let Some((sfx_en, bgm_en)) = self.saved_focus_audio.take() {
            let mut restored = *self.audio.config();
            restored.sfx_enabled = sfx_en;
            restored.bgm_enabled = bgm_en;
            self.audio.set_config(restored);
            if bgm_en && let Some(field) = self.scene_bridge.field_scene_mut() {
                field.current_bgm_track = None;
            }
        }
    }

    /// Returns `true` when the desktop window currently holds OS focus.
    #[must_use]
    pub const fn is_window_focused(&self) -> bool {
        self.window_focused
    }

    /// Resizes the active GPU swapchain or offscreen target (skipping `0x0` minimized resizes).
    pub fn resize_viewport(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            self.minimized = true;
            return;
        }
        self.minimized = false;
        if let Some((ctx, ..)) = &mut self.gpu {
            ctx.resize(width, height);
        }
    }

    /// Active swapchain/offscreen `[width, height]` in raw physical pixels (`800x600` fallback without GPU).
    #[must_use]
    pub fn physical_viewport_dimensions(&self) -> [u32; 2] {
        let (w, h) = self
            .gpu
            .as_ref()
            .map_or(DEFAULT_HEADLESS_SIZE, |(c, ..)| c.dimensions());
        [w, h]
    }

    /// Active viewport `[width, height]` in logical pixels (`physical / scale_factor`).
    #[must_use]
    pub fn viewport_dimensions(&self) -> [u32; 2] {
        let [w, h] = self.physical_viewport_dimensions();
        let sf = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
            self.scale_factor
        } else {
            1.0
        };
        [
            ((f64::from(w)) / sf).round().max(1.0) as u32,
            ((f64::from(h)) / sf).round().max(1.0) as u32,
        ]
    }

    /// Returns `true` when backed by an initialized `wgpu` device.
    #[must_use]
    pub const fn has_gpu(&self) -> bool {
        self.gpu.is_some()
    }

    /// Telemetry from the most recent 3D/2D `wgpu` render pass, when GPU rendering is active.
    #[must_use]
    pub fn last_render_stats_3d(&self) -> Option<FrameRenderStats3D> {
        self.gpu.as_ref().map(|(_, _, w3d)| w3d.last_stats)
    }

    /// Latest mixed stereo `f32` audio frame slice.
    #[must_use]
    pub fn last_audio_samples(&self) -> &[f32] {
        &self.audio_scratch
    }

    /// Total frame ticks executed so far.
    #[must_use]
    pub const fn tick_count(&self) -> u64 {
        self.tick_count
    }

    /// Syncs current audio, camera-invert, and fullscreen settings into `bootstrap.config` and persists `Config.bin` (`D1-13`).
    pub fn persist_config_bin(&mut self) {
        let ac = *self.audio.config();
        self.bootstrap.config.sound_level = if ac.sfx_enabled {
            (ac.sfx_gain * 100.0).round().clamp(1.0, 100.0) as i32
        } else {
            0
        };
        self.bootstrap.config.music_level = if ac.bgm_enabled {
            (ac.bgm_gain * 100.0).round().clamp(1.0, 100.0) as i32
        } else {
            0
        };
        let _ = crate::bootstrap::save_app_config(&self.persist_dir, &self.bootstrap.config);
    }

    /// Updates the fullscreen flag inside `bootstrap.config` (e.g. on `Alt+Enter`) and persists `Config.bin` (`D1-20`).
    pub fn set_fullscreen_config(&mut self, fullscreen: bool) {
        self.bootstrap.config.fullscreen = i32::from(fullscreen);
        self.persist_config_bin();
    }

    /// Returns `true` when the active scene requested clean application shutdown.
    #[must_use]
    pub const fn quit_requested(&self) -> bool {
        self.scene_bridge.quit_requested()
    }

    /// Enables runtime VFS miss-path tracking for automated asset/UI audits.
    pub fn enable_audit_diagnostics(&mut self) {
        self.vfs.enable_miss_tracking();
    }

    /// Reads back the latest headless `wgpu` offscreen `Rgba8Unorm` framebuffer, if active.
    pub fn capture_offscreen_rgba8(&self) -> Result<Option<DecodedRgbaImage>, GpuError> {
        let Some((ctx, ..)) = &self.gpu else {
            return Ok(None);
        };
        ctx.readback_offscreen_rgba8()
    }

    /// Writes the latest headless `wgpu` offscreen framebuffer to `path` as a PNG image.
    pub fn save_offscreen_png(&self, path: &Path) -> Result<bool, ClientAppError> {
        let Some(img) = self.capture_offscreen_rgba8()? else {
            return Ok(false);
        };
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, encode_rgba8_to_png(img.width, img.height, &img.rgba8))?;
        Ok(true)
    }

    /// Injects an inbound server packet directly into the active 2D/3D scene (for offline tests & replay).
    pub fn inject_server_packet(&mut self, pkt: &[u8], now_ms: u32) {
        let vp_wh = self.viewport_dimensions();
        let gpu_2d = self.gpu.as_ref().map(|(c, p, _)| (c.device(), c.queue(), p));
        let mut env = SceneStepEnv {
            vfs: &self.vfs,
            boot: &self.bootstrap,
            clock: &mut self.clock,
            net: &mut self.net_pump,
            connect_addr: self.connect_addr.as_deref(),
            audio: &mut self.audio,
            tex_cache: &mut self.tex_cache,
            gpu_2d,
            viewport_wh: vp_wh,
        };
        self.scene_bridge.inject_inbound_packet(pkt, now_ms, &mut env);
    }

    /// Advances one deterministic client tick (`input -> scene/net -> batcher -> audio -> headless 3D/2D GPU`).
    pub fn step_tick(&mut self, explicit_now_ms: Option<u32>) -> io::Result<usize> {
        let prev_ms = self.last_step_ms;
        let now_ms = explicit_now_ms.unwrap_or_else(|| self.clock.now_ms());
        self.last_step_ms = now_ms;
        if let Some(field) = self.scene_bridge.field_scene_mut() {
            field.ui.qol.set_pixels_per_point(self.scale_factor as f32);
        }
        let (snap, vp_wh) = (self.input.take_frame_snapshot(), self.viewport_dimensions());
        let gpu_2d = self.gpu.as_ref().map(|(c, p, _)| (c.device(), c.queue(), p));
        let mut env = SceneStepEnv {
            vfs: &self.vfs,
            boot: &self.bootstrap,
            clock: &mut self.clock,
            net: &mut self.net_pump,
            connect_addr: self.connect_addr.as_deref(),
            audio: &mut self.audio,
            tex_cache: &mut self.tex_cache,
            gpu_2d,
            viewport_wh: vp_wh,
        };
        self.scene_bridge.step_frame(&snap, now_ms, &mut env)?;
        // `D5-11`: persist `QolLootFilter.cfg` to disk immediately when Tab 2 emits a save snapshot.
        if let Some(field) = self.scene_bridge.field_scene_mut()
            && let Some(cfg_text) = field.ui.last_saved_loot_cfg.take()
        {
            let _ = crate::bootstrap::save_qol_loot_cfg(&self.persist_dir, &cfg_text);
        }
        let mut rc = BatchRenderCtx {
            font: &self.font_atlas,
            cache: &mut self.tex_cache,
            vfs: Some(&self.vfs),
            gpu: gpu_2d,
            now_ms,
        };
        let prims = self.scene_bridge.emit_and_batch(&mut self.batcher, &mut rc, vp_wh);
        if self.scene_bridge.quit_requested() {
            self.persist_config_bin();
        }
        self.step_audio_mix(explicit_now_ms, prev_ms, now_ms);
        let _ = self.tex_cache.evict_expired_soa(now_ms);
        if let Some((ctx, pipe, w3d)) = &mut self.gpu
            && ctx.is_headless()
            && let Some(view) = ctx.offscreen_color_view()
        {
            render_scene_gpu(
                (ctx, pipe, w3d),
                &mut self.scene_bridge,
                &mut self.tex_cache,
                &mut self.batcher,
                &self.vfs,
                now_ms,
                view,
            );
        }
        self.tick_count += 1;
        Ok(prims)
    }

    fn step_audio_mix(&mut self, explicit_now_ms: Option<u32>, prev_ms: u32, now_ms: u32) {
        let rate = u64::from(self.audio.config().output_sample_rate.max(1_000));
        let stereo_frames = if explicit_now_ms.is_some() {
            if self.tick_count == 0 {
                AUDIO_SAMPLES_PER_TICK / 2
            } else {
                let dt_ms = u64::from(now_ms.wrapping_sub(prev_ms).clamp(1, 100));
                self.audio_rem_numer = self.audio_rem_numer.saturating_add(dt_ms.saturating_mul(rate));
                let frames = (self.audio_rem_numer / 1_000) as usize;
                self.audio_rem_numer %= 1_000;
                frames.max(1)
            }
        } else {
            let now_inst = Instant::now();
            let Some(prev_inst) = self.last_audio_instant.replace(now_inst) else {
                self.audio_scratch.resize(AUDIO_SAMPLES_PER_TICK, 0.0);
                self.audio.mix_stereo_interleaved(&mut self.audio_scratch);
                if let Some(out) = &self.desktop_audio {
                    let c = *self.audio.config();
                    out.mix_bgm_and_submit(&mut self.audio_scratch, c.bgm_enabled, c.bgm_gain);
                }
                return;
            };
            let dt_ns = (now_inst.saturating_duration_since(prev_inst).as_nanos() as u64).min(100_000_000);
            self.audio_rem_numer = self.audio_rem_numer.saturating_add(dt_ns.saturating_mul(rate));
            let frames = (self.audio_rem_numer / 1_000_000_000) as usize;
            if frames < 256 {
                return;
            }
            self.audio_rem_numer %= 1_000_000_000;
            frames
        };
        self.audio_scratch.resize(stereo_frames.saturating_mul(2), 0.0);
        self.audio.mix_stereo_interleaved(&mut self.audio_scratch);
        if let Some(out) = &self.desktop_audio {
            let c = *self.audio.config();
            out.mix_bgm_and_submit(&mut self.audio_scratch, c.bgm_enabled, c.bgm_gain);
        }
    }

    /// Renders the active 3D world or 2D/3D character-preview scene onto the `winit` swapchain surface.
    pub fn render_window_frame(&mut self) -> Result<bool, GpuError> {
        if self.minimized {
            return Ok(false);
        }
        let Some((ctx, pipe, w3d)) = &mut self.gpu else {
            return Ok(false);
        };
        w3d.set_scale_factor(self.scale_factor as f32);
        let Some(frame) = ctx.acquire_surface_frame()? else {
            return Ok(false);
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
        render_scene_gpu(
            (ctx, pipe, w3d),
            &mut self.scene_bridge,
            &mut self.tex_cache,
            &mut self.batcher,
            &self.vfs,
            self.last_step_ms,
            &view,
        );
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
            offscreen_gpu_rendered: self.gpu.as_ref().is_some_and(|(c, ..)| c.is_headless()),
            bgm_playing: self.audio.bgm().is_playing(),
        })
    }
}

fn render_scene_gpu(
    (ctx, pipe, w3d): (&GpuContext, &mut Pipeline2D, &mut WorldRenderer3D),
    bridge: &mut SceneBridge2D,
    tc: &mut GpuTextureCache,
    batcher: &mut DrawBatcher2D,
    vfs: &AssetVfs,
    now_ms: u32,
    view: &wgpu::TextureView,
) {
    let is_char = matches!(bridge.active_state(), ActiveSceneState::SelectChar(_));
    if let Some(field) = bridge.field_scene_mut() {
        let _ = w3d.render_field_frame(ctx, pipe, tc, batcher, field, vfs, now_ms, view);
    } else {
        let cam_mode = bridge.pregame_cam_mode(now_ms);
        let previews = is_char.then(|| bridge.char_previews_3d());
        let _ = w3d.render_pregame_frame(
            ctx,
            pipe,
            tc,
            batcher,
            vfs,
            bridge.ani_sound(),
            cam_mode,
            previews,
            now_ms,
            view,
        );
    }
}
