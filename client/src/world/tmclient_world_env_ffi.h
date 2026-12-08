#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmFieldObjectRecordC {
    uint32_t obj_type;
    float pos_x;
    float pos_y;
    float world_x;
    float world_y;
    float height;
    float angle;
    int32_t texture_set_index;
    int32_t mask_index;
    float scale_h;
    float scale_v;
    uint32_t spatial_key;
    uint32_t companion_effect_type;
    int8_t house_type;
    uint8_t is_tree;
    uint8_t is_alpha;
    uint8_t is_null_obj;
    uint8_t vattr_x[2];
    uint8_t vattr_y[2];
};
static_assert(sizeof(TmFieldObjectRecordC) == 60, "TmFieldObjectRecordC ABI size mismatch");

struct TmSkyWeatherTransitionC {
    int32_t state;
    int32_t tex_index;
    int32_t mesh_tex0;
    uint32_t start_time;
    uint32_t clear_color;
};
static_assert(sizeof(TmSkyWeatherTransitionC) == 20, "TmSkyWeatherTransitionC ABI size mismatch");

struct TmSkyFrameInputC {
    int32_t state;
    int32_t tex_index;
    int32_t mesh_tex0;
    int32_t mesh_tex1;
    float scale;
    uint32_t start_time;
    uint32_t change_time;
    uint32_t server_time;
    int32_t dungeon;
    int32_t scene_type;
    float focus_pos[2];
    float dungeon1_pos[2];
    float cam_vertical_angle;
    float cam_sight_length;
    int32_t cam_in_water;
    int32_t voodoo;
    uint32_t cur_clear_color;
    int32_t cur_fog_enabled;
    float cur_light_rgba[4];
    float cur_back_light_rgb[3];
    float cur_sun_def_size;
};
static_assert(sizeof(TmSkyFrameInputC) == 112, "TmSkyFrameInputC ABI size mismatch");

struct TmSkyFrameOutputC {
    int32_t state;
    int32_t tex_index;
    int32_t mesh_tex0;
    uint32_t start_time;
    float scale;
    float clip_far;
    uint32_t clear_color;
    float fog_start;
    float fog_end;
    int32_t fog_enabled;
    float light_rgba[4];
    float back_light_rgb[3];
    uint32_t vertex_diffuse;
    int32_t sun_hide;
    float sun_def_size;
    int32_t has_moon0_color;
    uint32_t moon0_color;
    int32_t point_lights_enabled;
    int32_t step_night_billboards;
};
static_assert(sizeof(TmSkyFrameOutputC) == 96, "TmSkyFrameOutputC ABI size mismatch");

struct TmSeaVertexC {
    float x;
    float y;
    float z;
    uint32_t diffuse;
    float tu1;
    float tv1;
    float tu2;
    float tv2;
};
static_assert(sizeof(TmSeaVertexC) == 32, "TmSeaVertexC ABI size mismatch");

struct TmRainSplashC {
    float world_x;
    float world_z;
};
static_assert(sizeof(TmRainSplashC) == 8, "TmRainSplashC ABI size mismatch");

struct TmRainStepParamsC {
    uint32_t server_time;
    uint32_t old_server_time;
    float cam_x;
    float cam_y;
    float cam_height;
    int32_t has_focused_obj;
};
static_assert(sizeof(TmRainStepParamsC) == 24, "TmRainStepParamsC ABI size mismatch");

struct TmSnowStepParamsC {
    uint32_t server_time;
    uint32_t old_server_time;
    float cam_x;
    float cam_y;
    float cam_height;
    int32_t can_respawn;
};
static_assert(sizeof(TmSnowStepParamsC) == 24, "TmSnowStepParamsC ABI size mismatch");

int32_t tmclient_world_parse_field_objects(
    const uint8_t* dat_bytes,
    size_t dat_len,
    float offset_x,
    float offset_y,
    TmFieldObjectRecordC* out_records,
    size_t max_records,
    int32_t* out_raw_checksum);

int32_t tmclient_world_verify_object_checksum(
    const int32_t* checksum_i32_64x32,
    int32_t chunk_x,
    int32_t chunk_y,
    int32_t raw_checksum,
    int32_t* out_computed);

int32_t tmclient_world_blend_lamp_color(
    uint32_t obj_type,
    float gr,
    float gg,
    float gb,
    float ga,
    uint32_t* out_ground_col,
    uint32_t* out_shade_col);

float tmclient_world_sky_star_dome_y(float x, float z);

int32_t tmclient_world_sky_set_weather(
    int32_t cur_state,
    int32_t cur_tex,
    int32_t cur_mesh0,
    uint32_t cur_clear,
    int32_t new_state,
    uint32_t server_time,
    TmSkyWeatherTransitionC* out_trans);

int32_t tmclient_world_sky_evaluate_frame(
    const TmSkyFrameInputC* input,
    TmSkyFrameOutputC* out_frame);

int32_t tmclient_world_sea_is_fog_zone(float pos_x, float pos_y);

float tmclient_world_sea_wave_height(
    int32_t left,
    int32_t top,
    int32_t right,
    int32_t bottom,
    float fx,
    float fy,
    uint32_t server_time);

int32_t tmclient_world_sea_init_mesh(
    int32_t grid_x,
    int32_t grid_y,
    TmSeaVertexC* out_verts,
    size_t vert_cap,
    uint16_t* out_indices,
    size_t idx_cap);

int32_t tmclient_world_sea_step_vertices(
    int32_t grid_x,
    int32_t grid_y,
    float pos_x,
    float pos_y,
    int32_t dungeon,
    uint32_t server_time,
    TmSeaVertexC* inout_verts,
    size_t vert_cap);

int32_t tmclient_world_rain_init(float* out_pos_xyz50, float* out_speed50, const uint32_t* rands200);

int32_t tmclient_world_rain_step(
    float* inout_pos_xyz50,
    const float* speed50,
    const TmRainStepParamsC* params,
    const uint8_t* attr_1024x1024,
    const uint32_t* rand_pool,
    size_t rand_len,
    TmRainSplashC* out_splashes,
    size_t splash_cap);

float tmclient_world_rain_splash_y(int32_t ground_mask, int32_t in_water, float water_height);

int32_t tmclient_world_rain_eval_visibility(
    const float* pos_xyz50,
    float cam_x,
    float cam_y,
    const uint8_t* attr_1024x1024,
    uint8_t* out_vis50);

int32_t tmclient_world_snow_init(float* out_pos_xyz200, float* out_speed200, const uint32_t* rands800);

int32_t tmclient_world_snow_step(
    float* inout_pos_xyz200,
    const float* speed200,
    const TmSnowStepParamsC* params,
    const uint32_t* rand_pool,
    size_t rand_len);

int32_t tmclient_world_snow_prepare_render(
    const float* pos_xyz200,
    float cam_height,
    const uint8_t* attr_1024x1024,
    uint8_t* out_vis200,
    uint32_t* out_diffuse200);

} // extern "C"
