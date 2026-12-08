//! Deterministic 100-seed A/B parity & 4-stage benchmark workload runner exercising terrain chunks,
//! `Field*.dat` ground objects, day/night sky cycles, 1D-separable water grids, and rain/snow SoA.

use crate::field_objects::{
    blend_lamp_ground_color, is_alpha_object, is_tree_object, parse_field_objects, parse_field_objects_soa,
    resolve_house_type,
};
use crate::ground_pick_batch::{
    GroundPickInput, TileVisWindowInput, compute_minimap_uv_window, compute_tile_vis_window, pick_ground_ray_scalar,
    pick_ground_ray_soa,
};
use crate::sky_cycle::{SCENE_TYPE_FIELD, SkyFrameInput, compute_sun_flare_quad, evaluate_sky_frame};
use crate::structures_soa::{STRUCTURE_BATCH_LEN, compute_windmill_angle};
use crate::weather_soa::{
    RAIN_PARTICLE_COUNT, RainSplashSpawn, RainStepParams, SEA_PI_F32, SNOW_PARTICLE_COUNT, SnowStepParams,
    compute_snow_diffuse, init_sea_grid_vertices, is_roof_blocked, step_sea_vertices_scalar, step_sea_vertices_soa,
};
pub use crate::workload_corpus::{WorldWorkloadCorpus, WorldWorkspaceArena};

/// Deterministic 32-bit LCG (`Numerical Recipes` constants) for reproducible seed generation.
#[derive(Clone, Copy, Debug)]
pub struct WorldLcg(pub u32);

impl WorldLcg {
    /// Advances the LCG state and returns a pseudo-random `u32`.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        self.0 >> 8
    }
}

/// 64-bit FNV-1a digest accumulator for bit-exact differential A/B parity verification.
#[derive(Clone, Copy, Debug)]
pub struct Fnv1a64(pub u64);

impl Default for Fnv1a64 {
    fn default() -> Self {
        Self(14_695_981_039_346_656_037)
    }
}

impl Fnv1a64 {
    #[inline]
    pub fn bytes(&mut self, data: &[u8]) {
        for &b in data {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(1_099_511_628_211);
        }
    }
    #[inline]
    pub fn u32(&mut self, v: u32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn i32(&mut self, v: i32) {
        self.bytes(&v.to_le_bytes());
    }
    #[inline]
    pub fn f32_bits(&mut self, v: f32) {
        self.u32(v.to_bits());
    }
}

fn step_snow_scalar(
    pos: &mut [[f32; 3]; SNOW_PARTICLE_COUNT],
    spd: &[f32; SNOW_PARTICLE_COUNT],
    params: &SnowStepParams,
    rands: &[u32],
) {
    let elapsed = (params.server_time.wrapping_sub(params.old_server_time) as i32 as f32) * 0.02;
    let mut r_idx = 0_usize;
    for (i, (p, &s)) in pos.iter_mut().zip(spd.iter()).enumerate() {
        let f_sin = (((((i as f32) * 2.0) / 200.0) * SEA_PI_F32) * 2.0).sin();
        if p[1] > params.cam_height {
            p[1] -= s * elapsed;
            p[0] += f_sin * 0.01;
        } else if params.can_respawn {
            let ry = rands.get(r_idx).copied().unwrap_or(0);
            let rx = rands.get(r_idx + 1).copied().unwrap_or(0);
            let rz = rands.get(r_idx + 2).copied().unwrap_or(0);
            r_idx += 3;
            p[1] = (params.cam_height + 7.0) + ((ry % 10) as f32) * 0.5;
            p[0] = (4.0 - ((rx % 32) as f32) / 3.0) + params.cam_x;
            p[2] = (4.0 - ((rz % 32) as f32) / 3.0) + params.cam_y;
        }
    }
}

/// Executes one deterministic seed across all Wave 4 + Wave 8 `tmclient-world` kernels.
pub fn run_seed(
    seed: u32,
    corpus: &WorldWorkloadCorpus,
    arena: &mut WorldWorkspaceArena,
    scalar_mode: bool,
) -> (u64, f64) {
    let mut rng = WorldLcg(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
    let mut hash = Fnv1a64::default();
    let mut fsum = 0.0_f64;

    // 1. Terrain height, mask, color & tile-type queries
    let c_idx = (seed as usize) % corpus.ground_soa.len();
    let [ox, oy] = corpus.ground_soa[c_idx].offset;
    for _ in 0..256 {
        let pos = [
            ox + (rng.next_u32() % 1270) as f32 * 0.1,
            oy + (rng.next_u32() % 1270) as f32 * 0.1,
        ];
        if scalar_mode {
            let g = &corpus.ground_scalar[c_idx];
            fsum += f64::from(g.get_height(pos)) + f64::from(g.get_color(pos).r);
            hash.i32(g.get_mask(pos));
            hash.i32(g.get_tile_type(pos, false));
        } else {
            let g = &corpus.ground_soa[c_idx];
            fsum += f64::from(g.get_height(pos)) + f64::from(g.get_color(pos).r);
            hash.i32(g.get_mask(pos));
            hash.i32(g.get_tile_type(pos, false));
        }
    }

    // 2. Field*.dat decoding, checksum & spatial classification
    let ([cx, cy], dat) = &corpus.dat_blobs[(seed as usize) % corpus.dat_blobs.len()];
    let off = [(*cx as f32) * 128.0, (*cy as f32) * 128.0];
    if scalar_mode {
        let parsed = parse_field_objects(dat, off);
        hash.i32(parsed.raw_checksum);
        for r in &parsed.records {
            hash.u32(r.spatial_key ^ (u32::from(is_tree_object(r.obj_type)) << 1));
            hash.i32(i32::from(resolve_house_type(r.obj_type).unwrap_or(-1)) + i32::from(is_alpha_object(r.obj_type)));
            if let Some((gc, sc)) = blend_lamp_ground_color(r.obj_type, [0.5, 0.5, 0.5, 1.0]) {
                hash.u32(gc ^ sc);
            }
            fsum += f64::from(r.scale_h + r.scale_v);
        }
    } else {
        parse_field_objects_soa(dat, off, &mut arena.obj_soa);
        hash.i32(arena.obj_soa.raw_checksum);
        for (((&t, &key), &sh), &sv) in arena
            .obj_soa
            .obj_types
            .iter()
            .zip(&arena.obj_soa.spatial_keys)
            .zip(&arena.obj_soa.scale_h)
            .zip(&arena.obj_soa.scale_v)
        {
            hash.u32(key ^ (u32::from(is_tree_object(t)) << 1));
            hash.i32(i32::from(resolve_house_type(t).unwrap_or(-1)) + i32::from(is_alpha_object(t)));
            if let Some((gc, sc)) = blend_lamp_ground_color(t, [0.5, 0.5, 0.5, 1.0]) {
                hash.u32(gc ^ sc);
            }
            fsum += f64::from(sh + sv);
        }
    }

    // 3. Sky cycle & sun flare progression
    for step in 0..16_u32 {
        let out = evaluate_sky_frame(&SkyFrameInput {
            state: 10 + ((seed + step) % 4) as i32,
            tex_index: 67 + ((seed + step) % 4) as i32,
            mesh_tex0: 67 + (seed % 4) as i32,
            mesh_tex1: 1,
            scale: 0.5,
            start_time: 1000,
            change_time: 2000,
            server_time: 1000 + step * 150,
            dungeon: ((seed + step) % 6) as i32,
            scene_type: SCENE_TYPE_FIELD,
            focus_pos: [2100.0 + (step as f32) * 64.0, 2800.0],
            cam_vertical_angle: -0.6 + (step as f32) * 0.05,
            cam_sight_length: 12.0,
            cam_in_water: step % 5 == 0,
            ..SkyFrameInput::default()
        });
        hash.u32(out.clear_color ^ out.vertex_diffuse);
        fsum += f64::from(out.fog_start + out.fog_end + out.light_rgba[0]);
        let fq = compute_sun_flare_quad((step % 12) as usize, 1.0, [1024, 768], [320.0, 200.0], out.sun_def_size);
        fsum += f64::from(fq.center[0] + fq.half_extent);
    }

    // 4. Water grid wave & UV oscillation
    init_sea_grid_vertices(64, 56, &mut arena.sea_verts);
    for step in 0..16_u32 {
        let px = if step % 3 == 0 { 28.0 * 128.0 + 16.0 } else { 2100.0 };
        let py = if step % 3 == 0 { 22.0 * 128.0 + 16.0 } else { 2100.0 };
        let (dng, t) = ((step % 4) as i32, 500 + step * 375 + seed * 97);
        if scalar_mode {
            step_sea_vertices_scalar(64, 56, [px, py], dng, t, &mut arena.sea_verts);
        } else {
            step_sea_vertices_soa(64, 56, [px, py], dng, t, &mut arena.sea_verts);
        }
    }
    for v in arena.sea_verts.iter().step_by(37) {
        hash.f32_bits(v.y);
        hash.f32_bits(v.tu1 + v.tv1 + v.tu2 + v.tv2);
    }

    // 5. Rain (50) & Snow (200) particle stepping + roof visibility & diffuse fade
    for slot in &mut arena.rand_buf {
        *slot = rng.next_u32();
    }
    arena.rain_soa.init_from_rands(&arena.rand_buf[..200]);
    arena.snow_soa.init_from_rands(&arena.rand_buf[200..1000]);
    let mut snow_aos = [[0.0_f32; 3]; SNOW_PARTICLE_COUNT];
    let mut snow_spd = [0.0_f32; SNOW_PARTICLE_COUNT];
    if scalar_mode {
        for (((dst, &x), (&y, &z)), (ds, &s)) in snow_aos
            .iter_mut()
            .zip(&arena.snow_soa.x)
            .zip(arena.snow_soa.y.iter().zip(&arena.snow_soa.z))
            .zip(snow_spd.iter_mut().zip(&arena.snow_soa.speed))
        {
            *dst = [x, y, z];
            *ds = s;
        }
    }

    let mut splashes = [RainSplashSpawn::default(); RAIN_PARTICLE_COUNT];
    for frame in 0..20_u32 {
        for slot in &mut arena.rand_buf[..650] {
            *slot = rng.next_u32();
        }
        let (t0, t1) = (frame * 50, frame * 50 + 50);
        let (sc, _) = arena.rain_soa.step_batch(
            &RainStepParams {
                server_time: t1,
                old_server_time: t0,
                cam_x: 2100.0,
                cam_y: 2100.0,
                cam_height: 2.0,
                has_focused_obj: true,
            },
            Some(&corpus.attr_map),
            &arena.rand_buf[..150],
            &mut splashes,
        );
        hash.u32(sc as u32);
        let sp = SnowStepParams {
            server_time: t1,
            old_server_time: t0,
            cam_x: 2100.0,
            cam_y: 2100.0,
            cam_height: 2.0,
            can_respawn: true,
        };
        if scalar_mode {
            step_snow_scalar(&mut snow_aos, &snow_spd, &sp, &arena.rand_buf[150..650]);
        } else {
            arena.snow_soa.step_batch(&sp, &arena.rand_buf[150..650]);
        }
    }

    if scalar_mode {
        for p in &snow_aos {
            hash.f32_bits(p[0]);
            hash.f32_bits(p[1]);
            hash.u32(if is_roof_blocked(&corpus.attr_map, p[0], p[2]) {
                0
            } else {
                compute_snow_diffuse(p[1], 2.0)
            });
        }
    } else {
        let (mut vis, mut diff) = ([0u8; SNOW_PARTICLE_COUNT], [0u32; SNOW_PARTICLE_COUNT]);
        arena
            .snow_soa
            .prepare_render(2.0, Some(&corpus.attr_map), &mut vis, &mut diff);
        for ((&x, &y), &d) in arena.snow_soa.x.iter().zip(&arena.snow_soa.y).zip(&diff) {
            hash.f32_bits(x);
            hash.f32_bits(y);
            hash.u32(d);
        }
    }

    // 6. Wave 14: 3D terrain ray-pick (1m + 2m clamped), minimap/vis window & 128-structure batch
    let mut pick_rng = WorldLcg(seed.wrapping_mul(747_796_405).wrapping_add(2_891_336_453));
    let win = compute_tile_vis_window(&TileVisWindowInput {
        cam_pos_xz: [ox + 64.0, oy + 64.0],
        offset_xy: [ox, oy],
        vertical_angle: -0.45,
        horizon_angle: 0.75,
        sight_length: 14.0,
        dungeon: 0,
        scene_type: SCENE_TYPE_FIELD,
    });
    let mm = compute_minimap_uv_window([ox + 64.0, oy + 64.0], [ox, oy], [256, 256], 0.6);
    hash.i32((win.quad_max_x as i32) ^ (win.quad_max_y as i32) ^ mm.start_x ^ mm.start_y);
    for _ in 0..32 {
        let fx = ox + (pick_rng.next_u32() % 1200) as f32 * 0.1 + 4.0;
        let fz = oy + (pick_rng.next_u32() % 1200) as f32 * 0.1 + 4.0;
        let pinp = GroundPickInput {
            ray_orig: [fx - 6.0, 35.0, fz - 6.0],
            ray_dir: [6.0, -34.0, 6.0],
            cam_focus_xz: [fx, fz],
            offset_xy: [ox, oy],
            vertical_angle: -0.5,
            sight_length: 15.0,
            auto_run: false,
            prev_pick_pos: [0.0, -10000.0, 0.0],
        };
        let (hit, ok) = if scalar_mode {
            let g = &corpus.ground_scalar[c_idx];
            pick_ground_ray_scalar(&pinp, &g.tiles, &g.mask_data)
        } else {
            let g = &corpus.ground_soa[c_idx];
            pick_ground_ray_soa(&pinp, &g.heights.0, &g.mask_data)
        };
        hash.i32(i32::from(ok));
        fsum += f64::from(hit[0] + hit[1] + hit[2]);
    }
    if scalar_mode {
        for i in 0..STRUCTURE_BATCH_LEN {
            let st = 1000_u32
                .wrapping_add(seed.wrapping_mul(131))
                .wrapping_add((i as u32) * 17);
            let hx = ((i * 7) % 100) as f32;
            let hy = ((i * 11) % 100) as f32;
            let rf = (50.0 - hx).abs() < 6.0 && (50.0 - hy).abs() < 6.0;
            let wm = compute_windmill_angle(st);
            let el = st.wrapping_sub(900);
            let ga = if el > 1000 {
                core::f32::consts::FRAC_PI_2
            } else {
                ((el as f32) * 0.001) * core::f32::consts::PI * 0.5
            };
            let sb = ((st as f32) * 0.002 + (i as f32) * 0.25).sin() * 0.15;
            hash.i32(i32::from(rf));
            fsum += f64::from(wm + ga + sb);
        }
    } else {
        arena.struct_soa.step_batch(seed, [50.0, 50.0]);
        for (((&rf, &wm), &ga), &sb) in arena
            .struct_soa
            .roof_fade
            .iter()
            .zip(&arena.struct_soa.windmill_angles)
            .zip(&arena.struct_soa.gate_angles)
            .zip(&arena.struct_soa.ship_bobs)
        {
            hash.i32(i32::from(rf));
            fsum += f64::from(wm + ga + sb);
        }
    }
    (hash.0, fsum)
}
