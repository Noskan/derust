#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmRefineAuraInput {
    uint8_t sanc_level;
    uint8_t legend_type;
    uint8_t color_effect;
    uint8_t is_mount;
    uint8_t god_cos;
    uint8_t is_shadow_or_hidden;
    uint8_t reserved[2];
};

struct TmRefineAuraOutput {
    int32_t effect_tex_index;
    uint32_t glow_argb;
    uint8_t effective_sanc;
    uint8_t effective_legend;
    uint8_t enable_multi_tex;
    uint8_t modulate_2x;
};

struct TmEyeFireSetupInput {
    int32_t class_id;
    float scale;
    int32_t dungeon_mode;
    int16_t face_mesh;
    int16_t face_skin;
    int16_t helm_mesh;
    int16_t left_mesh;
    int8_t mantua;
    int8_t legend;
    uint8_t reserved[2];
};

struct TmEyeFireSetupOutput {
    float size_x[7];
    float size_y[7];
    uint32_t color_argb;
    int16_t tex_index[7];
    uint8_t tex_count[7];
    uint8_t bone_slot[7];
    uint8_t active_mask;
    uint8_t use_secondary_bank;
    int8_t dodge_flag;
    uint8_t fade_mode;
};

struct TmMonsterBreathInput {
    int32_t class_id;
    int32_t motion;
    float scale;
    float device_fps;
    int16_t face_mesh;
    int16_t face_skin;
    int16_t coat_mesh;
    int16_t costume;
    int8_t mantua;
    int8_t shadow;
    uint8_t reserved[2];
};

struct TmMonsterBreathOutput {
    uint32_t interval_ms;
    uint32_t lifetime_ms;
    uint32_t lifetime_step_ms;
    uint32_t color_argb;
    float base_scale;
    float y_offset;
    float vel_y;
    int32_t tex_index;
    uint8_t particle_count;
    uint8_t bone_base_slot;
    uint8_t alpha_bright;
    uint8_t spawn_crater;
};

struct TmChaosNameStyle {
    uint32_t color_argb;
    uint8_t clamped_chaos;
    uint8_t border_action;
    uint8_t clear_summons_if_bordered;
    uint8_t reserved;
};

struct TmHumanFrameStepInput {
    uint32_t server_time_ms;
    uint32_t start_move_time_ms;
    uint32_t move_to_time_ms;
    uint32_t dead_time_ms;
    uint32_t char_id;
    int32_t class_id;
    int32_t skin_mesh_type;
    int32_t mount_skin_mesh_type;
    int32_t motion;
    int32_t max_route_index;
    int32_t will_die;
    int32_t scene_type;
    float max_speed;
    float scale;
    float current_angle;
    float want_angle;
    float move_to_angle;
    float turn_delta_angle;
    float current_height;
    float ground_curr_h;
    float ground_next_h;
    float route_curr[2];
    float route_next[2];
    int32_t start_tile[2];
    int32_t target_tile[2];
    int16_t face_mesh;
    int16_t helm_mesh;
    int8_t die_flag;
    int8_t same_height;
    uint8_t forced_rotation;
    uint8_t is_party;
    int8_t mount;
    uint8_t single_mesh_55;
    uint8_t reserved[2];
};

struct TmHumanFrameStepOutput {
    int32_t route_index;
    int32_t next_route_index;
    uint32_t unit_time_ms;
    float progress_rate;
    float pos_xz[2];
    float new_angle;
    float die_sink_height;
    float want_height;
    float smoothed_height;
    uint8_t is_moving;
    uint8_t angle_changed;
    uint8_t clear_same_height;
    uint8_t corpse_expired;
};

struct TmGroundItemClassifyInput {
    uint32_t base_text_color;
    int16_t item_index;
    int16_t raw_sanc;
    int16_t item_grade;
    int16_t item_unique;
    int16_t color_effect;
    int16_t item_type;
    int16_t hp_ability;
    uint8_t ten_color;
    uint8_t ab_coin_hi;
    uint8_t ab_coin_lo;
    uint8_t ab_guild_hi;
    uint8_t ab_guild_lo;
    uint8_t reserved;
};

struct TmGroundItemClassifyOutput {
    uint32_t special_color_argb;
    uint32_t label_color_argb;
    float special_scale;
    float special_local_height;
    uint32_t coin_amount;
    int16_t multi_texture;
    int16_t legend_type;
    int16_t guild_id;
    uint8_t valid_index;
    uint8_t bonus_effect;
    uint8_t is_hp_potion;
    uint8_t has_special_billboard;
    uint8_t use_wide_quad_5110;
    uint8_t guild_channel;
};

struct TmGroundItemRenderInput {
    uint32_t obj_type;
    int32_t mesh_index;
    int32_t texture_index;
    float ground_rgb[3];
    int16_t item_index;
    int16_t item_type;
    int16_t multi_texture;
    int16_t legend_type;
    int16_t ability_38;
    uint8_t mouse_over;
    uint8_t reserved;
};

struct TmGroundItemRenderOutput {
    float axis_angle_rad;
    float height_offset;
    float pick_radius_xz;
    float pick_radius_y;
    float emissive_rgb[3];
    int32_t resolved_tex_index;
    int32_t effect_tex_index;
    uint32_t special_mesh_color;
    uint8_t use_multi_tex;
    uint8_t is_special_737_mesh;
    uint8_t reserved[2];
};

struct TmButterflyStepInput {
    uint32_t server_time_ms;
    uint32_t start_time_ms;
    int32_t motion_type;
    float circle_speed;
    float particle_h;
    float particle_v;
    float anchor_xyz[3];
    uint8_t has_owner;
    uint8_t flip_dir_type3;
    uint8_t reserved[2];
};

struct TmButterflyStepOutput {
    float pos_x;
    float height;
    float pos_y;
    uint32_t skin_anim_time_ms;
};

struct TmFishStepInput {
    uint32_t server_time_ms;
    uint32_t start_time_ms;
    uint32_t phase_seed;
    int32_t motion_type;
    float scale;
    float circle_speed;
    float particle_h;
    float start_xyz[3];
    int16_t mesh0;
    int16_t reserved;
};

struct TmFishStepOutput {
    float pos_x;
    float pos_y;
    float angle_rad;
    uint32_t skin_anim_time_ms;
};

struct TmCannonStepInput {
    uint32_t server_time_ms;
    uint32_t last_fire_time_ms;
    uint32_t obj_type;
    float base_pos_xy[2];
    float cur_pos_xy[2];
    float sin_f;
    float cos_f;
    uint8_t fire_flag;
    uint8_t auto_fire;
    uint8_t castle_war2;
    uint8_t reserved;
};

struct TmCannonStepOutput {
    float pos_xy[2];
    float muzzle_offset_xyz[3];
    float cannon_height;
    float cannon_len;
    uint8_t should_fire;
    uint8_t clear_fire_flag;
    uint8_t reserved[2];
};

static_assert(sizeof(TmRefineAuraInput) == 8, "TmRefineAuraInput C ABI size mismatch");
static_assert(sizeof(TmRefineAuraOutput) == 12, "TmRefineAuraOutput C ABI size mismatch");
static_assert(sizeof(TmEyeFireSetupInput) == 24, "TmEyeFireSetupInput C ABI size mismatch");
static_assert(sizeof(TmEyeFireSetupOutput) == 92, "TmEyeFireSetupOutput C ABI size mismatch");
static_assert(sizeof(TmMonsterBreathInput) == 28, "TmMonsterBreathInput C ABI size mismatch");
static_assert(sizeof(TmMonsterBreathOutput) == 36, "TmMonsterBreathOutput C ABI size mismatch");
static_assert(sizeof(TmChaosNameStyle) == 8, "TmChaosNameStyle C ABI size mismatch");
static_assert(sizeof(TmHumanFrameStepInput) == 128, "TmHumanFrameStepInput C ABI size mismatch");
static_assert(sizeof(TmHumanFrameStepOutput) == 44, "TmHumanFrameStepOutput C ABI size mismatch");
static_assert(sizeof(TmGroundItemClassifyInput) == 24, "TmGroundItemClassifyInput C ABI size mismatch");
static_assert(sizeof(TmGroundItemClassifyOutput) == 32, "TmGroundItemClassifyOutput C ABI size mismatch");
static_assert(sizeof(TmGroundItemRenderInput) == 36, "TmGroundItemRenderInput C ABI size mismatch");
static_assert(sizeof(TmGroundItemRenderOutput) == 44, "TmGroundItemRenderOutput C ABI size mismatch");
static_assert(sizeof(TmButterflyStepInput) == 40, "TmButterflyStepInput C ABI size mismatch");
static_assert(sizeof(TmButterflyStepOutput) == 16, "TmButterflyStepOutput C ABI size mismatch");
static_assert(sizeof(TmFishStepInput) == 44, "TmFishStepInput C ABI size mismatch");
static_assert(sizeof(TmFishStepOutput) == 16, "TmFishStepOutput C ABI size mismatch");
static_assert(sizeof(TmCannonStepInput) == 40, "TmCannonStepInput C ABI size mismatch");
static_assert(sizeof(TmCannonStepOutput) == 32, "TmCannonStepOutput C ABI size mismatch");

int32_t tmclient_entities_resolve_refine_aura(const TmRefineAuraInput* input, TmRefineAuraOutput* out);
int32_t tmclient_entities_clamp_bone_slot(int32_t index);
int32_t tmclient_entities_guard_skill_effect_index(int16_t effect_index);
int32_t tmclient_entities_guard_mount_rider_motion(int32_t motion);
int32_t tmclient_entities_resolve_eye_fire_setup(const TmEyeFireSetupInput* input, TmEyeFireSetupOutput* out);
int32_t tmclient_entities_resolve_monster_breath(const TmMonsterBreathInput* input, TmMonsterBreathOutput* out);

int32_t tmclient_entities_human_pick_size(int32_t skin_mesh_type, uint8_t single_mesh_55, float* out_xy);
int32_t tmclient_entities_clamp_route_pair(
    int32_t raw_route_index,
    int32_t max_route_index,
    int32_t* out_idx,
    int32_t* out_next);
int32_t tmclient_entities_resolve_chaos_name_color(uint8_t chaos_level, uint32_t char_id, TmChaosNameStyle* out);
int32_t tmclient_entities_should_enable_mantua(int8_t mantua, int32_t skin_mesh_type);
int32_t tmclient_entities_resolve_human_shade_spec(
    int32_t skin_mesh_type,
    int16_t helm_mesh,
    int8_t mount,
    int32_t* out_grid,
    int32_t* out_tex);
int32_t tmclient_entities_is_merchant(uint8_t merchant_raw, int16_t head_index);
float tmclient_entities_compute_char_height_scale(uint32_t char_id, uint8_t is_selchar, float con_stat, int32_t level);
int32_t tmclient_entities_compute_minimap_pos(
    float focus_x,
    float focus_y,
    float ent_x,
    float ent_y,
    float scale,
    float* out_xy);
int32_t tmclient_entities_step_human_frame_move(const TmHumanFrameStepInput* input, TmHumanFrameStepOutput* out);

int32_t tmclient_entities_is_valid_item_index(int16_t item_index);
int32_t tmclient_entities_classify_ground_item(
    const TmGroundItemClassifyInput* input,
    TmGroundItemClassifyOutput* out);
int32_t tmclient_entities_resolve_ground_item_render(
    const TmGroundItemRenderInput* input,
    TmGroundItemRenderOutput* out);
int32_t tmclient_entities_format_ground_coin_label(
    uint32_t coin_amount,
    const uint8_t* template_cstr,
    uint8_t* out_buf,
    size_t out_cap);

int32_t tmclient_entities_compute_shade_counts(
    int32_t grid_num,
    int32_t* out_grid,
    int32_t* out_verts,
    int32_t* out_indices);
size_t tmclient_entities_build_shade_indices(int32_t grid_num, uint16_t* out_indices, size_t out_cap);
int32_t tmclient_entities_compute_shade_grid_origin(
    float pos_x,
    float pos_y,
    int32_t grid_num,
    int32_t* out_nx,
    int32_t* out_ny);
int32_t tmclient_entities_project_shade_uv(
    float pos_x,
    float pos_y,
    float vx,
    float vz,
    int32_t grid_num,
    float angle_rad,
    float* out_tu,
    float* out_tv);
int32_t tmclient_entities_resolve_shade_mask_height(
    const uint8_t* mask_128x128,
    size_t mask_len,
    int32_t mask_x,
    int32_t mask_y,
    int32_t* out_height);
int32_t tmclient_entities_compute_shade_fade_color(
    uint32_t elapsed_ms,
    uint32_t lifetime_ms,
    uint32_t base_argb,
    uint8_t flags,
    int32_t dungeon_mode,
    uint32_t* out_diffuse);

int32_t tmclient_entities_init_butterfly_amplitudes(
    int32_t rand_0_99,
    float* out_speed,
    float* out_part_h,
    float* out_part_v);
int32_t tmclient_entities_step_butterfly(const TmButterflyStepInput* input, TmButterflyStepOutput* out);
size_t tmclient_entities_step_butterflies_batch(
    const TmButterflyStepInput* inputs,
    TmButterflyStepOutput* outputs,
    size_t count,
    uint32_t server_time_ms);

int32_t tmclient_entities_step_fish(const TmFishStepInput* input, TmFishStepOutput* out);
size_t tmclient_entities_step_fishes_batch(
    const TmFishStepInput* inputs,
    TmFishStepOutput* outputs,
    size_t count,
    uint32_t server_time_ms);

int32_t tmclient_entities_compute_leaf_alpha(float dist_sq, float* out_alpha);
int32_t tmclient_entities_step_float_buoyancy(
    uint32_t obj_type,
    float water_height,
    float current_height,
    float* out_height,
    float* out_ripple_y);
uint16_t tmclient_entities_step_drop_heights(float* heights_10, const float* speeds_10, uint32_t elapsed_ms);
uint32_t tmclient_entities_compute_dust_burst_offset(
    int32_t dust_type,
    int32_t index,
    int32_t rand_val,
    float* out_dx,
    float* out_dy);
int32_t tmclient_entities_step_cannon_recoil(const TmCannonStepInput* input, TmCannonStepOutput* out);
int32_t tmclient_entities_step_bike_rail(
    uint32_t server_time_ms,
    float angle_rad,
    float start_x,
    float start_y,
    float cur_x,
    float cur_y,
    float* out_xy);
int32_t tmclient_entities_step_flail_noop(uint32_t server_time_ms);

} // extern "C"
