//! Day/night/weather sky cycle interpolator and dungeon/underwater fog & lighting evaluator
//! (`TMSky::FrameMove` & `TMSky::SetWeatherState`), re-exporting tables from [`crate::sky_tables`].
//!
//! ## Latent Bug Fix
//! Legacy C++ (`client/src/world/TMSky.cpp:474-491`) indexed `m_dwR[tex - 67]` and
//! `TMSky::m_LightVal[tex - 67]` without bounds checks (`// TODO: this code maybe crash`). Because
//! `TMSky::TMSky()` initializes `m_nTextureIndex = 0`, any weather transition frame evaluated before
//! `m_nTextureIndex` is assigned `67..=70` indexed `-67` out-of-bounds. [`sky_slot_from_texture`] and
//! [`sky_slot_from_state`] clamp all table lookups into `0..=3`.

pub use crate::sky_tables::{
    MOON_BASE_OFFSET, SCENE_TYPE_DEMO, SCENE_TYPE_FIELD, SCENE_TYPE_SELCHAR, SCENE_TYPE_SELECT_SERVER,
    SKY_BASE_TEXTURE_INDEX, SKY_CLEAR_RGB, SKY_FOG_LIST, SKY_LIGHT_VAL, STAR_COLOR_PALETTE, SUN_FLARE_SPECS,
    SunFlareQuad, SunFlareSpec, compute_star_dome_y, compute_sun_direction, compute_sun_flare_quad,
    sky_slot_from_state, sky_slot_from_texture,
};

/// Output of [`resolve_weather_transition`] (`TMSky::SetWeatherState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WeatherTransitionOut {
    pub state: i32,
    pub tex_index: i32,
    pub mesh_tex0: i32,
    pub start_time: u32,
    pub clear_color: u32,
}

/// Pure state transition for `TMSky::SetWeatherState(nState)` with bounds-safe RGB table lookup.
#[must_use]
pub fn resolve_weather_transition(
    cur_state: i32,
    cur_tex: i32,
    cur_mesh0: i32,
    cur_clear: u32,
    new_state: i32,
    server_time: u32,
) -> WeatherTransitionOut {
    let (mut tex_index, mut mesh_tex0, mut clear_color) = (cur_tex, cur_mesh0, cur_clear);
    if new_state / 10 == 0 {
        mesh_tex0 = new_state.clamp(0, 3) + SKY_BASE_TEXTURE_INDEX;
        let rgb = SKY_CLEAR_RGB[sky_slot_from_texture(mesh_tex0)];
        clear_color = u32::from(rgb[2]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[0]) << 16);
    } else if new_state / 10 == 1 {
        mesh_tex0 = (cur_state.rem_euclid(10)).clamp(0, 3) + SKY_BASE_TEXTURE_INDEX;
        tex_index = (new_state.rem_euclid(10)).clamp(0, 3) + SKY_BASE_TEXTURE_INDEX;
    }
    WeatherTransitionOut {
        state: new_state,
        tex_index,
        mesh_tex0,
        start_time: server_time,
        clear_color,
    }
}

/// Snapshot of scene, camera, and sky dome inputs for [`evaluate_sky_frame`] (`TMSky::FrameMove`).
#[derive(Clone, Copy, Debug, Default)]
pub struct SkyFrameInput {
    pub state: i32,
    pub tex_index: i32,
    pub mesh_tex0: i32,
    pub mesh_tex1: i32,
    pub scale: f32,
    pub start_time: u32,
    pub change_time: u32,
    pub server_time: u32,
    pub dungeon: i32,
    pub scene_type: i32,
    pub focus_pos: [f32; 2],
    pub dungeon1_pos: [f32; 2],
    pub cam_vertical_angle: f32,
    pub cam_sight_length: f32,
    pub cam_in_water: bool,
    pub voodoo: bool,
    pub cur_clear_color: u32,
    pub cur_fog_enabled: i32,
    pub cur_light_rgba: [f32; 4],
    pub cur_back_light_rgb: [f32; 3],
    pub cur_sun_def_size: f32,
}

/// Complete per-frame sky, fog, lighting, moon, and sun output from [`evaluate_sky_frame`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkyFrameOutput {
    pub state: i32,
    pub tex_index: i32,
    pub mesh_tex0: i32,
    pub start_time: u32,
    pub scale: f32,
    pub clip_far: f32,
    pub clear_color: u32,
    pub fog_start: f32,
    pub fog_end: f32,
    pub fog_enabled: i32,
    pub light_rgba: [f32; 4],
    pub back_light_rgb: [f32; 3],
    pub vertex_diffuse: u32,
    pub sun_hide: i32,
    pub sun_def_size: f32,
    pub moon0_color: Option<u32>,
    pub point_lights_enabled: bool,
    pub step_night_billboards: bool,
}

/// Evaluates one deterministic `TMSky::FrameMove` tick across all dungeon, overworld, and water states.
///
/// # Examples
/// ```
/// use tmclient_world::{SCENE_TYPE_FIELD, SkyFrameInput, evaluate_sky_frame};
///
/// let inp = SkyFrameInput {
///     state: 13, tex_index: 70, mesh_tex0: 67, mesh_tex1: 1, change_time: 2000,
///     server_time: 1000, scene_type: SCENE_TYPE_FIELD, ..SkyFrameInput::default()
/// };
/// let out = evaluate_sky_frame(&inp);
/// assert!(out.moon0_color.is_some() && out.step_night_billboards);
/// ```
#[must_use]
pub fn evaluate_sky_frame(inp: &SkyFrameInput) -> SkyFrameOutput {
    let (mut state, mut tex_index, mut mesh_tex0, mut start_time) =
        (inp.state, inp.tex_index, inp.mesh_tex0, inp.start_time);
    let (mut scale, mut clip_far, mut dw_alpha) = (inp.scale, 70.0_f32, 0x0080_8080_u32);
    let (mut clear_color, mut fog_enabled) = (inp.cur_clear_color, inp.cur_fog_enabled);
    let mut light = inp.cur_light_rgba;
    let back_light;
    let (mut sun_def_size, mut moon0_color) = (inp.cur_sun_def_size, None);
    let (mut fog_start, mut fog_end);

    let mut sun_hide = i32::from(state != 0 && state < 10);
    if tex_index == 68 || mesh_tex0 == 68 {
        sun_hide = 1;
    }

    if inp.dungeon == 1 {
        let (cx, cy) = ((inp.dungeon1_pos[0] as i32) >> 7, (inp.dungeon1_pos[1] as i32) >> 7);
        if (17..20).contains(&cx) && cy > 29 {
            (light, back_light, clear_color) = ([1.0, 0.8, 0.8, 1.0], [0.3, 0.0, 0.0], 0x0016_0000);
            [fog_start, fog_end] = SKY_FOG_LIST[usize::from(cx == 18 && cy == 30)];
        } else if cx == 31 && cy == 31 {
            (light, back_light) = ([1.0; 4], [0.6; 3]);
            [fog_start, fog_end] = SKY_FOG_LIST[2];
        } else if (28..=30).contains(&cx) && (27..=28).contains(&cy) {
            (light, back_light, clear_color) = ([0.89, 0.89, 0.89, 1.0], [0.0; 3], 0);
            [fog_start, fog_end] = SKY_FOG_LIST[3];
        } else {
            (light, back_light, clear_color) = ([1.0; 4], [0.4; 3], 0);
            [fog_start, fog_end] = SKY_FOG_LIST[4];
        }
        sun_hide = 1;
    } else if inp.dungeon == 2 {
        (clear_color, [fog_start, fog_end], sun_hide) = (0, SKY_FOG_LIST[5], 1);
        let (cx, cy) = ((inp.focus_pos[0] as i32) >> 7, (inp.focus_pos[1] as i32) >> 7);
        if (cx == 13 || cx == 14) && cy == 28 {
            (light, [fog_start, fog_end], back_light) = ([0.8, 0.8, 0.8, 1.0], SKY_FOG_LIST[6], [0.6; 3]);
        } else {
            (light, back_light) = ([1.0; 4], [0.2, 0.3, 0.2]);
        }
    } else if inp.dungeon == 5 {
        (light, back_light, clear_color, [fog_start, fog_end]) = ([1.0; 4], [0.4; 3], 0, SKY_FOG_LIST[4]);
    } else {
        let mut bl = [0.4; 3];
        if inp.scene_type == SCENE_TYPE_DEMO {
            [fog_start, fog_end] = SKY_FOG_LIST[10];
        } else if inp.scene_type == SCENE_TYPE_SELCHAR {
            ([fog_start, fog_end], fog_enabled) = (SKY_FOG_LIST[11], 0);
        } else {
            let vec = if inp.scene_type == SCENE_TYPE_FIELD {
                inp.focus_pos
            } else {
                [0.0, 0.0]
            };
            let (cx, cy) = ((vec[0] as i32) >> 7, (vec[1] as i32) >> 7);
            if (27..31).contains(&cx) && (21..25).contains(&cy) {
                (light, [fog_start, fog_end], bl) = ([1.0; 4], SKY_FOG_LIST[8], [0.6; 3]);
                (scale, clip_far, clear_color) = (0.89, 90.0, 0xFFFF_FFFF);
                if (cx == 29 || cx == 30) && cy == 22 {
                    sun_hide = 1;
                }
            } else {
                ([fog_start, fog_end], scale) = (SKY_FOG_LIST[7], 0.5);
                let target = if inp.cam_vertical_angle <= -0.5 { 24.0 } else { 34.0 };
                if (fog_end as i32) != (target as i32) {
                    fog_end = target - ((target - fog_end) * 0.89);
                }
            }
        }
        back_light = bl;
        fog_start += 5.0;
        fog_end += 5.0;
        let elapsed = inp.server_time.wrapping_sub(start_time);
        if state / 10 == 1 && inp.change_time > 0 && elapsed < inp.change_time {
            let p = (elapsed as f32) / (inp.change_time as f32);
            let inv_p = 1.0 - p;
            dw_alpha = 0x0088_8888 | (((p * 255.0) as u32) << 24);
            if state == 13 {
                moon0_color = Some(0x00FF_FFFF | (((p * 255.0) as u32) << 24));
            } else if state == 10 && tex_index == 67 {
                moon0_color = Some(0x00FF_FFFF | (((inv_p * 255.0) as u32) << 24));
                sun_def_size = p;
            } else if state > 10 && (tex_index == 68 || tex_index == 69) {
                sun_def_size = inv_p;
            }
            let (src, dst) = (sky_slot_from_texture(mesh_tex0), sky_slot_from_texture(tex_index));
            let mix_c = |k: usize| {
                ((((SKY_CLEAR_RGB[src][k] as f32) * inv_p) as u8 as f32) + (SKY_CLEAR_RGB[dst][k] as f32) * p) as u32
                    & 0xFF
            };
            clear_color = mix_c(2) | (mix_c(1) << 8) | (mix_c(0) << 16);
            for (slot, (&s_val, &d_val)) in light
                .iter_mut()
                .zip(SKY_LIGHT_VAL[src].iter().zip(&SKY_LIGHT_VAL[dst]))
                .take(3)
            {
                *slot = (inv_p * s_val) + (d_val * p);
            }
        } else {
            let tr = resolve_weather_transition(state, tex_index, mesh_tex0, clear_color, state % 10, inp.server_time);
            (state, tex_index, mesh_tex0, start_time, clear_color) =
                (tr.state, tr.tex_index, tr.mesh_tex0, tr.start_time, tr.clear_color);
            light = SKY_LIGHT_VAL[sky_slot_from_state(state)];
        }
    }

    if inp.cam_in_water {
        (fog_start, fog_end) = (1.0, 10.0);
        clear_color = if state == 0 || inp.dungeon == 1 || inp.dungeon == 2 {
            0xFF33_5599
        } else {
            match state {
                1 => 0xFF33_3333,
                2 => 0xFF44_1100,
                3 => 0xFF22_2222,
                _ => clear_color,
            }
        };
    }
    if inp.voodoo {
        dw_alpha = 0xFFFF_FFFF;
    }
    if inp.cam_sight_length > 10.0 {
        fog_end += inp.cam_sight_length - 10.0;
    }

    SkyFrameOutput {
        state,
        tex_index,
        mesh_tex0,
        start_time,
        scale,
        clip_far,
        clear_color,
        fog_start,
        fog_end,
        fog_enabled,
        light_rgba: light,
        back_light_rgb: back_light,
        vertex_diffuse: dw_alpha,
        sun_hide,
        sun_def_size,
        moon0_color,
        point_lights_enabled: state != 0 && state != 2 && state != 12,
        step_night_billboards: state == 3 || state == 13 || (state == 10 && inp.mesh_tex1 != 0),
    }
}
