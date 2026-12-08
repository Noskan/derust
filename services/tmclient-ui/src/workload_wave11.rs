//! Deterministic 100-seed Wave 11 benchmark & differential-parity workload exercising
//! `tmclient_common::app_config` (`Config.bin`, `sn.bin`, `IsCastle`, `demo*.bin`) and
//! `tmclient_ui::{panel_coordinator, field_input_router, key_tracker, camera_batch_soa}`
//! in both scalar AoS and zero-allocation Struct-of-Arrays execution modes.

use tmclient_common::app_config::{
    DemoActorRecord, compute_group_schedule, decode_app_config, decode_demo_actors, encode_app_config, is_castle,
    map_group_row_to_index, parse_sn_bin, resolve_demo_mount,
};

use crate::camera_batch_soa::sample_camera_input;
pub use crate::camera_batch_soa::{CAMERA_BATCH_LEN, Wave11UiArenaSoA};
use crate::field_input_router::{
    FieldHotkeyAction, FieldKeyDownAction, FieldTransitionTimers, is_transition_input_locked, next_chat_list_metrics,
    resolve_numpad_emote_motion, route_accel_command, route_char_hotkey, route_keydown_hotkey,
};
use crate::key_tracker::{
    CameraStepInput, KeyStateTracker, MouseSampleInput, normalize_mouse_sample, resolve_ctrl_keydown_accel,
    step_camera_orbit_and_zoom,
};
use crate::panel_coordinator::{
    PNL_CARGO, PNL_GAMBLE, PNL_SHOP, PNL_TRADE, StationPanelKind, eval_esc_cascade, eval_set_commerce_panel,
    eval_set_station_panel, eval_toggle_inventory,
};

/// Deterministic SplitMix64 PRNG shared 1:1 with the C++17 reference parity harness.
#[derive(Clone, Copy, Debug)]
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    /// Advances PRNG state and returns the next 64-bit pseudorandom word.
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// Returns the lower 32 bits of the next SplitMix64 output.
    pub fn next_u32(&mut self) -> u32 {
        self.next_u64() as u32
    }
}

/// 64-bit FNV-1a streaming accumulator for bit-exact seed parity verification.
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a64(pub u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self::new()
    }
}

impl Fnv1a64 {
    /// Creates a new FNV-1a hasher seeded with the standard 64-bit offset basis.
    #[must_use]
    pub const fn new() -> Self {
        Self(0xCBF2_9CE4_8422_2325)
    }

    /// Folds a little-endian `u32` word into the digest.
    pub fn u32(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01B3);
        }
    }
}

/// Executes one deterministic Wave 11 seed in either `scalar` (AoS heap) or `soa` (arena) mode.
///
/// ```
/// use tmclient_ui::workload_wave11::{Wave11UiArenaSoA, run_wave11_ui_seed};
/// let mut arena = Wave11UiArenaSoA::new();
/// let (d_scalar, f_scalar) = run_wave11_ui_seed(7, &mut arena, true);
/// let (d_soa, f_soa) = run_wave11_ui_seed(7, &mut arena, false);
/// assert_eq!(d_scalar, d_soa);
/// assert!((f_scalar - f_soa).abs() < 1e-9);
/// ```
pub fn run_wave11_ui_seed(seed: u32, arena: &mut Wave11UiArenaSoA, scalar_mode: bool) -> (u64, f64) {
    let mut rng = SplitMix64(0x5731_315F_5549_0000 ^ u64::from(seed));
    let mut h = Fnv1a64::new();
    let mut fsum = 0.0_f64;

    let mut raw_cfg = [0_i16; 14];
    for slot in &mut raw_cfg {
        *slot = (rng.next_u32() as i16) % 24 - 4;
    }
    let cfg = decode_app_config(&encode_app_config(7000, &raw_cfg), (seed & 1) as i32);
    h.u32(cfg.screen_width ^ (cfg.res_index as u32) ^ (cfg.bright as u32));

    let mut sn_bytes = [0_u8; 143];
    for b in &mut sn_bytes {
        *b = (rng.next_u32() & 0x7F) as u8;
    }
    let sn = parse_sn_bin(&sn_bytes);
    let urls = [true, true, true, true, false, false, false, false, false, false, false];
    let sched = compute_group_schedule(
        &sn.server_counts,
        &urls,
        &[4, 6, 3, 5, 0, 0, 0, 0, 0, 0],
        ((seed % 28) + 1) as u16,
    );
    h.u32((sched.admit_group as u32).wrapping_add(u32::from(is_castle(seed as i32 * 7, (seed & 1) as i32))));
    let _ = map_group_row_to_index(sched.active_groups, 0, &sn.server_counts);

    for b in &mut arena.demo_buf {
        *b = rng.next_u32() as u8;
    }
    let n_actors = if scalar_mode {
        let mut heap_out = vec![DemoActorRecord::default(); 32];
        let c = decode_demo_actors(&arena.demo_buf, &mut heap_out);
        for act in &heap_out[..c] {
            h.u32(act.equip[0] as u32 ^ resolve_demo_mount(act.mount).map_or(0, |m| u32::from(m.0)));
        }
        c
    } else {
        let c = decode_demo_actors(&arena.demo_buf, &mut arena.demo_out);
        for act in &arena.demo_out[..c] {
            h.u32(act.equip[0] as u32 ^ resolve_demo_mount(act.mount).map_or(0, |m| u32::from(m.0)));
        }
        c
    };
    h.u32(n_actors as u32);

    let mut vis_mask = rng.next_u32() & 0x0FFF_FFFF;
    let present_mask = 0x1FFF_FFFF ^ if (seed & 3) == 0 { PNL_GAMBLE } else { 0 };
    let mut kt = KeyStateTracker::default();
    for step in 0..64_u32 {
        let out = match step & 3 {
            0 => eval_toggle_inventory(vis_mask, present_mask),
            1 => eval_set_station_panel(
                vis_mask,
                present_mask,
                StationPanelKind::MissionCombine,
                (step & 4) == 0,
            ),
            2 => eval_set_commerce_panel(
                vis_mask,
                present_mask,
                [PNL_SHOP, PNL_CARGO, PNL_TRADE, PNL_GAMBLE][(step as usize >> 2) & 3],
                (step & 8) == 0,
                (step & 16) != 0,
            ),
            _ => {
                h.u32(eval_esc_cascade(vis_mask) as u32);
                eval_toggle_inventory(vis_mask, present_mask)
            }
        };
        vis_mask = out.visible_mask;
        h.u32(vis_mask ^ out.actions ^ (out.inv_grid_mode as u32));

        let vk = rng.next_u32() % 300;
        let _ = (kt.on_key_down(vk, true), kt.on_key_up(vk.wrapping_sub(1), true));
        let timers = FieldTransitionTimers {
            last_teleport_ms: 1000,
            ..Default::default()
        };
        let locked = is_transition_input_locked(1000 + step * 250, &timers);
        let hk = route_char_hotkey((vk & 0x7F) as u8, (step & 1) as i32, true, (step & 2) != 0, false);
        let kd = route_keydown_hotkey(vk & 0xFF, false);
        let ac = route_accel_command(40064 + (step as i32 % 50), 1, true);
        let em = resolve_numpad_emote_motion(0x60 + (step % 10), false, false, -1, 0).unwrap_or(0);
        let cm = next_chat_list_metrics(step as i32, 1.0);
        let ms = normalize_mouse_sample(&MouseSampleInput {
            raw_lx: (vk as i32) - 120,
            raw_ly: 12,
            raw_lz: -120,
            raw_rgb_buttons: [0x80, 0, 0],
            camera_rot: (step & 1) as u8,
            alt_down: ((step >> 1) & 1) as u8,
            ..Default::default()
        });
        let ca = resolve_ctrl_keydown_accel(0xBD, true).unwrap_or(0);
        h.u32(u32::from(locked) ^ u32::from(hk != FieldHotkeyAction::None) ^ u32::from(kd == FieldKeyDownAction::None));
        h.u32(u32::from(ac != FieldHotkeyAction::None) ^ (em as u32) ^ (cm.0 as u32) ^ (ms.wheel as u32) ^ (ca as u32));
    }

    let base_time = 50_000_u32;
    if scalar_mode {
        let mut cams: Vec<CameraStepInput> = (0..CAMERA_BATCH_LEN)
            .map(|_| sample_camera_input(rng.next_u64(), base_time))
            .collect();
        for tick in 0..16_u32 {
            let now = base_time + tick * 50;
            for cam in &mut cams {
                cam.server_time = now;
                let o = step_camera_orbit_and_zoom(cam);
                cam.vertical_angle = o.vertical_angle;
                cam.horizon_angle = o.horizon_angle;
                cam.back_vertical_angle = o.back_vertical_angle;
                cam.back_horizon_angle = o.back_horizon_angle;
                cam.sight_length = o.sight_length;
                cam.want_length = o.want_length;
            }
        }
        for cam in &cams {
            h.u32(cam.vertical_angle.to_bits() ^ cam.horizon_angle.to_bits() ^ cam.sight_length.to_bits());
            fsum += f64::from(cam.vertical_angle) + f64::from(cam.horizon_angle) + f64::from(cam.sight_length);
        }
    } else {
        arena.populate_from_words(|| rng.next_u64(), base_time);
        for tick in 0..16_u32 {
            arena.step_soa_tick(base_time + tick * 50);
        }
        for ((&v, &hz), &s) in arena.vert.iter().zip(arena.horiz.iter()).zip(arena.sight.iter()) {
            h.u32(v.to_bits() ^ hz.to_bits() ^ s.to_bits());
            fsum += f64::from(v) + f64::from(hz) + f64::from(s);
        }
    }
    (h.0, fsum)
}
