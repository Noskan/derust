//! Monotonic client timer (`ClientClock`) and keyboard/mouse input router (`InputBridge`).
//!
//! Replaces Win32 `TimerManager.cpp` with a monotonic [`Instant`] server-synchronized clock and
//! bridges logical key codes (`0..256`), printable CP1252 chars, cursor `(x, y)`, scroll wheel,
//! and mouse button transitions into [`KeyTrackerState`] + per-frame [`UiInputSnapshot`].

use std::time::Instant;

use tmclient_ui::key_tracker::{KEY_STATE_LEN, normalize_mouse_sample, resolve_ctrl_keydown_accel};
pub use tmclient_ui::key_tracker::{KeyStateTracker, MouseSampleInput, MouseSampleOutput};

/// Alias matching `KeyTrackerState` naming across UI/scene layers (`EventTranslator::m_bKey[256]`).
pub type KeyTrackerState = KeyStateTracker;

/// Legacy Win32 virtual key code for `Shift` (`VK_SHIFT`).
pub const VK_SHIFT: u32 = 0x10;
/// Legacy Win32 virtual key code for `Ctrl` (`VK_CONTROL`).
pub const VK_CONTROL: u32 = 0x11;
/// Legacy Win32 virtual key code for `Alt` (`VK_MENU`).
pub const VK_ALT: u32 = 0x12;

const CP1252_80_9F: [char; 32] = [
    '\u{20AC}', '\u{FFFD}', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}',
    '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{FFFD}', '\u{017D}', '\u{FFFD}', '\u{FFFD}', '\u{2018}',
    '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}',
    '\u{203A}', '\u{0153}', '\u{FFFD}', '\u{017E}', '\u{0178}',
];

/// Monotonic millisecond timer synchronized with the `TMSrv` 32-bit server clock (`TimerManager`).
#[derive(Clone, Copy, Debug)]
pub struct ClientClock {
    origin: Instant,
    sync_local_ms: u64,
    sync_server_ms: u32,
    delay_ms: u32,
}

impl Default for ClientClock {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientClock {
    /// Creates a new monotonic clock anchored at [`Instant::now`].
    #[must_use]
    pub fn new() -> Self {
        Self::with_origin(Instant::now())
    }

    /// Creates a monotonic clock anchored at an explicit `origin` [`Instant`].
    #[must_use]
    pub const fn with_origin(origin: Instant) -> Self {
        Self {
            origin,
            sync_local_ms: 0,
            sync_server_ms: 0,
            delay_ms: 0,
        }
    }

    /// Anchors the server clock to `server_ms` at [`Instant::now`] (`SetServerTime`).
    pub fn sync_server_time(&mut self, server_ms: u32) {
        self.sync_server_time_at(server_ms, Instant::now());
    }

    /// Anchors the server clock to `server_ms` at an explicit `at` [`Instant`].
    pub fn sync_server_time_at(&mut self, server_ms: u32, at: Instant) {
        self.sync_local_ms = at.saturating_duration_since(self.origin).as_millis() as u64;
        self.sync_server_ms = server_ms;
    }

    /// Synchronizes server time with a `±85 ms` jitter damping guard (`TimerManager.cpp`, `D1-10`):
    /// drifts within `±85 ms` are damped by 50% instead of hard-snapping; larger jumps snap immediately.
    pub fn sync_server_time_smoothed(&mut self, server_ms: u32) {
        self.sync_server_time_smoothed_at(server_ms, Instant::now());
    }

    /// Deterministic testable variant of [`Self::sync_server_time_smoothed`] at explicit `at` [`Instant`].
    pub fn sync_server_time_smoothed_at(&mut self, server_ms: u32, at: Instant) {
        if self.sync_server_ms == 0 && self.sync_local_ms == 0 {
            self.sync_server_time_at(server_ms, at);
            return;
        }
        let cur = self.now_ms_at(at);
        let drift = server_ms.wrapping_sub(cur) as i32;
        if drift.abs() <= 85 {
            let damped = cur.wrapping_add((drift / 2) as u32);
            self.sync_server_time_at(damped, at);
        } else {
            self.sync_server_time_at(server_ms, at);
        }
    }

    /// Sets the additive `m_dwDelayTime` offset in milliseconds.
    pub fn set_delay_ms(&mut self, delay_ms: u32) {
        self.delay_ms = delay_ms;
    }

    /// Returns the current synchronized 32-bit server timestamp in milliseconds (`GetServerTime`).
    #[must_use]
    pub fn now_ms(&self) -> u32 {
        self.now_ms_at(Instant::now())
    }

    /// Evaluates the synchronized 32-bit server timestamp at an explicit `at` [`Instant`].
    #[must_use]
    pub fn now_ms_at(&self, at: Instant) -> u32 {
        let local_ms = at.saturating_duration_since(self.origin).as_millis() as u64;
        let delta = (local_ms.saturating_sub(self.sync_local_ms)) as u32;
        self.sync_server_ms.wrapping_add(delta).wrapping_add(self.delay_ms)
    }

    /// Returns the signed `(server_ms - local_ms)` offset captured at the latest sync point.
    #[must_use]
    pub const fn server_offset_ms(&self) -> i64 {
        (self.sync_server_ms as i64) - (self.sync_local_ms as i64)
    }
}

/// Logical mouse button identifier accepted by [`InputBridge::on_mouse_button`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButtonId {
    /// Primary (left) mouse button.
    Left,
    /// Secondary (right) mouse button.
    Right,
    /// Middle (wheel) mouse button.
    Middle,
}

/// Immutable per-frame snapshot of keyboard, CP1252 text, and mouse input transitions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiInputSnapshot {
    /// Cursor X coordinate in logical window pixels.
    pub cursor_x: i32,
    /// Cursor Y coordinate in logical window pixels.
    pub cursor_y: i32,
    /// Accumulated horizontal cursor motion during this frame.
    pub mouse_dx: i32,
    /// Accumulated vertical cursor motion during this frame.
    pub mouse_dy: i32,
    /// Accumulated vertical scroll wheel delta during this frame.
    pub wheel_delta: i32,
    /// Left button held state.
    pub left_down: bool,
    /// Left button press transition during this frame.
    pub left_just_pressed: bool,
    /// Left button release transition during this frame.
    pub left_just_released: bool,
    /// Right button held state.
    pub right_down: bool,
    /// Right button press transition during this frame.
    pub right_just_pressed: bool,
    /// Right button release transition during this frame.
    pub right_just_released: bool,
    /// Middle button held state.
    pub middle_down: bool,
    /// `Alt` modifier state.
    pub alt: bool,
    /// `Ctrl` modifier state.
    pub ctrl: bool,
    /// `Shift` modifier state.
    pub shift: bool,
    /// Logical key codes (`0..256`) newly pressed during this frame.
    pub keys_pressed: Vec<u8>,
    /// Logical key codes (`0..256`) newly released during this frame.
    pub keys_released: Vec<u8>,
    /// Printable Windows-1252 character bytes committed during this frame.
    pub typed_cp1252: Vec<u8>,
    /// Legacy `WM_COMMAND` accelerator IDs triggered by `Ctrl + key` during this frame.
    pub ctrl_accel_cmds: Vec<i32>,
    /// DirectInput-normalized mouse sample (`EventTranslator::ReadInputEventData` parity).
    pub mouse_sample: MouseSampleOutput,
}

/// Converts a printable Unicode scalar into its single-byte Windows-1252 encoding, if representable.
#[must_use]
pub fn unicode_to_printable_cp1252(ch: char) -> Option<u8> {
    let code = ch as u32;
    if matches!(code, 0x20..=0x7E | 0xA0..=0xFF) {
        return Some(code as u8);
    }
    if ch == '\u{FFFD}' {
        return None;
    }
    CP1252_80_9F.iter().position(|&c| c == ch).map(|i| 0x80 + i as u8)
}

/// Stateful per-frame input accumulator bridging OS window events into [`KeyTrackerState`].
#[derive(Clone, Debug, Default)]
pub struct InputBridge {
    key_tracker: KeyTrackerState,
    cursor_x: i32,
    cursor_y: i32,
    has_cursor_pos: bool,
    mouse_dx: i32,
    mouse_dy: i32,
    wheel_delta: i32,
    buttons_down: [bool; 3],
    last_frame_buttons: [i32; 3],
    left_edges: (bool, bool),
    right_edges: (bool, bool),
    camera_rot_invert: bool,
    overlay_captures_mouse: bool,
    keys_pressed: Vec<u8>,
    keys_released: Vec<u8>,
    typed_cp1252: Vec<u8>,
    ctrl_accel_cmds: Vec<i32>,
}

impl InputBridge {
    /// Creates an idle [`InputBridge`] with all 256 keys and mouse buttons released.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrows the underlying 256-key [`KeyTrackerState`].
    #[must_use]
    pub const fn key_tracker(&self) -> &KeyTrackerState {
        &self.key_tracker
    }

    /// Returns `true` if logical `key_code` (`< 256`) is currently held down.
    #[must_use]
    pub fn is_key_down(&self, key_code: u32) -> bool {
        let idx = key_code as usize;
        idx < KEY_STATE_LEN && self.key_tracker.keys[idx] != 0
    }

    /// Updates modifier flags (`Alt`, `Ctrl`, `Shift`) directly from window modifier events.
    pub fn set_modifiers(&mut self, alt: bool, ctrl: bool, shift: bool) {
        (self.key_tracker.alt, self.key_tracker.ctrl, self.key_tracker.shift) = (alt, ctrl, shift);
    }

    /// Configures camera rotation inversion (`AppConfig::camera_rot != 0`) and overlay mouse capture.
    pub fn set_mouse_capture_flags(&mut self, camera_rot_invert: bool, overlay_captures_mouse: bool) {
        (self.camera_rot_invert, self.overlay_captures_mouse) = (camera_rot_invert, overlay_captures_mouse);
    }

    fn sync_modifier_key(&mut self, key_code: u32, down: bool) {
        match key_code {
            VK_SHIFT => self.key_tracker.shift = down,
            VK_CONTROL => self.key_tracker.ctrl = down,
            VK_ALT => self.key_tracker.alt = down,
            _ => {}
        }
    }

    /// Records a logical key press (`0..256`), deduplicating OS key-repeat events via [`KeyTrackerState`].
    pub fn on_key_down(&mut self, key_code: u32) -> bool {
        self.sync_modifier_key(key_code, true);
        let transitioned = self.key_tracker.on_key_down(key_code, true);
        if transitioned {
            self.keys_pressed.push(key_code as u8);
            if let Some(cmd) = resolve_ctrl_keydown_accel(key_code, self.key_tracker.ctrl) {
                self.ctrl_accel_cmds.push(cmd);
            }
        }
        transitioned
    }

    /// Records a logical key release (`0..256`) via [`KeyTrackerState`].
    pub fn on_key_up(&mut self, key_code: u32) -> bool {
        self.sync_modifier_key(key_code, false);
        let transitioned = self.key_tracker.on_key_up(key_code, true);
        if transitioned {
            self.keys_released.push(key_code as u8);
        }
        transitioned
    }

    /// Records a repeatable navigation/editing key press (`Backspace`, `Delete`, `Arrows`, `PageUp/Down`)
    /// from OS key-repeat events without disturbing single-edge gameplay hotkey deduplication (`D1-08`).
    pub fn on_key_repeat(&mut self, key_code: u32) -> bool {
        if matches!(key_code, 0x08 | 0x21 | 0x22 | 0x25..=0x28 | 0x2E) {
            self.keys_pressed.push(key_code as u8);
            true
        } else {
            false
        }
    }

    /// Converts every printable Unicode scalar in `text` to CP1252 and queues it (used by IME `Commit` & paste).
    pub fn push_text_str(&mut self, text: &str) -> usize {
        text.chars().filter(|&ch| self.push_char(ch)).count()
    }

    /// Converts `ch` to printable Windows-1252 and queues it for the current frame if valid.
    pub fn push_char(&mut self, ch: char) -> bool {
        unicode_to_printable_cp1252(ch)
            .map(|b| self.typed_cp1252.push(b))
            .is_some()
    }

    /// Queues an already-encoded printable Windows-1252 byte (`0x20..=0x7E` or `0x80..=0xFF`).
    pub fn push_cp1252_byte(&mut self, byte: u8) -> bool {
        matches!(byte, 0x20..=0x7E | 0x80..=0xFF)
            .then(|| self.typed_cp1252.push(byte))
            .is_some()
    }

    /// Updates cursor position `(x, y)` in logical pixels and accumulates frame delta `(dx, dy)`.
    pub fn on_cursor_moved(&mut self, x: i32, y: i32) {
        if self.has_cursor_pos {
            self.mouse_dx = self.mouse_dx.saturating_add(x.saturating_sub(self.cursor_x));
            self.mouse_dy = self.mouse_dy.saturating_add(y.saturating_sub(self.cursor_y));
        } else {
            self.has_cursor_pos = true;
        }
        (self.cursor_x, self.cursor_y) = (x, y);
    }

    /// Accumulates vertical scroll wheel motion (`delta`).
    pub fn on_mouse_wheel(&mut self, delta: i32) {
        self.wheel_delta = self.wheel_delta.saturating_add(delta);
    }

    /// Records a press or release transition on `button`.
    pub fn on_mouse_button(&mut self, button: MouseButtonId, pressed: bool) {
        let (edges, slot) = match button {
            MouseButtonId::Left => (&mut self.left_edges, &mut self.buttons_down[0]),
            MouseButtonId::Right => (&mut self.right_edges, &mut self.buttons_down[1]),
            MouseButtonId::Middle => {
                self.buttons_down[2] = pressed;
                return;
            }
        };
        edges.0 |= pressed && !*slot;
        edges.1 |= !pressed && *slot;
        *slot = pressed;
    }

    /// Releases all held keys and buttons (for example when the game window loses OS focus),
    /// preserving persistent user settings such as `camera_rot_invert` (`D1-13`).
    pub fn reset_all(&mut self) {
        let (x, y, has, inv) = (
            self.cursor_x,
            self.cursor_y,
            self.has_cursor_pos,
            self.camera_rot_invert,
        );
        *self = Self::default();
        (
            self.cursor_x,
            self.cursor_y,
            self.has_cursor_pos,
            self.camera_rot_invert,
        ) = (x, y, has, inv);
    }

    /// Emits the current frame's [`UiInputSnapshot`] and clears transient frame deltas/queues.
    pub fn take_frame_snapshot(&mut self) -> UiInputSnapshot {
        let raw_rgb_buttons = self.buttons_down.map(|down| if down { 0x80 } else { 0 });
        let mouse_sample = normalize_mouse_sample(&MouseSampleInput {
            raw_lx: self.mouse_dx,
            raw_ly: self.mouse_dy,
            raw_lz: self.wheel_delta,
            last_buttons: self.last_frame_buttons,
            raw_rgb_buttons,
            camera_rot: u8::from(self.camera_rot_invert),
            imgui_capture_mouse: u8::from(self.overlay_captures_mouse),
            alt_down: u8::from(self.key_tracker.alt),
            active_wb: 0,
            pad: 0,
        });
        self.last_frame_buttons = mouse_sample.buttons;
        let free = !self.overlay_captures_mouse;
        let snap = UiInputSnapshot {
            cursor_x: self.cursor_x,
            cursor_y: self.cursor_y,
            mouse_dx: self.mouse_dx,
            mouse_dy: self.mouse_dy,
            wheel_delta: self.wheel_delta,
            left_down: self.buttons_down[0],
            left_just_pressed: self.left_edges.0 && free,
            left_just_released: self.left_edges.1 && free,
            right_down: self.buttons_down[1],
            right_just_pressed: self.right_edges.0 && free,
            right_just_released: self.right_edges.1 && free,
            middle_down: self.buttons_down[2],
            alt: self.key_tracker.alt,
            ctrl: self.key_tracker.ctrl,
            shift: self.key_tracker.shift,
            keys_pressed: core::mem::take(&mut self.keys_pressed),
            keys_released: core::mem::take(&mut self.keys_released),
            typed_cp1252: core::mem::take(&mut self.typed_cp1252),
            ctrl_accel_cmds: core::mem::take(&mut self.ctrl_accel_cmds),
            mouse_sample,
        };
        (self.mouse_dx, self.mouse_dy, self.wheel_delta) = (0, 0, 0);
        (self.left_edges, self.right_edges) = ((false, false), (false, false));
        snap
    }
}
