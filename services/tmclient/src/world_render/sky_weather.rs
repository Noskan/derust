//! 3D sky cycle, sun/moon/star celestial dome, animated `TMSea` water mesh quads,
//! and `TMRain` / `TMSnow` `FVF 322` (`WeatherVertex3D`) particle batch engine.

use crate::{gpu::argb_to_rgba_f32, world_render::msa_gpu::MsaVertexGpu};
use bytemuck::{Pod, Zeroable};
use tmclient_world::{
    MOON_BASE_OFFSET, RAIN_PARTICLE_COUNT, RainSoA, RainSplashSpawn, RainStepParams, SCENE_TYPE_FIELD,
    SCENE_TYPE_SELECT_SERVER, SKY_BASE_TEXTURE_INDEX, SKY_CLEAR_RGB, SKY_LIGHT_VAL, SNOW_PARTICLE_COUNT,
    STAR_COLOR_PALETTE, SUN_FLARE_SPECS, SeaVertexAoS, SkyFrameInput, SkyFrameOutput, SnowSoA, SnowStepParams,
    SunFlareQuad, compute_rain_splash_y, compute_star_dome_y, compute_sun_direction, compute_sun_flare_quad,
    evaluate_sky_frame, evaluate_sun_occlusion_and_alpha as eval_sun, init_sea_grid_indices, init_sea_grid_vertices,
    resolve_weather_transition, step_sea_vertices_soa,
};

/// Effect texture slot index for `TMRain` drops (`EffectTextureList[9]`).
pub const RAIN_EFFECT_TEXTURE_INDEX: u32 = 9;
/// Effect texture slot index for `TMSnow` flakes (`EffectTextureList[2]`).
pub const SNOW_EFFECT_TEXTURE_INDEX: u32 = 2;

/// Exact 24-byte `FVF 322` (`RDLVERTEX`) POD world-space vertex emitted for sea, rain, snow, and stars.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Pod, Zeroable)]
pub struct WeatherVertex3D {
    pub pos: [f32; 3],
    pub color_argb: u32,
    pub uv: [f32; 2],
}

impl WeatherVertex3D {
    /// Expands this 24-byte `FVF 322` vertex into a 56-byte [`MsaVertexGpu`] for `StaticMsaPipeline`.
    pub fn to_msa_vertex_gpu(self) -> MsaVertexGpu {
        let color_rgba = argb_to_rgba_f32(self.color_argb);
        #[rustfmt::skip]
        let v = MsaVertexGpu { pos: self.pos, normal: [0.0, 1.0, 0.0], uv1: self.uv, uv2: self.uv, color_rgba };
        v
    }
}

/// Animated water surface grid (`TMSea`) backed by [`step_sea_vertices_soa`].
#[derive(Debug, Clone)]
#[rustfmt::skip]
pub struct SeaSurfacePatch {
    pub origin_xyz: [f32; 3], pub grid_x: i32, pub grid_y: i32, pub diffuse_argb: u32,
    verts: Vec<SeaVertexAoS>, indices_u16: Vec<u16>,
}

impl SeaSurfacePatch {
    /// Creates an initialized `(grid_x + 1) * (grid_y + 1)` sea patch centered at `origin_xyz`.
    pub fn new(origin_xyz: [f32; 3], grid_x: i32, grid_y: i32, diffuse_argb: u32) -> Self {
        let (gx, gy) = (grid_x.max(1), grid_y.max(1));
        let mut verts = vec![SeaVertexAoS::default(); ((gx + 1) * (gy + 1)) as usize];
        let mut indices_u16 = vec![0_u16; (gx * gy * 6) as usize];
        let _ = (
            init_sea_grid_vertices(gx, gy, &mut verts),
            init_sea_grid_indices(gx, gy, &mut indices_u16),
        );
        #[rustfmt::skip]
        let p = Self { origin_xyz, grid_x: gx, grid_y: gy, diffuse_argb, verts, indices_u16 };
        p
    }

    /// Raw stepped [`SeaVertexAoS`] slice (carrying dual `tu1,tv1` and `tu2,tv2` UVs).
    #[rustfmt::skip]
    pub fn raw_vertices(&self) -> &[SeaVertexAoS] { &self.verts }

    /// Expands stepped dual-UV water vertices into [`MsaVertexGpu`] triangles for `StaticMsaPipeline`.
    pub fn build_msa_triangle_vertices(&self) -> Vec<MsaVertexGpu> {
        let ([ox, oy, oz], color_rgba) = (self.origin_xyz, argb_to_rgba_f32(self.diffuse_argb));
        #[rustfmt::skip]
        let mk = |v: &SeaVertexAoS| MsaVertexGpu { pos: [ox + v.x, oy + v.y, oz + v.z], normal: [0.0, 1.0, 0.0], uv1: [v.tu1, v.tv1], uv2: [v.tu2, v.tv2], color_rgba };
        self.indices_u16
            .iter()
            .filter_map(|&i| self.verts.get(i as usize))
            .map(mk)
            .collect()
    }
}

/// Per-frame sky, camera, and viewport inputs for [`SkyAndWeather3D::step_frame`].
#[derive(Debug, Clone, Copy)]
#[rustfmt::skip]
pub struct WeatherStepInput {
    pub server_time_ms: u32, pub dungeon_zone: i32, pub scene_type: i32,
    pub focus_pos: [f32; 2], pub focus_height: f32, pub has_focused_obj: bool,
    pub camera_pos: [f32; 3], pub camera_right: [f32; 3], pub camera_up: [f32; 3],
    pub cam_vertical_angle: f32, pub cam_sight_length: f32, pub cam_in_water: bool,
    pub sun_screen_proj: [f32; 3], pub viewport_wh: [u32; 2],
}

impl Default for WeatherStepInput {
    fn default() -> Self {
        #[rustfmt::skip]
        let inp = Self {
            server_time_ms: 0, dungeon_zone: 0, scene_type: SCENE_TYPE_FIELD,
            focus_pos: [2100.0, 2100.0], focus_height: 0.0, has_focused_obj: true,
            camera_pos: [2100.0, 12.0, 2090.0], camera_right: [1.0, 0.0, 0.0], camera_up: [0.0, 1.0, 0.0],
            cam_vertical_angle: -0.6, cam_sight_length: 18.0, cam_in_water: false,
            sun_screen_proj: [400.0, 120.0, 0.5], viewport_wh: [800, 600],
        };
        inp
    }
}

/// Complete sky lighting, fog, celestial billboards, and `FVF 322` weather batches for one frame.
#[derive(Debug)]
#[rustfmt::skip]
pub struct WeatherBatches3D {
    pub sky: SkyFrameOutput, pub clear_rgba: [f32; 4], pub sun_direction: [f32; 3],
    pub sun_flares: Vec<SunFlareQuad>, pub moon_billboard: Option<([f32; 3], u32)>,
    pub star_vertices: Vec<WeatherVertex3D>, pub sea_vertices: Vec<WeatherVertex3D>,
    pub rain_vertices: Vec<WeatherVertex3D>, pub rain_splashes: Vec<[f32; 3]>, pub snow_vertices: Vec<WeatherVertex3D>,
}

/// Stateful 3D sky cycle (`TMSky`/`TMSun`), water (`TMSea`), rain (`TMRain`), and snow (`TMSnow`) engine.
#[derive(Debug)]
#[rustfmt::skip]
pub struct SkyAndWeather3D {
    sky_in: SkyFrameInput, old_server_time_ms: u32, sea_patches: Vec<SeaSurfacePatch>,
    rain: RainSoA, rain_enabled: bool, snow: SnowSoA, snow_enabled: bool, snow_scale: f32, rng_state: u32,
}

impl SkyAndWeather3D {
    /// Initializes sky day state `0` and seeds all 50 rain drops + 200 snowflakes deterministically.
    pub fn new(seed: u32) -> Self {
        let mut rng = if seed == 0 { 0x9E37_79B9 } else { seed };
        let mut rands = vec![0_u32; SNOW_PARTICLE_COUNT * 4];
        fill_xorshift(&mut rng, &mut rands);
        let (mut rain, mut snow) = (RainSoA::default(), SnowSoA::new());
        rain.init_from_rands(&rands[..RAIN_PARTICLE_COUNT * 4]);
        snow.init_from_rands(&rands);
        let rgb = SKY_CLEAR_RGB[0];
        let clear = u32::from(rgb[2]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[0]) << 16);
        let mut s = SkyFrameInput::default();
        (s.tex_index, s.mesh_tex0, s.scale, s.change_time) =
            (SKY_BASE_TEXTURE_INDEX, SKY_BASE_TEXTURE_INDEX, 0.5, 4_000);
        (s.cur_clear_color, s.cur_fog_enabled, s.cur_sun_def_size) = (clear, 1, 1.0);
        (s.cur_light_rgba, s.cur_back_light_rgb) = (SKY_LIGHT_VAL[0], [0.4; 3]);
        #[rustfmt::skip]
        let out = Self {
            sky_in: s, old_server_time_ms: 0, sea_patches: Vec::new(), rain,
            rain_enabled: false, snow, snow_enabled: false, snow_scale: 1.0, rng_state: rng,
        };
        out
    }

    /// Transitions the day/overcast/sunset/night weather state (`0..=3` or `10..=13` smooth blend).
    pub fn set_weather_state(&mut self, new_state: i32, now_ms: u32, change_time_ms: u32) {
        let s = &mut self.sky_in;
        let tr = resolve_weather_transition(s.state, s.tex_index, s.mesh_tex0, s.cur_clear_color, new_state, now_ms);
        (s.state, s.tex_index, s.mesh_tex0, s.start_time) = (tr.state, tr.tex_index, tr.mesh_tex0, tr.start_time);
        (s.cur_clear_color, s.change_time, s.mesh_tex1) =
            (tr.clear_color, change_time_ms, i32::from(new_state.rem_euclid(10) == 3));
    }

    /// Enables or disables `TMRain` and `TMSnow` particle emission and sets snowflake scale.
    pub fn set_precipitation(&mut self, rain: bool, snow: bool, snow_scale: f32) {
        (self.rain_enabled, self.snow_enabled, self.snow_scale) = (rain, snow, snow_scale.max(0.1));
    }

    /// Clears all registered `TMSea` water patches (called on chunk change before repopulating).
    pub fn clear_sea_patches(&mut self) {
        self.sea_patches.clear();
    }

    /// Registers an animated `TMSea` water grid patch, returning its patch index.
    pub fn add_sea_patch(&mut self, origin: [f32; 3], gx: i32, gy: i32, argb: u32) -> usize {
        self.sea_patches.push(SeaSurfacePatch::new(origin, gx, gy, argb));
        self.sea_patches.len() - 1
    }

    /// Immutable slice of registered [`SeaSurfacePatch`] water meshes.
    #[rustfmt::skip]
    pub fn sea_patches(&self) -> &[SeaSurfacePatch] { &self.sea_patches }

    /// Evaluates `evaluate_sky_frame`, steps `step_sea_vertices_soa`, `RainSoA`, and `SnowSoA`,
    /// and emits `FVF 322` (`WeatherVertex3D`) batches filtered against `attr_map` (`is_roof_blocked`).
    pub fn step_frame(&mut self, inp: &WeatherStepInput, attr_map: Option<&[u8]>) -> WeatherBatches3D {
        (self.sky_in.server_time, self.sky_in.dungeon, self.sky_in.scene_type) =
            (inp.server_time_ms, inp.dungeon_zone, inp.scene_type);
        (
            self.sky_in.focus_pos,
            self.sky_in.dungeon1_pos,
            self.sky_in.cam_in_water,
        ) = (inp.focus_pos, inp.focus_pos, inp.cam_in_water);
        (self.sky_in.cam_vertical_angle, self.sky_in.cam_sight_length) = (inp.cam_vertical_angle, inp.cam_sight_length);
        let sky = evaluate_sky_frame(&self.sky_in);
        let s = &mut self.sky_in;
        (s.state, s.tex_index, s.mesh_tex0, s.start_time, s.scale) =
            (sky.state, sky.tex_index, sky.mesh_tex0, sky.start_time, sky.scale);
        (s.cur_clear_color, s.cur_fog_enabled, s.cur_sun_def_size) =
            (sky.clear_color, sky.fog_enabled, sky.sun_def_size);
        (s.cur_light_rgba, s.cur_back_light_rgb) = (sky.light_rgba, sky.back_light_rgb);

        let (clear_rgba, sun_direction) = (
            argb_to_rgba_f32(sky.clear_color | 0xFF00_0000),
            compute_sun_direction(sky.sun_def_size),
        );
        let (vis_sun, _, _, fa) = eval_sun(
            false,
            sky.sun_hide,
            inp.sun_screen_proj,
            inp.viewport_wh,
            sky.sun_def_size,
        );
        let (ratio, sun_xy) = (
            (inp.viewport_wh[0].max(1) as f32) / 800.0,
            [inp.sun_screen_proj[0], inp.sun_screen_proj[1]],
        );
        let sun_flares = if vis_sun && fa > 0.0 {
            SUN_FLARE_SPECS
                .iter()
                .enumerate()
                .map(|(i, _)| compute_sun_flare_quad(i, ratio, inp.viewport_wh, sun_xy, fa))
                .collect()
        } else {
            Vec::new()
        };
        let (cam, m_off) = (inp.camera_pos, MOON_BASE_OFFSET);
        let moon_col = sky.moon0_color.or_else(|| (sky.state == 3).then_some(0xFFFF_FFFF));
        let moon_billboard = (inp.dungeon_zone == 0)
            .then_some(moon_col)
            .flatten()
            .map(|c| ([cam[0] + m_off[0], cam[1] + m_off[1], cam[2] + m_off[2]], c));
        let star_vertices = if sky.step_night_billboards && inp.dungeon_zone == 0 {
            build_star_dome_quads(cam, (inp.camera_right, inp.camera_up))
        } else {
            Vec::new()
        };

        let mut sea_vertices = Vec::new();
        for p in &mut self.sea_patches {
            let [ox, oy, oz] = p.origin_xyz;
            let _ = step_sea_vertices_soa(
                p.grid_x,
                p.grid_y,
                [ox, oz],
                inp.dungeon_zone,
                inp.server_time_ms,
                &mut p.verts,
            );
            let col = p.diffuse_argb;
            for v in p.indices_u16.iter().filter_map(|&i| p.verts.get(i as usize)) {
                #[rustfmt::skip]
                sea_vertices.push(WeatherVertex3D { pos: [ox + v.x, oy + v.y, oz + v.z], color_argb: col, uv: [v.tu1, v.tv1] });
            }
        }

        let sel = inp.scene_type == SCENE_TYPE_SELECT_SERVER;
        let (cam_xz, cam_h) = match (sel, inp.has_focused_obj) {
            (true, _) => ([cam[0] - 0.5, cam[2] + 4.5], cam[1] - 2.0),
            (false, true) => (inp.focus_pos, inp.focus_height),
            (false, false) => ([cam[0] + 2.5, cam[2] + 2.5], 0.0),
        };

        let (mut rain_vertices, mut rain_splashes) = (Vec::new(), Vec::new());
        if self.rain_enabled {
            let (mut rands, mut sp) = ([0_u32; 150], [RainSplashSpawn::default(); RAIN_PARTICLE_COUNT]);
            fill_xorshift(&mut self.rng_state, &mut rands);
            #[rustfmt::skip]
            let rp = RainStepParams {
                server_time: inp.server_time_ms, old_server_time: self.old_server_time_ms,
                cam_x: cam_xz[0], cam_y: cam_xz[1], cam_height: cam_h, has_focused_obj: inp.has_focused_obj,
            };
            let (n_sp, _) = self.rain.step_batch(&rp, attr_map, &rands, &mut sp);
            rain_splashes.extend(
                sp[..n_sp]
                    .iter()
                    .map(|r| [r.world_x, compute_rain_splash_y(0, None), r.world_z]),
            );
            let mut vis = [0_u8; RAIN_PARTICLE_COUNT];
            self.rain.eval_visibility(cam_xz, attr_map, &mut vis);
            let (rn, axes) = (&self.rain, (inp.camera_right, [0.0, 1.0, 0.0]));
            for (((&rx, &ry), &rz), &v) in rn.x.iter().zip(&rn.y).zip(&rn.z).zip(&vis) {
                if v != 0 {
                    push_quad(
                        &mut rain_vertices,
                        [rx + cam_xz[0], ry, rz + cam_xz[1]],
                        axes,
                        [0.008, 0.2, 0.002, 0.98],
                        0x3333_3333,
                    );
                }
            }
        }

        let mut snow_vertices = Vec::new();
        if self.snow_enabled {
            let mut rands = [0_u32; 600];
            fill_xorshift(&mut self.rng_state, &mut rands);
            #[rustfmt::skip]
            let sp = SnowStepParams {
                server_time: inp.server_time_ms, old_server_time: self.old_server_time_ms,
                cam_x: cam_xz[0], cam_y: cam_xz[1], cam_height: cam_h, can_respawn: inp.has_focused_obj || sel,
            };
            let _ = self.snow.step_batch(&sp, &rands);
            let (mut vis, mut diffs) = ([0_u8; SNOW_PARTICLE_COUNT], [0_u32; SNOW_PARTICLE_COUNT]);
            self.snow.prepare_render(cam_h, attr_map, &mut vis, &mut diffs);
            let (sn, h, axes) = (&self.snow, 0.05 * self.snow_scale, (inp.camera_right, inp.camera_up));
            for ((((&sx, &sy), &sz), &v), &col) in sn.x.iter().zip(&sn.y).zip(&sn.z).zip(&vis).zip(&diffs) {
                if v != 0 && (col >> 24) != 0 {
                    push_quad(&mut snow_vertices, [sx, sy, sz], axes, [h, h, 0.02, 0.98], col);
                }
            }
        }

        self.old_server_time_ms = inp.server_time_ms;
        #[rustfmt::skip]
        let batches = WeatherBatches3D {
            sky, clear_rgba, sun_direction, sun_flares, moon_billboard,
            star_vertices, sea_vertices, rain_vertices, rain_splashes, snow_vertices,
        };
        batches
    }
}

fn fill_xorshift(state: &mut u32, out: &mut [u32]) {
    let mut x = if *state == 0 { 1 } else { *state };
    for slot in out {
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        *slot = x & 0x7FFF;
    }
    *state = x;
}

fn build_star_dome_quads(cam: [f32; 3], axes: ([f32; 3], [f32; 3])) -> Vec<WeatherVertex3D> {
    let mut out = Vec::with_capacity(120);
    for (idx, &col) in STAR_COLOR_PALETTE.iter().cycle().take(20).enumerate() {
        let (ang, rad) = ((idx as f32) * 0.314_159_27, 14.0 + ((idx % 4) as f32) * 6.0);
        let (dx, dz) = (ang.cos() * rad, ang.sin() * rad);
        push_quad(
            &mut out,
            [cam[0] + dx, cam[1] + 18.0 + compute_star_dome_y(dx, dz), cam[2] + dz],
            axes,
            [0.18, 0.18, 0.0, 1.0],
            col,
        );
    }
    out
}

#[rustfmt::skip]
fn push_quad(out: &mut Vec<WeatherVertex3D>, c: [f32; 3], (r, u): ([f32; 3], [f32; 3]), [hx, hy, u0, u1]: [f32; 4], color_argb: u32) {
    let ((rx, ry, rz), (ux, uy, uz)) = ((r[0] * hx, r[1] * hx, r[2] * hx), (u[0] * hy, u[1] * hy, u[2] * hy));
    let mk = |pos, uv| WeatherVertex3D { pos, color_argb, uv };
    let v0 = mk([c[0] - rx + ux, c[1] - ry + uy, c[2] - rz + uz], [u0, u0]);
    let v1 = mk([c[0] + rx + ux, c[1] + ry + uy, c[2] + rz + uz], [u1, u0]);
    let v2 = mk([c[0] + rx - ux, c[1] + ry - uy, c[2] + rz - uz], [u1, u1]);
    let v3 = mk([c[0] - rx - ux, c[1] - ry - uy, c[2] - rz - uz], [u0, u1]);
    out.extend_from_slice(&[v0, v1, v2, v0, v2, v3]);
}
