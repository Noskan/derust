#pragma once

#include <cstdint>

extern "C" {

struct TmVfx13FrustumInput {
    int32_t scene_is_field;
    int32_t show;
    int32_t cam_method;
    float pos_xz[2];
    float cam_cx_cy[2];
    float cam_rect[4];
};

struct TmVfx13MeshRenderInput {
    int32_t n_type;
    uint32_t server_time;
    float progress;
    float scale_h;
    float scale_v;
    float base_angle;
    uint32_t rgba[4];
    uint32_t base_color;
    int8_t c_shine;
    int8_t c_uscroll;
    uint8_t pad[2];
};

struct TmVfx13MeshRenderParams {
    uint32_t diffuse;
    float delta_tu;
    float delta_tv;
    float mesh_scale_h;
    float mesh_scale_v;
    float render_angle;
    uint8_t override_texture;
    uint8_t pad[3];
};

struct TmVfx13MeshRotateInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t rotate_time;
    uint32_t life_time;
    int32_t n_type;
    int32_t center;
    int32_t pulse_scale;
    int32_t has_owner;
    float cur_scale;
    float cur_angle2;
    float start_pos[3];
    float owner_xhy_ang[4];
    uint32_t rgba[4];
};

struct TmVfx13MeshRotateOutput {
    float pos[3];
    float billboard_pos[3];
    float angle;
    float angle2;
    float scale;
    uint32_t bright_diffuse;
    uint8_t expired;
    uint8_t pad[3];
};

struct TmVfx13SkinMeshInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    int32_t motion_type;
    int32_t fade_mode;
    int32_t level;
    int32_t has_owner;
    float cur_pos_2d[2];
    float cur_height;
    float cur_angle;
    float start_angle;
    float start_pos[3];
    float target_pos[3];
    float start_rgb[3];
    float end_rgb[3];
    float cur_rgb[3];
    float cur_skin_scale;
    float owner_xy[2];
    float owner_height;
    float owner_angle;
    float owner_scale;
    float owner_temp1[3];
    float owner_temp2[3];
};

struct TmVfx13SkinMeshOutput {
    uint32_t start_time;
    float pos_2d[2];
    float height;
    float angle;
    float target_pos[3];
    float color_rgb[3];
    float skin_scale;
    uint32_t skin_fps;
    int32_t ani_slot;
    uint32_t poison_color;
    uint8_t waiting_delay;
    uint8_t expired;
    uint8_t spawn_poison;
    uint8_t update_skin_scale;
};

struct TmVfx13ChargeInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t rand_seed;
    int32_t n_type;
    int32_t has_owner;
    int32_t owner_is_human;
    int32_t owner_mounted;
    float cur_pos[3];
    float owner_pos[3];
    uint32_t rgba[4];
};

struct TmVfx13ChargeOutput {
    uint32_t start_time;
    float progress;
    float angle;
    float pos[3];
    uint32_t diffuse;
    int32_t tex_index;
    float scale_h;
    uint8_t update_vb;
    uint8_t expired;
    uint8_t pad[2];
};

struct TmVfx13StartInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    int32_t n_type;
    int32_t has_owner;
    int32_t owner_mounted;
    float cur_pos[3];
    float owner_pos[3];
};

struct TmVfx13StartOutput {
    float progress;
    float angle;
    float scale_h;
    float scale_v;
    float pos[3];
    uint32_t diffuse;
    int32_t tex_index;
    uint8_t use_angle;
    uint8_t update_vb;
    uint8_t expired;
    uint8_t pad;
};

struct TmVfx13LevelUpConfig {
    uint32_t primary_color;
    uint32_t shade_color;
    uint32_t burst_color;
    int32_t pillar_tex;
    int32_t ring_tex;
    uint8_t spawn_burst;
    uint8_t pad[3];
};

struct TmVfx13DustInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    float base_y;
    uint8_t dropped_in[4];
};

struct TmVfx13DustOutput {
    float progress;
    float stone_y[4];
    uint8_t dropped_out[4];
    uint8_t just_impacted[4];
    uint8_t expired;
    uint8_t pad[3];
};

struct TmVfx13SparkChainOutput {
    float seg_start[5][3];
    float seg_end[5][3];
    float shade_xz[5][2];
    int32_t count;
};

struct TmVfx13FireEffectConfig {
    float dir[3];
    float length;
    uint32_t life_time;
};

struct TmVfx13FireEffectInput {
    uint32_t server_time;
    uint32_t create_time;
    uint32_t life_time;
    int32_t cur_entity;
};

struct TmVfx13FireEffectOutput {
    int32_t next_entity;
    int32_t tex_offset;
    float scale_vel;
    uint8_t expired;
    uint8_t spawn_billboard;
    uint8_t pad[2];
};

struct TmVfx13Billboard2Input {
    uint32_t server_time;
    uint32_t create_time;
    uint32_t life_time;
    uint32_t rot_vel;
    uint32_t phase_mod_10;
    uint32_t phase_mod_100;
    int32_t fade_mode;
    int32_t is_bright;
    int32_t has_owner;
    float local_height;
    float scale_vel;
    float cur_axis_angle;
    uint32_t cur_diffuse;
    float cur_pos[3];
    float owner_xhy[3];
    float base_scale[3];
    uint32_t rgba[4];
};

struct TmVfx13Billboard2Output {
    uint32_t create_time;
    float progress;
    float axis_angle;
    uint32_t diffuse;
    float pos[3];
    float effective_scale[3];
    uint8_t expired;
    uint8_t pad[3];
};

struct TmVfx13Billboard3Input {
    uint32_t server_time;
    uint32_t create_time;
    uint32_t life_time;
    uint32_t short_time;
    int32_t fade_mode;
    float scale_v;
    uint32_t cur_diffuse;
    float v0_pos[3];
    float v1_pos[3];
    uint32_t rgba[4];
};

struct TmVfx13Billboard3Output {
    uint32_t diffuse;
    float new_start[3];
    float new_end[3];
    uint8_t expired;
    uint8_t update_diffuse;
    uint8_t update_positions;
    uint8_t pad;
};

struct TmVfx13Billboard4Input {
    uint32_t server_time;
    uint32_t create_time;
    uint32_t life_time;
    uint32_t phase_mod_100;
    int32_t cycle_count;
    int32_t cycle_time;
    int32_t fade_mode;
    float prev_progress;
    int32_t pos_xy[2];
    float scale_xy[2];
    float scale_vel_xy[2];
    float particle_hv[2];
    uint32_t cur_diffuse;
    uint32_t rgba[4];
};

struct TmVfx13Billboard4Output {
    uint32_t create_time;
    int32_t cycle_index;
    float progress;
    uint32_t diffuse;
    float quad_lr_tb[4];
    uint8_t expired;
    uint8_t pad[3];
};

struct TmVfx13MagicShieldInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t visible_time;
    int32_t n_type;
    int32_t has_owner;
    float cur_pos[3];
    float owner_pos[3];
    uint32_t rgba[4];
};

struct TmVfx13MagicShieldOutput {
    float progress;
    float angle;
    float pos[3];
    uint32_t diffuse;
    int32_t mesh_idx1;
    int32_t mesh_idx2;
    int32_t tex_index;
    uint8_t hide_now;
    uint8_t pad[3];
};

struct TmVfx13DoubleSwingConfig {
    uint32_t life_time;
    int32_t mesh_index;
    int32_t shade_size;
    uint32_t shade_color;
    uint32_t vertex_color;
    float mesh_scale_h;
    float mesh_scale_v;
    uint8_t has_lightmap;
    uint8_t spawn_center_flares;
    uint8_t pad[2];
};

struct TmVfx13DoubleSwingInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t old_time;
    int32_t level;
    int32_t has_owner;
    float start_pos[3];
    float target_pos[3];
    float owner_xhy[3];
};

struct TmVfx13DoubleSwingOutput {
    float progress;
    float angle;
    float angle2;
    float target_pos[3];
    float pos[3];
    uint8_t detach_owner;
    uint8_t expired;
    uint8_t spawn_trail;
    uint8_t pad;
};

struct TmVfx13FreezeBladeInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    int32_t n_type;
    int32_t n_type3;
    int32_t ground_mask;
};

struct TmVfx13FreezeBladeOutput {
    float progress;
    float pos_y;
    uint32_t vertex_color;
    float scale_h;
    float scale_v;
    float render_angle;
    uint8_t waiting_delay;
    uint8_t expired;
    uint8_t update_scale_h;
    uint8_t update_scale_v;
};

struct TmVfx13IceSpearInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    int32_t has_owner;
    float start_pos[3];
    float target_pos[3];
    float owner_xhy[3];
};

struct TmVfx13IceSpearOutput {
    float progress;
    float angle;
    float target_pos[3];
    float pos[3];
    uint8_t detach_owner;
    uint8_t expired;
    uint8_t pad[2];
};

struct TmVfx13SlowSlashInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t last_time;
    int32_t n_type;
    int32_t has_owner;
    float cur_pos[3];
    float start_pos[3];
    float target_pos[3];
    float owner_pos[3];
};

struct TmVfx13SlowSlashOutput {
    float pos[3];
    uint32_t color;
    float size;
    float particle_h;
    uint8_t detach_owner;
    uint8_t emit_now;
    uint8_t expired;
    uint8_t pad;
};

struct TmVfx13Explosion2FireSpec {
    int32_t fire_type;
    uint32_t color1;
    uint32_t color2;
    uint8_t valid;
    uint8_t pad[3];
};

struct TmVfx13Explosion2RingInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t last_time;
    uint32_t term;
    float range;
    float center_xz[2];
};

struct TmVfx13Explosion2Output {
    float progress;
    float ring_xz[8][2];
    uint8_t emit_ring;
    uint8_t expired;
    uint8_t pad[2];
};

struct TmVfx13SkillFireInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t last_time;
    int32_t n_type;
    float fps;
};

struct TmVfx13SkillFireOutput {
    int32_t tex_index;
    uint32_t bill_life;
    float scale_xyz[3];
    float scale_vel;
    int32_t cycle_count;
    int32_t cycle_time;
    float particle_v;
    uint8_t early_wait;
    uint8_t detach_owner;
    uint8_t emit_now;
    uint8_t expired;
};

struct TmVfx13SpChangeInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    int32_t n_type;
    float angle;
    int32_t particle_spawned;
};

struct TmVfx13SpChangeOutput {
    uint32_t lightmap_color;
    uint32_t stream_color;
    float burst_dir_xz[2];
    uint8_t expired;
    uint8_t spawn_burst_type0;
    uint8_t spawn_stream_type1;
    uint8_t pad;
};

struct TmVfx13TownPortalInput {
    uint32_t server_time;
    uint32_t start_time;
    uint32_t life_time;
    uint32_t last_time;
    int32_t n_type;
    uint32_t rgb[3];
};

struct TmVfx13TownPortalOutput {
    float progress;
    float angle;
    float scale_hv;
    float ring_y_offset;
    uint32_t vertex_diffuse;
    uint8_t spawn_ring;
    uint8_t expired;
    uint8_t pad[2];
};

struct TmVfx13HolyTouchConfig {
    uint32_t ring_color;
    uint32_t shade_color;
    int32_t sound_index;
    uint8_t spawn_pillars;
    uint8_t spawn_particles;
    uint8_t pad[2];
};

struct TmVfx13HasteConfig {
    uint32_t particle_color;
    int32_t ray_tex_index;
    uint8_t tint_ray;
    uint8_t pad[3];
};

static_assert(sizeof(TmVfx13FrustumInput) == 44, "TmVfx13FrustumInput size mismatch");
static_assert(sizeof(TmVfx13MeshRenderInput) == 48, "TmVfx13MeshRenderInput size mismatch");
static_assert(sizeof(TmVfx13MeshRenderParams) == 28, "TmVfx13MeshRenderParams size mismatch");
static_assert(sizeof(TmVfx13MeshRotateInput) == 84, "TmVfx13MeshRotateInput size mismatch");
static_assert(sizeof(TmVfx13MeshRotateOutput) == 44, "TmVfx13MeshRotateOutput size mismatch");
static_assert(sizeof(TmVfx13SkinMeshInput) == 156, "TmVfx13SkinMeshInput size mismatch");
static_assert(sizeof(TmVfx13SkinMeshOutput) == 64, "TmVfx13SkinMeshOutput size mismatch");
static_assert(sizeof(TmVfx13ChargeInput) == 72, "TmVfx13ChargeInput size mismatch");
static_assert(sizeof(TmVfx13ChargeOutput) == 40, "TmVfx13ChargeOutput size mismatch");
static_assert(sizeof(TmVfx13StartInput) == 48, "TmVfx13StartInput size mismatch");
static_assert(sizeof(TmVfx13StartOutput) == 40, "TmVfx13StartOutput size mismatch");
static_assert(sizeof(TmVfx13LevelUpConfig) == 24, "TmVfx13LevelUpConfig size mismatch");
static_assert(sizeof(TmVfx13DustInput) == 20, "TmVfx13DustInput size mismatch");
static_assert(sizeof(TmVfx13DustOutput) == 32, "TmVfx13DustOutput size mismatch");
static_assert(sizeof(TmVfx13SparkChainOutput) == 164, "TmVfx13SparkChainOutput size mismatch");
static_assert(sizeof(TmVfx13FireEffectConfig) == 20, "TmVfx13FireEffectConfig size mismatch");
static_assert(sizeof(TmVfx13FireEffectInput) == 16, "TmVfx13FireEffectInput size mismatch");
static_assert(sizeof(TmVfx13FireEffectOutput) == 16, "TmVfx13FireEffectOutput size mismatch");
static_assert(sizeof(TmVfx13Billboard2Input) == 104, "TmVfx13Billboard2Input size mismatch");
static_assert(sizeof(TmVfx13Billboard2Output) == 44, "TmVfx13Billboard2Output size mismatch");
static_assert(sizeof(TmVfx13Billboard3Input) == 68, "TmVfx13Billboard3Input size mismatch");
static_assert(sizeof(TmVfx13Billboard3Output) == 32, "TmVfx13Billboard3Output size mismatch");
static_assert(sizeof(TmVfx13Billboard4Input) == 84, "TmVfx13Billboard4Input size mismatch");
static_assert(sizeof(TmVfx13Billboard4Output) == 36, "TmVfx13Billboard4Output size mismatch");
static_assert(sizeof(TmVfx13MagicShieldInput) == 60, "TmVfx13MagicShieldInput size mismatch");
static_assert(sizeof(TmVfx13MagicShieldOutput) == 40, "TmVfx13MagicShieldOutput size mismatch");
static_assert(sizeof(TmVfx13DoubleSwingConfig) == 32, "TmVfx13DoubleSwingConfig size mismatch");
static_assert(sizeof(TmVfx13DoubleSwingInput) == 60, "TmVfx13DoubleSwingInput size mismatch");
static_assert(sizeof(TmVfx13DoubleSwingOutput) == 40, "TmVfx13DoubleSwingOutput size mismatch");
static_assert(sizeof(TmVfx13FreezeBladeInput) == 24, "TmVfx13FreezeBladeInput size mismatch");
static_assert(sizeof(TmVfx13FreezeBladeOutput) == 28, "TmVfx13FreezeBladeOutput size mismatch");
static_assert(sizeof(TmVfx13IceSpearInput) == 52, "TmVfx13IceSpearInput size mismatch");
static_assert(sizeof(TmVfx13IceSpearOutput) == 36, "TmVfx13IceSpearOutput size mismatch");
static_assert(sizeof(TmVfx13SlowSlashInput) == 72, "TmVfx13SlowSlashInput size mismatch");
static_assert(sizeof(TmVfx13SlowSlashOutput) == 28, "TmVfx13SlowSlashOutput size mismatch");
static_assert(sizeof(TmVfx13Explosion2FireSpec) == 16, "TmVfx13Explosion2FireSpec size mismatch");
static_assert(sizeof(TmVfx13Explosion2RingInput) == 32, "TmVfx13Explosion2RingInput size mismatch");
static_assert(sizeof(TmVfx13Explosion2Output) == 72, "TmVfx13Explosion2Output size mismatch");
static_assert(sizeof(TmVfx13SkillFireInput) == 24, "TmVfx13SkillFireInput size mismatch");
static_assert(sizeof(TmVfx13SkillFireOutput) == 40, "TmVfx13SkillFireOutput size mismatch");
static_assert(sizeof(TmVfx13SpChangeInput) == 24, "TmVfx13SpChangeInput size mismatch");
static_assert(sizeof(TmVfx13SpChangeOutput) == 20, "TmVfx13SpChangeOutput size mismatch");
static_assert(sizeof(TmVfx13TownPortalInput) == 32, "TmVfx13TownPortalInput size mismatch");
static_assert(sizeof(TmVfx13TownPortalOutput) == 24, "TmVfx13TownPortalOutput size mismatch");
static_assert(sizeof(TmVfx13HolyTouchConfig) == 16, "TmVfx13HolyTouchConfig size mismatch");
static_assert(sizeof(TmVfx13HasteConfig) == 12, "TmVfx13HasteConfig size mismatch");

// Effects (vfx_effects13_ffi.rs)
int32_t tmclient_vfx13_eval_frustum_visible(const TmVfx13FrustumInput* input);
uint8_t tmclient_vfx13_is_lifetime_expired(uint32_t now, uint32_t start, uint32_t life);
uint32_t tmclient_vfx13_calc_distance_lifetime(const float* start_xyz, const float* target_xyz, uint32_t ms_per_unit, uint32_t max_ms);
uint8_t tmclient_vfx13_step_effect_mesh(uint32_t now, uint32_t create_time, uint32_t cycle_time, uint32_t life_time, float* out_progress);
int32_t tmclient_vfx13_eval_effect_mesh_render(const TmVfx13MeshRenderInput* input, TmVfx13MeshRenderParams* out_res);
int32_t tmclient_vfx13_step_mesh_rotate(const TmVfx13MeshRotateInput* input, TmVfx13MeshRotateOutput* out_res);
int32_t tmclient_vfx13_resolve_skin_mantua(int32_t skin_type, int32_t look2_mesh0);
int32_t tmclient_vfx13_step_skin_mesh(const TmVfx13SkinMeshInput* input, TmVfx13SkinMeshOutput* out_res);
int32_t tmclient_vfx13_step_charge(const TmVfx13ChargeInput* input, TmVfx13ChargeOutput* out_res);
int32_t tmclient_vfx13_step_start(const TmVfx13StartInput* input, TmVfx13StartOutput* out_res);
int32_t tmclient_vfx13_resolve_levelup(int32_t n_type, TmVfx13LevelUpConfig* out_cfg);
int32_t tmclient_vfx13_step_dust_stones(const TmVfx13DustInput* input, TmVfx13DustOutput* out_res);
uint32_t tmclient_vfx13_resolve_particle_palette(uint32_t rand_val);
int32_t tmclient_vfx13_eval_particle_cone_dir(const float* axis_xyz, float yaw_rad, float roll_rad, float* out_dir_xyz);
int32_t tmclient_vfx13_clamp_spark_count(int32_t requested);
uint32_t tmclient_vfx13_safe_spark_lifetime(uint32_t life_time);
int32_t tmclient_vfx13_step_spark_chain(const float* start_xyz, const float* end_xyz, int32_t count, float range, const int32_t* jitter_15, TmVfx13SparkChainOutput* out_res);
int32_t tmclient_vfx13_step_spark2_bone_chain(const float* local_start_xyz, const float* local_end_xyz, const float* mat16, float range, const int32_t* jitter_15, TmVfx13SparkChainOutput* out_res);
int32_t tmclient_vfx13_init_fire_effect(const float* start_xyz, const float* target_xyz, TmVfx13FireEffectConfig* out_cfg);
int32_t tmclient_vfx13_step_fire_effect(const TmVfx13FireEffectInput* input, TmVfx13FireEffectOutput* out_res);
uint8_t tmclient_vfx13_step_firework_particle(const float* init_pos_xyz, const float* init_vel_xyz, float elapsed_s, float life_s, float* out_pos_xyz, float* out_maturity);
uint8_t tmclient_vfx13_step_gold_arc(const float* start_xyz, const float* end_xyz, float peak_h, float progress, float* out_pos_xyz);
int32_t tmclient_vfx13_step_billboard2(const TmVfx13Billboard2Input* input, TmVfx13Billboard2Output* out_res);
int32_t tmclient_vfx13_step_billboard3(const TmVfx13Billboard3Input* input, TmVfx13Billboard3Output* out_res);
int32_t tmclient_vfx13_step_billboard4(const TmVfx13Billboard4Input* input, TmVfx13Billboard4Output* out_res);
int32_t tmclient_vfx13_resolve_fps_particle_count(float fps, int32_t hi, int32_t u30, int32_t u20, int32_t u10);
float tmclient_vfx13_resolve_poison_scale(int32_t n_type, int32_t rand_mod_5);
int32_t tmclient_vfx13_get_quad_pillar_offset(int32_t index, float* out_xz);

// Skills (vfx_skills13_ffi.rs)
int32_t tmclient_vfx13_resolve_magic_shield_spawn_pos(int32_t has_owner, float owner_x, float owner_y, float owner_height, float* out_xyz);
int32_t tmclient_vfx13_step_magic_shield(const TmVfx13MagicShieldInput* input, TmVfx13MagicShieldOutput* out_res);
int32_t tmclient_vfx13_init_double_swing(const float* start_xyz, const float* target_xyz, int32_t level, TmVfx13DoubleSwingConfig* out_cfg);
int32_t tmclient_vfx13_step_double_swing(const TmVfx13DoubleSwingInput* input, TmVfx13DoubleSwingOutput* out_res);
uint8_t tmclient_vfx13_step_judgement_expired(uint32_t now, uint32_t start, uint32_t life);
int32_t tmclient_vfx13_step_freeze_blade(const TmVfx13FreezeBladeInput* input, TmVfx13FreezeBladeOutput* out_res);
int32_t tmclient_vfx13_step_ice_spear(const TmVfx13IceSpearInput* input, TmVfx13IceSpearOutput* out_res);
int32_t tmclient_vfx13_step_slow_slash(const TmVfx13SlowSlashInput* input, TmVfx13SlowSlashOutput* out_res);
int32_t tmclient_vfx13_resolve_thunder_bolt_colors(int32_t n_type, uint32_t* out_colors_3);
uint8_t tmclient_vfx13_step_skill_bash(uint32_t now, uint32_t start, uint32_t life, uint32_t last, const float* base_xyz, int32_t rx3, int32_t ry3, float* out_spawn_xyz, uint8_t* out_emit);
uint8_t tmclient_vfx13_step_luster_furnish(uint32_t now, uint32_t start, uint32_t life, const float* start_xyz, const float* end_xyz, float* out_pos_xyz);
int32_t tmclient_vfx13_step_skill_snow(uint32_t now);
int32_t tmclient_vfx13_resolve_explosion2_fire_spec(int32_t n_type, uint32_t base_col, TmVfx13Explosion2FireSpec* out_spec);
int32_t tmclient_vfx13_step_explosion2_ring(const TmVfx13Explosion2RingInput* input, TmVfx13Explosion2Output* out_res);
uint8_t tmclient_vfx13_resolve_skill_fire_init(int32_t n_type, uint32_t* out_life, int32_t* out_shade_size);
int32_t tmclient_vfx13_step_skill_fire(const TmVfx13SkillFireInput* input, TmVfx13SkillFireOutput* out_res);
int32_t tmclient_vfx13_step_sp_change(const TmVfx13SpChangeInput* input, TmVfx13SpChangeOutput* out_res);
uint32_t tmclient_vfx13_resolve_town_portal_color(int32_t n_type);
int32_t tmclient_vfx13_step_town_portal(const TmVfx13TownPortalInput* input, TmVfx13TownPortalOutput* out_res);
int32_t tmclient_vfx13_resolve_holy_touch(int32_t n_type, TmVfx13HolyTouchConfig* out_cfg);
int32_t tmclient_vfx13_resolve_haste(int32_t n_type, TmVfx13HasteConfig* out_cfg);
int32_t tmclient_vfx13_resolve_speed_up(int32_t n_type, float* out_ring_scale, float* out_flare_scale);
int32_t tmclient_vfx13_resolve_cure_counts(float fps, int32_t* out_particles, int32_t* out_billboards);

} // extern "C"
