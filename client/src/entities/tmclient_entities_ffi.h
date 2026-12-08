#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmMotionRemapInput {
    int32_t requested_motion;
    int32_t requested_loop;
    int32_t class_id;
    int32_t skin_mesh_type;
    int32_t weapon_type_index;
    int32_t mount_skin_mesh_type;
    float max_speed;
    float scale;
    int16_t head_index;
    int16_t face_mesh;
    int16_t helm_mesh;
    int16_t mount_mesh0;
    uint8_t is_in_town;
    uint8_t is_party;
    int8_t mantua;
    int8_t mount;
};

struct TmMotionRemapOutput {
    int32_t resolved_motion;
    int32_t resolved_loop;
    int32_t pre_mantua_anim;
    uint32_t pre_fps;
    int32_t ext_class;
    int32_t skin_ani_slot;
    int32_t mount_ani_slot;
    uint8_t is_human_branch;
    uint8_t clear_sliding;
    uint8_t has_pre_fps;
    uint8_t use_anim_array;
};

struct TmMotionPostInput {
    int32_t resolved_motion;
    int32_t class_id;
    int32_t skin_mesh_type;
    int32_t weapon_type_index;
    int32_t weapon_type_l;
    int32_t mount_skin_mesh_type;
    int32_t motion_count;
    float max_speed;
    float scale;
    float mount_scale;
    uint32_t base_table_speed;
    uint32_t mount_table_speed;
    int32_t table_sound_14;
    int16_t face_mesh;
    int8_t mantua;
    int8_t mount;
    int8_t freeze;
    uint8_t double_attack;
    uint8_t is_focused;
    uint8_t is_human_branch;
};

struct TmMotionPostOutput {
    uint32_t skin_fps;
    uint32_t mount_fps;
    int32_t post_mantua_anim;
    float sword_effect_len_mult;
    int32_t primary_sound_id;
    int32_t secondary_sound_id;
    uint8_t has_mount_fps;
    uint8_t clear_swing_fire_gold;
    uint8_t update_sword_swing;
    uint8_t reset_motion_count;
};

struct TmAniFrameSoundInput {
    int32_t motion;
    uint32_t frame_offset;
    int32_t skin_mesh_type;
    int32_t class_id;
    int32_t walk_snd_index;
    float pos_x;
    float pos_y;
    float scale;
    int32_t table_base_sound;
    int16_t face_mesh;
    int16_t head_mesh;
    uint8_t is_focused;
    uint8_t hide;
    uint8_t in_water;
    uint8_t reserved;
};

struct TmArrowStepInput {
    float start_pos[3];
    float target_pos[3];
    float arc_height;
    uint32_t start_time_ms;
    uint32_t server_time_ms;
    uint32_t lifetime_ms;
    int32_t proj_type;
    int32_t level;
};

struct TmArrowStepOutput {
    float current_pos[3];
    float beam_tail_pos[3];
    float rot_pos1[2];
    float rot_pos2[2];
    float rot_pos3[2];
    float yaw_angle;
    float pitch_angle;
    float progress;
    uint32_t effect_tex_index;
    uint32_t trail_color_argb;
    uint8_t is_spiral_mode;
    uint8_t arrived;
    uint8_t beam_active;
    uint8_t reserved;
};

static_assert(sizeof(TmMotionRemapInput) == 44, "TmMotionRemapInput C ABI size mismatch");
static_assert(sizeof(TmMotionRemapOutput) == 32, "TmMotionRemapOutput C ABI size mismatch");
static_assert(sizeof(TmMotionPostInput) == 60, "TmMotionPostInput C ABI size mismatch");
static_assert(sizeof(TmMotionPostOutput) == 28, "TmMotionPostOutput C ABI size mismatch");
static_assert(sizeof(TmAniFrameSoundInput) == 44, "TmAniFrameSoundInput C ABI size mismatch");
static_assert(sizeof(TmArrowStepInput) == 48, "TmArrowStepInput C ABI size mismatch");
static_assert(sizeof(TmArrowStepOutput) == 72, "TmArrowStepOutput C ABI size mismatch");

float tmclient_entities_compute_race_scale(int16_t race_item_index, float current_scale, int16_t special_3);

uint32_t tmclient_entities_compute_walk_fps(float max_speed, float scale);

int32_t tmclient_entities_remap_motion(const TmMotionRemapInput* input, TmMotionRemapOutput* out);

int32_t tmclient_entities_resolve_post_motion(const TmMotionPostInput* input, TmMotionPostOutput* out);

int32_t tmclient_entities_parse_anisound_table(
    const uint8_t* raw_bytes,
    size_t raw_len,
    uint32_t* out_mob_speed,
    uint32_t* out_mob_ani,
    uint32_t* out_mob_sound,
    uint32_t* out_ext_speed,
    uint32_t* out_ext_ani);

int32_t tmclient_entities_lookup_frame_sound(const TmAniFrameSoundInput* input);

uint32_t tmclient_entities_arrow_lifetime_ms(float dx, float dy, float dz, int32_t proj_type, int32_t level);

int32_t tmclient_entities_arrow_type151_color(int32_t level, uint32_t* out_color);

int32_t tmclient_entities_step_arrow(const TmArrowStepInput* input, TmArrowStepOutput* out);

size_t tmclient_entities_step_arrows_batch(
    const TmArrowStepInput* inputs,
    TmArrowStepOutput* outputs,
    size_t count,
    uint32_t server_time_ms);

} // extern "C"
