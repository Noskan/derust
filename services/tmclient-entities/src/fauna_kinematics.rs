//! Pure `#![forbid(unsafe_code)]` orbital/swim/recoil kinematics for `TMButterFly`,
//! `TMFish`, and `TMCannon`.

use core::f32::consts::PI;

/// Input state for one `TMButterFly::FrameMove` kinematic step.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ButterflyStepInput {
    /// Current server timestamp (`ms`).
    pub server_time_ms: u32,
    /// Spawn timestamp (`m_dwStartTime`).
    pub start_time_ms: u32,
    /// Orbital trajectory mode (`0..=3`, `3` for `nType == 7` / `SkinMeshType == 24`).
    pub motion_type: i32,
    /// Angular speed multiplier (`m_fCircleSpeed`).
    pub circle_speed: f32,
    /// Horizontal orbit diameter (`m_fParticleH`).
    pub particle_h: f32,
    /// Vertical bobbing amplitude (`m_fParticleV`).
    pub particle_v: f32,
    /// Owner `[x, height, y]` when `has_owner == 1`, else `m_vecStartPos` `[x, y, z]`.
    pub anchor_xyz: [f32; 3],
    /// `1` when attached to a `TMObject` owner, `0` when world-anchored.
    pub has_owner: u8,
    /// `1` when `motion_type == 3` flips orbit direction (`fDir = -1.0`).
    pub flip_dir_type3: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Output world pose and staggered skin-animation clock for `TMButterFly::FrameMove`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ButterflyStepOutput {
    /// World X coordinate (`m_vecPosition.x`).
    pub pos_x: f32,
    /// World Y elevation (`m_fHeight`).
    pub height: f32,
    /// World Z/map-Y coordinate (`m_vecPosition.y`).
    pub pos_y: f32,
    /// Staggered animation timestamp passed to `TMSkinMesh::FrameMove`.
    pub skin_anim_time_ms: u32,
}

/// Input state for one `TMFish::FrameMove` kinematic step.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FishStepInput {
    /// Current server timestamp (`ms`).
    pub server_time_ms: u32,
    /// Spawn timestamp (`m_dwStartTime`).
    pub start_time_ms: u32,
    /// Deterministic instance phase seed (`0..100`, replacing `(unsigned int)this % 100`).
    pub phase_seed: u32,
    /// Swim trajectory mode (`0..=2`).
    pub motion_type: i32,
    /// Uniform fish mesh scale (`m_fScale`).
    pub scale: f32,
    /// Swim angular speed (`m_fCircleSpeed`).
    pub circle_speed: f32,
    /// Horizontal swim radius (`m_fParticleH`).
    pub particle_h: f32,
    /// Spawn origin `m_vecStartPos` `[x, y, z]`.
    pub start_xyz: [f32; 3],
    /// `m_stLookInfo.Mesh0` (`0..=2`).
    pub mesh0: i16,
    /// Explicit C ABI alignment padding.
    pub reserved: i16,
}

/// Output world position, heading angle, and skin-animation clock for `TMFish::FrameMove`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct FishStepOutput {
    /// World X coordinate (`m_vecPosition.x`).
    pub pos_x: f32,
    /// World map-Y coordinate (`m_vecPosition.y`).
    pub pos_y: f32,
    /// Heading yaw angle (`atan2f(pos_x, pos_y)`).
    pub angle_rad: f32,
    /// Staggered animation timestamp (`dwOffset + dwServerTime`).
    pub skin_anim_time_ms: u32,
}

/// Input state for one `TMCannon::FrameMove` recoil & auto-fire step.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CannonStepInput {
    /// Current server timestamp (`ms`).
    pub server_time_ms: u32,
    /// Last shot timestamp (`m_dwLastFireTime`).
    pub last_fire_time_ms: u32,
    /// Cannon mesh object type (`405` or `1607`).
    pub obj_type: u32,
    /// Stationary base `[x, y]`.
    pub base_pos_xy: [f32; 2],
    /// Current `[x, y]` before step.
    pub cur_pos_xy: [f32; 2],
    /// `sinf(m_fAngle - pi/2)`.
    pub sin_f: f32,
    /// `cosf(m_fAngle - pi/2)`.
    pub cos_f: f32,
    /// Manual `m_cFire` trigger (`0` or `1`).
    pub fire_flag: u8,
    /// Automatic siege `m_cAutoFire` mode (`0` or `1`).
    pub auto_fire: u8,
    /// Global `g_bCastleWar2 != 0`.
    pub castle_war2: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: u8,
}

/// Output barrel recoil position, muzzle offset, and fire trigger for `TMCannon::FrameMove`.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CannonStepOutput {
    /// Updated `[x, y]` position after 500 ms half-sine recoil.
    pub pos_xy: [f32; 2],
    /// Muzzle world offset `[dx, dy_height, dz]` from `[pos_x, height, pos_y]`.
    pub muzzle_offset_xyz: [f32; 3],
    /// Resolved `m_fCannonHeight` (`1.9` for `405`, `1.0` for `1607`).
    pub cannon_height: f32,
    /// Resolved `m_fCannonLen` (`1.0` for `405`, `1.2` for `1607`).
    pub cannon_len: f32,
    /// `1` when muzzle flash, sound `307`, lightmap shade, and smoke billboards fire.
    pub should_fire: u8,
    /// `1` when one-shot `m_cFire == 1` resets to `0`.
    pub clear_fire_flag: u8,
    /// Explicit C ABI alignment padding.
    pub reserved: [u8; 2],
}

/// Initializes `(circle_speed, particle_h, particle_v)` for `TMButterFly`, fixing the
/// `TMButterFly.cpp:51-52` bug where `m_fParticleH` was overwritten and `m_fParticleV` left garbage.
///
/// # Examples
///
/// ```
/// use tmclient_entities::fauna_soa::init_butterfly_amplitudes;
/// let (spd, ph, pv) = init_butterfly_amplitudes(20);
/// assert!((spd - 3.0).abs() < 1e-6);
/// assert!((ph - 13.0).abs() < 1e-6);
/// assert!((pv - 1.2).abs() < 1e-6);
/// ```
#[must_use]
pub fn init_butterfly_amplitudes(rand_0_99: i32) -> (f32, f32, f32) {
    let r = (rand_0_99.rem_euclid(100)) as f32;
    (r * 0.1 + 1.0, r * 0.5 + 3.0, r * 0.05 + 0.2)
}

/// Steps one `TMButterFly::FrameMove` orbital trajectory (`motion_type 0..=3`).
#[must_use]
pub fn step_butterfly(inp: &ButterflyStepInput) -> ButterflyStepOutput {
    let dt = inp.server_time_ms.wrapping_sub(inp.start_time_ms);
    let prog = (((dt % 20_000) as f32 / 20_000.0) * PI).sin().abs();
    let has_owner = inp.has_owner != 0;
    let [ax, ay, az] = inp.anchor_xyz;
    let half_h = inp.particle_h * 0.5;
    let (pos_x, height, pos_y) = match inp.motion_type {
        1 => {
            let c1 = ((prog * PI) * inp.circle_speed).cos();
            let c2 = (((prog * 6.0) * PI) * inp.circle_speed).cos();
            (
                c1 * half_h + ax,
                c2 * inp.particle_v + ay + if has_owner { 1.5 } else { 0.0 },
                prog * half_h + az,
            )
        }
        2 => {
            let (s1, c2) = ((prog * 2.0) * PI).sin_cos();
            let c3 = (((prog * 6.0) * PI) * inp.circle_speed).cos();
            (
                prog * c2 * half_h + ax,
                c3 * inp.particle_v + ay + if has_owner { 2.0 } else { 0.0 },
                prog * s1 * half_h + az,
            )
        }
        3 => {
            let cyc = (dt % 7_000) as f32 / 7_000.0;
            let dir = if cyc < 0.01 && inp.flip_dir_type3 != 0 {
                -1.0
            } else {
                1.0
            };
            let (s1, c1) = (((dir * cyc) * 2.0) * PI).sin_cos();
            if has_owner {
                (
                    cyc * c1 * half_h + ax,
                    c1 * inp.particle_v + ay + 2.0,
                    cyc * s1 * half_h + az,
                )
            } else {
                (c1 * half_h + ax, c1 * inp.particle_v * 0.5 + ay, s1 * half_h + az)
            }
        }
        _ => {
            let s1 = ((prog * PI) * inp.circle_speed).sin();
            let s2 = (((prog * 6.0) * PI) * inp.circle_speed).sin();
            (
                prog * half_h + ax,
                s2 * inp.particle_v + ay + if has_owner { 1.5 } else { 0.0 },
                s1 * half_h + az,
            )
        }
    };
    let anim_off = ((inp.particle_h * 10.0 + inp.particle_v * 100.0 + (5 * inp.motion_type) as f32).max(0.0)) as u32;
    ButterflyStepOutput {
        pos_x,
        height,
        pos_y,
        skin_anim_time_ms: inp.server_time_ms.wrapping_add(anim_off),
    }
}

/// Steps one `TMFish::FrameMove` swim trajectory (`motion_type 0..=2`).
#[must_use]
pub fn step_fish(inp: &FishStepInput) -> FishStepOutput {
    let offset = ((inp.particle_h * 12.0
        + inp.circle_speed * 12.0
        + (20 * (inp.phase_seed % 100)) as f32
        + (10 * i32::from(inp.mesh0)) as f32
        + inp.scale * 10.0
        + (5 * inp.motion_type) as f32)
        .max(0.0)) as u32;
    let t_mod = offset.wrapping_add(inp.server_time_ms).wrapping_sub(inp.start_time_ms) % 40_000;
    let prog = (((t_mod as f32 / 40_000.0) * PI) * 2.0).sin();
    let phase = (offset as f32) * 0.05;
    let (pos_x, pos_y) = match inp.motion_type {
        0 => (
            (prog * inp.particle_h) * 0.4 + inp.start_xyz[0],
            (((prog * PI) * inp.circle_speed + phase).sin() * inp.particle_h) * 0.3 + inp.start_xyz[2],
        ),
        1 => (
            ((((prog * PI) * inp.circle_speed + phase).cos()) * inp.particle_h) * 0.4 + inp.start_xyz[0],
            (prog * inp.particle_h) * 0.3 + inp.start_xyz[2],
        ),
        _ => {
            let (s, c) = ((prog * 2.0) * PI + phase).sin_cos();
            (
                (c * inp.particle_h) * 0.1 + inp.start_xyz[0],
                (s * inp.particle_h) * 0.1 + inp.start_xyz[2],
            )
        }
    };
    FishStepOutput {
        pos_x,
        pos_y,
        angle_rad: pos_x.atan2(pos_y),
        skin_anim_time_ms: offset.wrapping_add(inp.server_time_ms),
    }
}

/// Steps `TMCannon::FrameMove` 500 ms barrel recoil, dimensions, and siege auto-fire cadence.
#[must_use]
pub fn step_cannon_recoil(inp: &CannonStepInput) -> CannonStepOutput {
    let (ch, cl) = if inp.obj_type == 1607 { (1.0, 1.2) } else { (1.9, 1.0) };
    let term = inp.server_time_ms.wrapping_sub(inp.last_fire_time_ms);
    let pos_xy = if term < 500 {
        let local = ((term as f32 / 500.0) * PI).sin() * 0.3;
        [
            inp.base_pos_xy[0] - inp.cos_f * local,
            inp.sin_f * local + inp.base_pos_xy[1],
        ]
    } else {
        inp.cur_pos_xy
    };
    let can_consider = (inp.fire_flag != 0 || inp.castle_war2 != 0) && (inp.fire_flag != 0 || inp.auto_fire != 0);
    let rand_bit = ((inp.base_pos_xy[1].max(0.0) as u32) % 3) % 2;
    let cooldown = 500 * rand_bit + 5_000 * u32::from(inp.auto_fire);
    let should_fire = can_consider && term > cooldown;
    CannonStepOutput {
        pos_xy,
        muzzle_offset_xyz: [inp.cos_f * cl, ch, -inp.sin_f * cl],
        cannon_height: ch,
        cannon_len: cl,
        should_fire: u8::from(should_fire),
        clear_fire_flag: u8::from(inp.fire_flag == 1),
        reserved: [0; 2],
    }
}
