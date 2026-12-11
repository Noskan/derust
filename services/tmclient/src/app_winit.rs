//! `winit 0.30` desktop window [`ApplicationHandler`] and keyboard/mouse event router for [`TmClientEngine`].

#![forbid(unsafe_code)]

use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow},
    window::{CursorIcon, Fullscreen, Window, WindowAttributes, WindowId},
};

use crate::{
    ClientAppError,
    app::TmClientEngine,
    clock_input::{InputBridge, MouseButtonId},
    gpu::GpuError,
    map_winit_key_event_to_vk,
};

/// Active foreground target frame interval (`~60 Hz`, `16_667 us`).
pub const ACTIVE_FRAME_INTERVAL: Duration = Duration::from_micros(16_667);
/// Background/minimized/occluded tick interval (`~15 Hz`, `66 ms`) keeping network/audio alive without spinning CPU.
pub const IDLE_FRAME_INTERVAL: Duration = Duration::from_millis(66);

/// Selects the frame pacing interval for `ControlFlow::WaitUntil` based on window visibility.
#[must_use]
#[inline]
pub const fn frame_pacing_interval(minimized: bool, occluded: bool) -> Duration {
    if minimized || occluded {
        IDLE_FRAME_INTERVAL
    } else {
        ACTIVE_FRAME_INTERVAL
    }
}

/// `winit 0.30` [`ApplicationHandler`] driving [`TmClientEngine`] inside an interactive desktop window.
pub struct WinitClientApp {
    engine: TmClientEngine,
    window: Option<Arc<Window>>,
    init_error: Option<ClientAppError>,
    occluded: bool,
    next_frame_at: Option<Instant>,
}

impl WinitClientApp {
    /// Wraps an initialized [`TmClientEngine`] for execution on a `winit` [`EventLoop`](winit::event_loop::EventLoop).
    #[must_use]
    pub const fn new(engine: TmClientEngine) -> Self {
        Self {
            engine,
            window: None,
            init_error: None,
            occluded: false,
            next_frame_at: None,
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
                win.set_ime_allowed(true);
                let (psz, sf, arc) = (win.inner_size(), win.scale_factor(), Arc::new(win));
                self.engine.set_scale_factor(sf);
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
            WindowEvent::CloseRequested => {
                self.engine.persist_config_bin();
                event_loop.exit();
            }
            WindowEvent::Focused(focused) => self.engine.set_window_focused(focused),
            WindowEvent::Occluded(occ) => self.occluded = occ,
            WindowEvent::Resized(sz) => self.engine.resize_viewport(sz.width, sz.height),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                self.engine.set_scale_factor(scale_factor);
                if let Some(win) = &self.window {
                    let psz = win.inner_size();
                    self.engine.resize_viewport(psz.width, psz.height);
                }
            }
            WindowEvent::RedrawRequested => {
                let _ = self.engine.step_tick(None);
                if self.engine.quit_requested() {
                    event_loop.exit();
                    return;
                }
                let skip_gpu = self.engine.is_minimized() || self.occluded;
                if !skip_gpu && matches!(self.engine.render_window_frame(), Err(GpuError::SurfaceLost(_))) {
                    event_loop.exit();
                }
                if let Some(win) = &self.window {
                    let custom = self.engine.uses_custom_cursor_sprite();
                    win.set_cursor_visible(!custom);
                    if !custom {
                        let icon = match self.engine.active_cursor_kind() {
                            crate::widgets::WydCursorKind::Hand => CursorIcon::Default,
                            crate::widgets::WydCursorKind::AttackSword => CursorIcon::Crosshair,
                            crate::widgets::WydCursorKind::Pickup => CursorIcon::Grab,
                            crate::widgets::WydCursorKind::NpcTalk => CursorIcon::Pointer,
                        };
                        win.set_cursor(icon);
                    }
                }
            }
            other => {
                // `D1-20`: `Alt+Enter` toggles borderless fullscreen <-> windowed mode and updates `Config.bin`.
                if let WindowEvent::KeyboardInput { event: ref kev, .. } = other
                    && kev.state == ElementState::Pressed
                    && !kev.repeat
                    && self.engine.input.key_tracker().alt
                    && map_winit_key_event_to_vk(&kev.logical_key, kev.physical_key) == Some(0x0D)
                    && let Some(win) = &self.window
                {
                    let go_fs = win.fullscreen().is_none();
                    win.set_fullscreen(go_fs.then_some(Fullscreen::Borderless(None)));
                    self.engine.set_fullscreen_config(go_fs);
                    return;
                }
                let sf = self.engine.scale_factor();
                route_window_input(&mut self.engine.input, other, sf);
            }
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        let interval = frame_pacing_interval(self.engine.is_minimized(), self.occluded);
        let due = self.next_frame_at.get_or_insert(now);
        if now >= *due {
            *due = now + interval;
            if let Some(win) = &self.window {
                if self.engine.is_minimized() || self.occluded {
                    // Keep network keepalives/audio advancing at ~15 Hz without touching a 0x0 or occluded swapchain.
                    let _ = self.engine.step_tick(None);
                    if self.engine.quit_requested() {
                        event_loop.exit();
                        return;
                    }
                } else {
                    win.request_redraw();
                }
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(*due));
    }
}

fn route_window_input(input: &mut InputBridge, event: WindowEvent, scale_factor: f64) {
    let sf = if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    };
    match event {
        WindowEvent::Focused(false) => input.reset_all(),
        WindowEvent::Focused(true) => {}
        WindowEvent::ModifiersChanged(m) => {
            input.set_modifiers(m.state().alt_key(), m.state().control_key(), m.state().shift_key());
        }
        WindowEvent::CursorMoved { position, .. } => {
            let lp = position.to_logical::<f64>(sf);
            input.on_cursor_moved(lp.x.round() as i32, lp.y.round() as i32);
        }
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
                MouseScrollDelta::PixelDelta(p) => p.to_logical::<f64>(sf).y.round() as i32,
            };
            input.on_mouse_wheel(dy);
        }
        WindowEvent::Ime(Ime::Commit(text)) => {
            let _ = input.push_text_str(&text);
        }
        WindowEvent::KeyboardInput { event: kev, .. } => {
            let down = kev.state == ElementState::Pressed;
            if let Some(vk) = map_winit_key_event_to_vk(&kev.logical_key, kev.physical_key) {
                let _ = if !down {
                    input.on_key_up(vk)
                } else if kev.repeat {
                    input.on_key_repeat(vk)
                } else {
                    input.on_key_down(vk)
                };
            }
            if down
                && !input.key_tracker().ctrl
                && !input.key_tracker().alt
                && let Some(txt) = &kev.text
            {
                let _ = input.push_text_str(txt);
            }
        }
        _ => {}
    }
}
