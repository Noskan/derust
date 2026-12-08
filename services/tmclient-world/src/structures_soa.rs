//! House roof player-proximity alpha fade, windmill rotation, waterfall/fountain cooldowns (`TMHouse`),
//! Struct-of-Arrays structure batch stepper (`StructureBatchSoA`), and re-exports of gate, tree,
//! ship, and sun flare kernels from [`crate::structures_gate_tree`].

use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

pub use crate::structures_gate_tree::{
    GATE_STATE_CLOSED, GATE_STATE_CLOSING, GATE_STATE_LOCKED, GATE_STATE_LOCKING, GATE_STATE_OPEN, GATE_STATE_OPENING,
    GateProfile, GateStepOut, TreeFrameOut, evaluate_tree_frame, hit_test_gate_ray, resolve_gate_profile,
    resolve_tree_look, resolve_war_clan_tree_type, step_gate_interpolation, transition_gate_state,
};

/// Fixed SoA batch size for Wave 14 structure benchmarks & differential parity.
pub const STRUCTURE_BATCH_LEN: usize = 128;

/// Resolves the secondary water-overlay mesh index for waterfall/fountain houses (`TMHouse::InitObject`).
#[must_use]
pub const fn resolve_house_water_index(obj_type: u32) -> i16 {
    match obj_type {
        273 => 280,
        274 => 281,
        195 => 196,
        292 => 293,
        697 => 698,
        699 => 700,
        490 => 491,
        1520 => 1521,
        1526 => 1527,
        1535 => 1536,
        1695 => 1696,
        1665 => 1666,
        2005 => 2006,
        1993 => 1994,
        _ => 280,
    }
}

/// Computes dual waterwheel lateral XY offsets (`m_vecPos1`, `m_vecPos2`) for `house_type == 5` (`TMHouse::InitAngle`).
#[inline]
#[must_use]
pub fn compute_house_dual_wheel_offsets(angle: f32) -> ([f32; 2], [f32; 2]) {
    let (a1, a2) = (-angle + 0.897_597_9, -angle - 0.897_597_9);
    ([a1.cos() * 1.8, a1.sin() * 1.8], [-a2.cos() * 1.8, -a2.sin() * 1.8])
}

/// Roof visibility and player-proximity alpha blend decision (`TMHouse::Render`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HouseRoofFade {
    /// Whether this house subtype renders a secondary roof mesh (`0` or `11`).
    pub render_roof: bool,
    /// Whether the camera focus is inside the `6m x 6m` roof fade box.
    pub alpha_blend: bool,
    /// Direct3D `D3DRS_DESTBLEND` state (`9` = `INVSRCALPHA` when fading, `6` = `INVSRCCOLOR` otherwise).
    pub dest_blend: u32,
    /// Normalized proximity alpha in `[0.15, 1.0]`.
    pub proximity_alpha: f32,
}

/// Evaluates house roof player-proximity alpha fade (`|dx| < 6.0 && |dy| < 6.0`, `TMHouse.cpp:100-159`).
///
/// # Examples
/// ```
/// use tmclient_world::structures_soa::evaluate_house_roof_fade;
///
/// let fade = evaluate_house_roof_fade(0, false, [100.0, 100.0], [102.0, 101.0]);
/// assert!(fade.render_roof && fade.alpha_blend && fade.dest_blend == 9);
/// ```
#[must_use]
pub fn evaluate_house_roof_fade(
    house_type: i8,
    open_house: bool,
    house_pos: [f32; 2],
    focus_pos: [f32; 2],
) -> HouseRoofFade {
    if house_type == 0 && open_house {
        return HouseRoofFade::default();
    }
    let dx = (focus_pos[0] - house_pos[0]).abs();
    let dy = (focus_pos[1] - house_pos[1]).abs();
    let near = (house_type == 0 || house_type == 11) && dx < 6.0 && dy < 6.0;
    let alpha = if near { (dx.max(dy) / 6.0).clamp(0.15, 1.0) } else { 1.0 };
    HouseRoofFade {
        render_roof: house_type == 0 || house_type == 11,
        alpha_blend: near,
        dest_blend: if house_type == 0 && near { 9 } else { 6 },
        proximity_alpha: alpha,
    }
}

/// Computes continuous windmill/waterwheel rotation angle in `[0, 2*PI)` (`TMHouse::FrameMove:437`).
///
/// # Examples
/// ```
/// use tmclient_world::structures_soa::compute_windmill_angle;
///
/// assert!((compute_windmill_angle(10_000) - core::f32::consts::PI).abs() < 1e-5);
/// ```
#[inline]
#[must_use]
pub fn compute_windmill_angle(server_time: u32) -> f32 {
    (((server_time % 20_000) as f32) / 10_000.0) * PI
}

/// Waterfall/fountain timer & spatial audio outcome (`TMHouse::FrameMove:444-685`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HouseWaterfallTick {
    /// Whether this tick spawns fountain/waterfall spray particles.
    pub should_spawn: bool,
    /// Inclusive starting emitter slot index.
    pub slot_min: u8,
    /// Exclusive ending emitter slot index.
    pub slot_max: u8,
    /// Radial distance from the house origin to the emitter ring.
    pub radius_len: f32,
    /// Base particle billboard size.
    pub base_size: f32,
    /// Angular spacing between spray slots in radians.
    pub unit_angle: f32,
    /// Subtype-specific angular detail parameter.
    pub detail: f32,
    /// Vertical offset from the house anchor in meters.
    pub y_offset: f32,
    /// Triggered 3D sound effect ID (`6` = waterfall, `39` = chimney/fountain, `0` = silent).
    pub play_sound_id: i32,
    /// Whether `m_dwWaterFallTime` should advance on the caller.
    pub update_waterfall_clock: bool,
    /// Updated `m_dwLastParticle` timestamp.
    pub next_last_particle: u32,
}

/// Evaluates waterfall/fountain particle cooldowns, ring geometry, and 3D proximity sounds (`6` / `39`).
#[allow(clippy::too_many_arguments)]
#[must_use]
pub fn evaluate_house_waterfall_timer(
    house_type: i8,
    obj_type: u32,
    visible: bool,
    server_time: u32,
    last_particle: u32,
    house_pos: [f32; 2],
    angle: f32,
    focus_pos: [f32; 2],
    cam_pos: [f32; 2],
    chunk_xy: [i32; 2],
) -> HouseWaterfallTick {
    let dt = server_time.wrapping_sub(last_particle);
    if house_type == 2 && visible && dt > 200 {
        let (smin, smax, len, tmp_a) = match obj_type {
            274 => (0, 1, 1.0, 0.0),
            195 => (0, 4, 0.8, 0.0),
            697 => (0, 1, -1.0, 0.0),
            699 => (0, 4, 1.0, 0.0),
            1520 | 1535 | 1695 => (0, 0, 1.8, 0.0),
            1993 => (0, 4, 1.5, FRAC_PI_4),
            _ => (1, 6, 1.8, 0.0),
        };
        return HouseWaterfallTick {
            should_spawn: smax > smin,
            slot_min: smin,
            slot_max: smax,
            radius_len: len,
            detail: tmp_a,
            y_offset: 0.3,
            next_last_particle: server_time,
            ..Default::default()
        };
    }
    if house_type == 3 && visible && obj_type != 1665 {
        let req_dt = if matches!(obj_type, 1526 | 2005) { 300 } else { 100 };
        if dt < req_dt {
            return HouseWaterfallTick {
                next_last_particle: last_particle,
                ..Default::default()
            };
        }
        let mut out = HouseWaterfallTick {
            should_spawn: true,
            slot_max: 2,
            radius_len: 3.2,
            base_size: 0.4,
            unit_angle: 0.1,
            y_offset: -1.9,
            next_last_particle: server_time,
            ..Default::default()
        };
        if matches!(obj_type, 1526 | 2005) {
            (out.slot_max, out.base_size, out.unit_angle) = (4, 0.8, 0.2);
            (out.radius_len, out.detail) = if obj_type == 2005 { (2.5, 6.4) } else { (4.0, 1.0) };
            if chunk_xy == [9, 28] {
                out.y_offset = 0.0;
            }
            let a = (out.detail * 0.3) + angle + FRAC_PI_2;
            let (ex, ey) = (
                -a.cos() * out.radius_len + house_pos[0],
                a.sin() * out.radius_len + house_pos[1],
            );
            if ((focus_pos[0] - ex).hypot(focus_pos[1] - ey)) < 7.0 {
                out.play_sound_id = 6;
                out.update_waterfall_clock = true;
            }
        }
        return out;
    }
    if house_type == 4 && dt > 200 {
        let snd = if ((cam_pos[0] - house_pos[0]).hypot(cam_pos[1] - house_pos[1])) < 3.0 {
            39
        } else {
            0
        };
        return HouseWaterfallTick {
            should_spawn: true,
            slot_max: 5,
            y_offset: 1.0,
            play_sound_id: snd,
            next_last_particle: server_time,
            ..Default::default()
        };
    }
    HouseWaterfallTick {
        next_last_particle: last_particle,
        ..Default::default()
    }
}

/// Computes shortest-arc ship heading (`(cur_angle, move_to_angle)`) and vertical wave bobbing (`TMShip::MoveTo`).
#[allow(clippy::approx_constant)]
#[inline]
#[must_use]
pub fn compute_ship_heading_and_bob(
    cur_pos: [f32; 2],
    target_pos: [f32; 2],
    mut cur_angle: f32,
    server_time: u32,
    phase: f32,
) -> (f32, f32, f32) {
    let mut move_to_angle = (target_pos[0] - cur_pos[0]).atan2(target_pos[1] - cur_pos[1]);
    let diff = move_to_angle - cur_angle;
    if diff > 3.14 {
        cur_angle += 6.28;
    } else if diff < -3.14 {
        move_to_angle += 6.28;
    }
    (
        cur_angle,
        move_to_angle,
        ((server_time as f32) * 0.002 + phase).sin() * 0.15,
    )
}

/// Evaluates sun flare depth occlusion (`z <= 1.0`), viewport bounds, direction, and edge alpha (`TMSun::Render`).
#[must_use]
pub fn evaluate_sun_occlusion_and_alpha(
    hide_bg: bool,
    sun_hide: i32,
    proj_xyz: [f32; 3],
    viewport_wh: [u32; 2],
    def_size: f32,
) -> (bool, bool, [f32; 3], f32) {
    let flare_dir = [-1.0, def_size * 0.7, 0.3];
    if hide_bg || sun_hide == 1 || proj_xyz[2] > 1.0 {
        return (false, false, flare_dir, 0.0);
    }
    let (vw, vh) = (viewport_wh[0].max(1) as f32, viewport_wh[1].max(1) as f32);
    let in_vp = proj_xyz[0] >= 0.0 && proj_xyz[0] <= vw && proj_xyz[1] >= 0.0 && proj_xyz[1] <= vh;
    let (cx, cy) = (vw * 0.5, vh * 0.5);
    let norm_dist = (((proj_xyz[0] - cx) / cx.max(1.0)).hypot((proj_xyz[1] - cy) / cy.max(1.0))).min(1.5);
    (
        true,
        in_vp,
        flare_dir,
        ((1.5 - norm_dist) / 1.5 * def_size).clamp(0.0, 1.0),
    )
}

/// Cache-friendly Struct-of-Arrays batch workspace for stepping 128 world structures without heap allocation.
#[derive(Clone, Debug)]
pub struct StructureBatchSoA {
    pub house_x: [f32; STRUCTURE_BATCH_LEN],
    pub house_y: [f32; STRUCTURE_BATCH_LEN],
    pub roof_fade: [u8; STRUCTURE_BATCH_LEN],
    pub windmill_angles: [f32; STRUCTURE_BATCH_LEN],
    pub gate_angles: [f32; STRUCTURE_BATCH_LEN],
    pub ship_bobs: [f32; STRUCTURE_BATCH_LEN],
}

impl Default for StructureBatchSoA {
    fn default() -> Self {
        let mut s = Self {
            house_x: [0.0; STRUCTURE_BATCH_LEN],
            house_y: [0.0; STRUCTURE_BATCH_LEN],
            roof_fade: [0; STRUCTURE_BATCH_LEN],
            windmill_angles: [0.0; STRUCTURE_BATCH_LEN],
            gate_angles: [0.0; STRUCTURE_BATCH_LEN],
            ship_bobs: [0.0; STRUCTURE_BATCH_LEN],
        };
        for (i, (hx, hy)) in s.house_x.iter_mut().zip(&mut s.house_y).enumerate() {
            *hx = ((i * 7) % 100) as f32;
            *hy = ((i * 11) % 100) as f32;
        }
        s
    }
}

impl StructureBatchSoA {
    /// Vectorizable SoA batch update across `STRUCTURE_BATCH_LEN` world structures for `seed`.
    pub fn step_batch(&mut self, seed: u32, focus_xy: [f32; 2]) {
        let base_t = 1000_u32.wrapping_add(seed.wrapping_mul(131));
        for (i, ((((&hx, &hy), rf), wm), (ga, sb))) in self
            .house_x
            .iter()
            .zip(&self.house_y)
            .zip(&mut self.roof_fade)
            .zip(&mut self.windmill_angles)
            .zip(self.gate_angles.iter_mut().zip(&mut self.ship_bobs))
            .enumerate()
        {
            let srv_time = base_t.wrapping_add((i as u32).wrapping_mul(17));
            *rf = u8::from((focus_xy[0] - hx).abs() < 6.0 && (focus_xy[1] - hy).abs() < 6.0);
            *wm = compute_windmill_angle(srv_time);
            let elapsed = srv_time.wrapping_sub(900);
            *ga = if elapsed > 1000 {
                FRAC_PI_2
            } else {
                ((elapsed as f32) * 0.001) * PI * 0.5
            };
            *sb = ((srv_time as f32) * 0.002 + (i as f32) * 0.25).sin() * 0.15;
        }
    }
}
