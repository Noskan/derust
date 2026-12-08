//! C ABI FFI bridge (`tmclient_world_sea_*`, `tmclient_world_rain_*`, `tmclient_world_snow_*`)
//! for Wave 8 Frente A Struct-of-Arrays water, rain, and snow engines (`TMSea`, `TMRain`, `TMSnow`).

use core::mem::size_of;
use std::slice;

use tmclient_world::{
    ATTR_MAP_BYTES, RAIN_PARTICLE_COUNT, RainSoA, RainSplashSpawn, RainStepParams, SNOW_PARTICLE_COUNT, SeaRect,
    SeaVertexAoS, SnowSoA, SnowStepParams, compute_rain_splash_y, init_sea_grid_indices, init_sea_grid_vertices,
    is_fog_sea_zone, sea_wave_height_at, step_sea_vertices_soa,
};

/// C-compatible rain drop ground splash spawn (`8` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TmRainSplashC {
    pub world_x: f32,
    pub world_z: f32,
}

/// C-compatible frame parameters for `TMRain::FrameMove` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmRainStepParamsC {
    pub server_time: u32,
    pub old_server_time: u32,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_height: f32,
    pub has_focused_obj: i32,
}

/// C-compatible frame parameters for `TMSnow::FrameMove` (`24` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TmSnowStepParamsC {
    pub server_time: u32,
    pub old_server_time: u32,
    pub cam_x: f32,
    pub cam_y: f32,
    pub cam_height: f32,
    pub can_respawn: i32,
}

const _: () = {
    assert!(size_of::<SeaVertexAoS>() == 32 && size_of::<TmRainSplashC>() == 8);
    assert!(size_of::<TmRainStepParamsC>() == 24 && size_of::<TmSnowStepParamsC>() == 24);
};

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_sea_is_fog_zone(pos_x: f32, pos_y: f32) -> i32 {
    i32::from(is_fog_sea_zone(pos_x, pos_y))
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_sea_wave_height(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    fx: f32,
    fy: f32,
    server_time: u32,
) -> f32 {
    sea_wave_height_at(
        SeaRect {
            left,
            top,
            right,
            bottom,
            height: 0.0,
            wave_delta: 0.0,
        },
        fx,
        fy,
        server_time,
    )
}

/// # Safety
/// `out_verts` (`vert_cap`) and `out_indices` (`idx_cap`) must be valid mutable slices.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_sea_init_mesh(
    grid_x: i32,
    grid_y: i32,
    out_verts: *mut SeaVertexAoS,
    vert_cap: usize,
    out_indices: *mut u16,
    idx_cap: usize,
) -> i32 {
    if out_verts.is_null() || out_indices.is_null() || vert_cap == 0 || idx_cap == 0 {
        return 0;
    }
    let vc = init_sea_grid_vertices(grid_x, grid_y, unsafe {
        slice::from_raw_parts_mut(out_verts, vert_cap)
    });
    let ic = init_sea_grid_indices(grid_x, grid_y, unsafe {
        slice::from_raw_parts_mut(out_indices, idx_cap)
    });
    i32::from(vc > 0 && ic > 0)
}

/// # Safety
/// `inout_verts` must reference `vert_cap` mutable [`SeaVertexAoS`] (`RDLVERTEX2`) vertices.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn tmclient_world_sea_step_vertices(
    grid_x: i32,
    grid_y: i32,
    pos_x: f32,
    pos_y: f32,
    dungeon: i32,
    server_time: u32,
    inout_verts: *mut SeaVertexAoS,
    vert_cap: usize,
) -> i32 {
    if inout_verts.is_null() || vert_cap == 0 {
        return 0;
    }
    let vs = unsafe { slice::from_raw_parts_mut(inout_verts, vert_cap) };
    step_sea_vertices_soa(grid_x, grid_y, [pos_x, pos_y], dungeon, server_time, vs) as i32
}

fn unpack_soa<const N: usize>(pos_xyz: &[f32], x: &mut [f32; N], y: &mut [f32; N], z: &mut [f32; N]) {
    for (((dx, dy), dz), tri) in x.iter_mut().zip(y).zip(z).zip(pos_xyz.as_chunks::<3>().0) {
        (*dx, *dy, *dz) = (tri[0], tri[1], tri[2]);
    }
}

fn pack_soa<const N: usize>(pos_xyz: &mut [f32], x: &[f32; N], y: &[f32; N], z: &[f32; N]) {
    for (tri, ((&sx, &sy), &sz)) in pos_xyz.as_chunks_mut::<3>().0.iter_mut().zip(x.iter().zip(y).zip(z)) {
        *tri = [sx, sy, sz];
    }
}

/// # Safety
/// `out_pos_xyz50` (`150` `f32`s), `out_speed50` (`50` `f32`s), and `rands200` (`200` `u32`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_rain_init(
    out_pos_xyz50: *mut f32,
    out_speed50: *mut f32,
    rands200: *const u32,
) -> i32 {
    if out_pos_xyz50.is_null() || out_speed50.is_null() || rands200.is_null() {
        return 0;
    }
    let mut soa = RainSoA::default();
    soa.init_from_rands(unsafe { slice::from_raw_parts(rands200, RAIN_PARTICLE_COUNT * 4) });
    pack_soa(
        unsafe { slice::from_raw_parts_mut(out_pos_xyz50, RAIN_PARTICLE_COUNT * 3) },
        &soa.x,
        &soa.y,
        &soa.z,
    );
    unsafe { slice::from_raw_parts_mut(out_speed50, RAIN_PARTICLE_COUNT) }.copy_from_slice(&soa.speed);
    1
}

/// # Safety
/// All non-null pointers must match documented `TMRain` buffer lengths (`150`, `50`, `1,048,576`, `rand_len`).
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn tmclient_world_rain_step(
    inout_pos_xyz50: *mut f32,
    speed50: *const f32,
    params: *const TmRainStepParamsC,
    attr_1024x1024: *const u8,
    rand_pool: *const u32,
    rand_len: usize,
    out_splashes: *mut TmRainSplashC,
    splash_cap: usize,
) -> i32 {
    let Some(p) = (unsafe { params.as_ref() }) else {
        return -1;
    };
    if inout_pos_xyz50.is_null() || speed50.is_null() || (rand_len > 0 && rand_pool.is_null()) {
        return -1;
    }
    let pos_slice = unsafe { slice::from_raw_parts_mut(inout_pos_xyz50, RAIN_PARTICLE_COUNT * 3) };
    let mut soa = RainSoA::default();
    unpack_soa(pos_slice, &mut soa.x, &mut soa.y, &mut soa.z);
    soa.speed
        .copy_from_slice(unsafe { slice::from_raw_parts(speed50, RAIN_PARTICLE_COUNT) });
    let attr = (!attr_1024x1024.is_null()).then(|| unsafe { slice::from_raw_parts(attr_1024x1024, ATTR_MAP_BYTES) });
    let rands = if rand_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(rand_pool, rand_len) }
    };
    let mut tmp = [RainSplashSpawn::default(); RAIN_PARTICLE_COUNT];
    let rp = RainStepParams {
        server_time: p.server_time,
        old_server_time: p.old_server_time,
        cam_x: p.cam_x,
        cam_y: p.cam_y,
        cam_height: p.cam_height,
        has_focused_obj: p.has_focused_obj != 0,
    };
    let (cnt, _) = soa.step_batch(&rp, attr, rands, &mut tmp);
    pack_soa(pos_slice, &soa.x, &soa.y, &soa.z);
    let write_cnt = if out_splashes.is_null() { 0 } else { cnt.min(splash_cap) };
    if write_cnt > 0 {
        for (d, s) in unsafe { slice::from_raw_parts_mut(out_splashes, write_cnt) }
            .iter_mut()
            .zip(&tmp[..write_cnt])
        {
            *d = TmRainSplashC {
                world_x: s.world_x,
                world_z: s.world_z,
            };
        }
    }
    write_cnt as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn tmclient_world_rain_splash_y(ground_mask: i32, in_water: i32, water_height: f32) -> f32 {
    compute_rain_splash_y(ground_mask, (in_water == 1).then_some(water_height))
}

/// # Safety
/// `pos_xyz50` (`150` `f32`s) and `out_vis50` (`50` `u8`s) must be valid; `attr_1024x1024` null or `1,048,576` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_rain_eval_visibility(
    pos_xyz50: *const f32,
    cam_x: f32,
    cam_y: f32,
    attr_1024x1024: *const u8,
    out_vis50: *mut u8,
) -> i32 {
    if pos_xyz50.is_null() || out_vis50.is_null() {
        return 0;
    }
    let mut soa = RainSoA::default();
    unpack_soa(
        unsafe { slice::from_raw_parts(pos_xyz50, RAIN_PARTICLE_COUNT * 3) },
        &mut soa.x,
        &mut soa.y,
        &mut soa.z,
    );
    let attr = (!attr_1024x1024.is_null()).then(|| unsafe { slice::from_raw_parts(attr_1024x1024, ATTR_MAP_BYTES) });
    let mut vis = [0u8; RAIN_PARTICLE_COUNT];
    soa.eval_visibility([cam_x, cam_y], attr, &mut vis);
    unsafe { slice::from_raw_parts_mut(out_vis50, RAIN_PARTICLE_COUNT) }.copy_from_slice(&vis);
    1
}

/// # Safety
/// `out_pos_xyz200` (`600` `f32`s), `out_speed200` (`200` `f32`s), and `rands800` (`800` `u32`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_snow_init(
    out_pos_xyz200: *mut f32,
    out_speed200: *mut f32,
    rands800: *const u32,
) -> i32 {
    if out_pos_xyz200.is_null() || out_speed200.is_null() || rands800.is_null() {
        return 0;
    }
    let mut soa = SnowSoA::new();
    soa.init_from_rands(unsafe { slice::from_raw_parts(rands800, SNOW_PARTICLE_COUNT * 4) });
    pack_soa(
        unsafe { slice::from_raw_parts_mut(out_pos_xyz200, SNOW_PARTICLE_COUNT * 3) },
        &soa.x,
        &soa.y,
        &soa.z,
    );
    unsafe { slice::from_raw_parts_mut(out_speed200, SNOW_PARTICLE_COUNT) }.copy_from_slice(&soa.speed);
    1
}

/// # Safety
/// `inout_pos_xyz200` (`600` `f32`s), `speed200` (`200` `f32`s), `params`, and `rand_pool` (`rand_len`) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_snow_step(
    inout_pos_xyz200: *mut f32,
    speed200: *const f32,
    params: *const TmSnowStepParamsC,
    rand_pool: *const u32,
    rand_len: usize,
) -> i32 {
    let Some(p) = (unsafe { params.as_ref() }) else {
        return -1;
    };
    if inout_pos_xyz200.is_null() || speed200.is_null() || (rand_len > 0 && rand_pool.is_null()) {
        return -1;
    }
    let pos_slice = unsafe { slice::from_raw_parts_mut(inout_pos_xyz200, SNOW_PARTICLE_COUNT * 3) };
    let mut soa = SnowSoA::new();
    unpack_soa(pos_slice, &mut soa.x, &mut soa.y, &mut soa.z);
    soa.speed
        .copy_from_slice(unsafe { slice::from_raw_parts(speed200, SNOW_PARTICLE_COUNT) });
    let rands = if rand_len == 0 {
        &[]
    } else {
        unsafe { slice::from_raw_parts(rand_pool, rand_len) }
    };
    let sp = SnowStepParams {
        server_time: p.server_time,
        old_server_time: p.old_server_time,
        cam_x: p.cam_x,
        cam_y: p.cam_y,
        cam_height: p.cam_height,
        can_respawn: p.can_respawn != 0,
    };
    let used = soa.step_batch(&sp, rands);
    pack_soa(pos_slice, &soa.x, &soa.y, &soa.z);
    used as i32
}

/// # Safety
/// `pos_xyz200` (`600` `f32`s), `out_vis200` (`200` `u8`s), and `out_diffuse200` (`200` `u32`s) must be valid.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tmclient_world_snow_prepare_render(
    pos_xyz200: *const f32,
    cam_height: f32,
    attr_1024x1024: *const u8,
    out_vis200: *mut u8,
    out_diffuse200: *mut u32,
) -> i32 {
    if pos_xyz200.is_null() || out_vis200.is_null() || out_diffuse200.is_null() {
        return 0;
    }
    let mut soa = SnowSoA::new();
    unpack_soa(
        unsafe { slice::from_raw_parts(pos_xyz200, SNOW_PARTICLE_COUNT * 3) },
        &mut soa.x,
        &mut soa.y,
        &mut soa.z,
    );
    let attr = (!attr_1024x1024.is_null()).then(|| unsafe { slice::from_raw_parts(attr_1024x1024, ATTR_MAP_BYTES) });
    let (mut vis, mut diff) = ([0u8; SNOW_PARTICLE_COUNT], [0u32; SNOW_PARTICLE_COUNT]);
    soa.prepare_render(cam_height, attr, &mut vis, &mut diff);
    unsafe { slice::from_raw_parts_mut(out_vis200, SNOW_PARTICLE_COUNT) }.copy_from_slice(&vis);
    unsafe { slice::from_raw_parts_mut(out_diffuse200, SNOW_PARTICLE_COUNT) }.copy_from_slice(&diff);
    1
}
