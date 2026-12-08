#pragma once

#include <cstdint>

extern "C" {

struct TmVfxFvf322Vertex {
    float x;
    float y;
    float z;
    uint32_t diffuse;
    float tu;
    float tv;
};

struct TmVfxSwSwingStepInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t parent_fps;
    int32_t num_ticks;
    int32_t weapon_type;
    float effect_length;
    uint32_t tint_r;
    uint32_t tint_g;
    uint32_t tint_b;
    float mat_effect[16];
    float mat_effect_mat[16];
    float mat_effect_combine[16];
};

struct TmVfxSwSwingStepOutput {
    uint8_t expired;
    uint8_t draw;
    uint8_t write_combine;
    uint8_t reset_history;
    uint32_t combine_index;
    uint8_t vertices_updated;
    uint8_t pad[3];
};

struct TmVfxBillboardStepInput {
    uint32_t server_time;
    uint32_t create_time;
    uint32_t life_time;
    uint32_t phase_mod_100;
    float prev_progress;
    float base_alpha;
    int32_t cycle_count;
    int32_t cycle_time;
    int32_t fade_mode;
    int32_t particle_type;
    int32_t animation_type;
    int32_t look_cam;
    int32_t stick_ground;
    int32_t has_owner;
    uint32_t rgba[4];
    uint32_t current_diffuse;
    float pos[3];
    float start_pos[3];
    float dir[3];
    float owner_target_pos[3];
    float scale[3];
    float scale_vel[3];
    float particle_h;
    float particle_v;
    float circle_speed;
    float rot_axis_angle;
};

struct TmVfxBillboardStepOutput {
    uint8_t expired;
    uint8_t pad[3];
    uint32_t create_time;
    int32_t cycle_index;
    float progress;
    uint32_t diffuse;
    uint32_t rgba[4];
    float pos[3];
    float effective_scale[3];
    float translated_y;
    float rot_axis_angle;
    int32_t animation_type;
};

struct TmVfxMagicArrowConfig {
    float scale;
    float initial_angle;
    int32_t mesh_index;
    int32_t sound_index;
    uint32_t life_time;
    uint32_t color;
    uint32_t color2;
    uint8_t spawn_lightmap_and_sound;
    uint8_t default_alpha_no_scroll;
    uint8_t pad[2];
};

struct TmVfxMagicArrowStepInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    int32_t skill_type;
    int32_t has_owner;
    float start_pos[3];
    float target_pos[3];
    float owner_xy[2];
    float owner_height;
};

struct TmVfxMagicArrowStepOutput {
    uint8_t expired;
    uint8_t detach_owner;
    uint8_t continuous_mesh_sync;
    uint8_t pad;
    int32_t texture_index;
    float progress;
    float angle;
    float mesh_angle;
    float target_pos[3];
    float pos[3];
};

struct TmVfxMeteorStormConfig {
    float start_pos[3];
    float length;
    uint32_t life_time;
    uint8_t play_spawn_sound_160;
    uint8_t spawn_level6_flares;
    uint8_t pad[2];
};

struct TmVfxMeteorStormStepInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t prev_trail_time;
    int32_t level;
    int32_t has_owner;
    int32_t played_sound_161;
    float length;
    float dest_length;
    float start_pos[3];
    float target_pos[3];
    float owner_xy[2];
    float owner_height;
};

struct TmVfxMeteorStormStepOutput {
    uint8_t waiting_delay;
    uint8_t immediate_delete;
    uint8_t expired;
    uint8_t trigger_sound_161;
    uint8_t sync_center_lights;
    uint8_t trail_billboard_count;
    uint8_t pad[2];
    float progress;
    float angle;
    float target_pos[3];
    float linear_pos[3];
    float pos[3];
    uint32_t trail_color;
};

static_assert(sizeof(TmVfxFvf322Vertex) == 24, "TmVfxFvf322Vertex C ABI size mismatch");
static_assert(sizeof(TmVfxSwSwingStepInput) == 228, "TmVfxSwSwingStepInput C ABI size mismatch");
static_assert(sizeof(TmVfxSwSwingStepOutput) == 12, "TmVfxSwSwingStepOutput C ABI size mismatch");
static_assert(sizeof(TmVfxBillboardStepInput) == 164, "TmVfxBillboardStepInput C ABI size mismatch");
static_assert(sizeof(TmVfxBillboardStepOutput) == 72, "TmVfxBillboardStepOutput C ABI size mismatch");
static_assert(sizeof(TmVfxMagicArrowConfig) == 32, "TmVfxMagicArrowConfig C ABI size mismatch");
static_assert(sizeof(TmVfxMagicArrowStepInput) == 56, "TmVfxMagicArrowStepInput C ABI size mismatch");
static_assert(sizeof(TmVfxMagicArrowStepOutput) == 44, "TmVfxMagicArrowStepOutput C ABI size mismatch");
static_assert(sizeof(TmVfxMeteorStormConfig) == 24, "TmVfxMeteorStormConfig C ABI size mismatch");
static_assert(sizeof(TmVfxMeteorStormStepInput) == 72, "TmVfxMeteorStormStepInput C ABI size mismatch");
static_assert(sizeof(TmVfxMeteorStormStepOutput) == 56, "TmVfxMeteorStormStepOutput C ABI size mismatch");

int32_t tmclient_vfx_init_sw_swing_vertices(TmVfxFvf322Vertex* out_vertices, uint32_t vertex_cap);

int32_t tmclient_vfx_step_sw_swing(
    const TmVfxSwSwingStepInput* input,
    const float* mat_rot_48_f32,
    uint32_t rot_float_cap,
    TmVfxFvf322Vertex* out_vertices,
    uint32_t vertex_cap,
    TmVfxSwSwingStepOutput* out_res);

int32_t tmclient_vfx_resolve_sw_mix_color(uint8_t mix_effect, uint32_t* out_rgb_color);

float tmclient_vfx_compute_sforce_term(int8_t sforce, uint32_t server_time, uint32_t start_time);

uint32_t tmclient_vfx_pack_argb_f32(float a, float r, float g, float b);

int32_t tmclient_vfx_step_billboard(
    const TmVfxBillboardStepInput* input,
    TmVfxBillboardStepOutput* out_res);

int32_t tmclient_vfx_init_magic_arrow(
    const float* start_xyz,
    const float* target_xyz,
    int32_t skill_type,
    TmVfxMagicArrowConfig* out_cfg);

int32_t tmclient_vfx_step_magic_arrow(
    const TmVfxMagicArrowStepInput* input,
    TmVfxMagicArrowStepOutput* out_res);

int32_t tmclient_vfx_init_meteor_storm(
    const float* raw_start_xyz,
    const float* target_xyz,
    int32_t level,
    TmVfxMeteorStormConfig* out_cfg);

int32_t tmclient_vfx_step_meteor_storm(
    const TmVfxMeteorStormStepInput* input,
    TmVfxMeteorStormStepOutput* out_res);

} // extern "C"
