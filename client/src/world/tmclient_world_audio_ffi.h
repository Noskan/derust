#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmTileVisWindowC {
    int32_t cam_tile_x;
    int32_t cam_tile_y;
    int32_t min_x;
    int32_t min_y;
    int32_t max_x;
    int32_t max_y;
    int32_t quad_max_x;
    int32_t quad_max_y;
};
static_assert(sizeof(TmTileVisWindowC) == 32, "TmTileVisWindowC ABI size mismatch");

struct TmMinimapRectC {
    int32_t start_x;
    int32_t start_y;
    int32_t width;
    int32_t height;
};
static_assert(sizeof(TmMinimapRectC) == 16, "TmMinimapRectC ABI size mismatch");

struct TmGroundPickInputC {
    float ray_orig[3];
    float ray_dir[3];
    float cam_focus_xz[2];
    float offset_xy[2];
    float vertical_angle;
    float sight_length;
    int32_t auto_run;
    float prev_pick_pos[3];
};
static_assert(sizeof(TmGroundPickInputC) == 64, "TmGroundPickInputC ABI size mismatch");

struct TmHouseWaterfallOutC {
    int32_t should_spawn;
    int32_t slot_min;
    int32_t slot_max;
    float radius_len;
    float base_size;
    float unit_angle;
    float detail;
    float y_offset;
    int32_t play_sound_id;
    int32_t update_waterfall_clock;
};
static_assert(sizeof(TmHouseWaterfallOutC) == 40, "TmHouseWaterfallOutC ABI size mismatch");

struct TmGateProfileC {
    int32_t left_index;
    int32_t right_index;
    int32_t gate_type;
    float width;
    float std_minus;
    float std_plus;
    float rot_minus;
    float rot_plus;
    float detail_offset;
    uint32_t flame_argb;
};
static_assert(sizeof(TmGateProfileC) == 40, "TmGateProfileC ABI size mismatch");

struct TmGateStepOutC {
    int32_t state;
    float open_angle;
    int32_t auth;
    int32_t needs_mask_stamp;
    int32_t orient_quadrant;
    float flame_local_height;
    int32_t out_of_range;
};
static_assert(sizeof(TmGateStepOutC) == 28, "TmGateStepOutC ABI size mismatch");

struct TmTreeFrameOutC {
    uint32_t alpha_ref;
    float diffuse_rgb[3];
    float emissive_rgb[3];
    int32_t spawn_leaf;
    float leaf_height_offset;
    uint32_t leaf_color;
};
static_assert(sizeof(TmTreeFrameOutC) == 40, "TmTreeFrameOutC ABI size mismatch");

struct TmWavHeaderC {
    uint16_t format_tag;
    uint16_t channels;
    uint32_t samples_per_sec;
    uint32_t avg_bytes_per_sec;
    uint16_t block_align;
    uint16_t bits_per_sample;
    uint16_t extra_size;
    uint16_t reserved_pad;
    uint32_t data_offset;
    uint32_t data_len;
};
static_assert(sizeof(TmWavHeaderC) == 28, "TmWavHeaderC ABI size mismatch");

int32_t tmclient_world_ground_vis_window(
    float cam_x,
    float cam_z,
    float off_x,
    float off_y,
    float vert_angle,
    float horiz_angle,
    float sight_len,
    int32_t dungeon,
    int32_t scene_type,
    TmTileVisWindowC* out_win);

int32_t tmclient_world_ground_lod_ticks(
    int32_t nx,
    int32_t ny,
    int32_t cam_tile_x,
    int32_t cam_tile_y,
    int32_t* out_ticks2,
    int32_t* out_corners4);

float tmclient_world_ground_quake_y(
    float vx,
    float vz,
    float eff_x,
    float eff_y,
    float eff_h,
    uint32_t eff_start,
    uint32_t now);

uint32_t tmclient_world_ground_voodoo_color(uint32_t raw_argb, float lr, float lg, float lb);

int32_t tmclient_world_ground_minimap_rect(
    float focus_x,
    float focus_y,
    float off_x,
    float off_y,
    int32_t dyn_w,
    int32_t dyn_h,
    float scale,
    TmMinimapRectC* out_rect);

int32_t tmclient_world_ground_minimap_slot(
    int32_t chunk_x,
    int32_t chunk_y,
    int32_t nx,
    int32_t ny,
    int32_t* out_map_xy2,
    int32_t* out_px_xy2);

int32_t tmclient_world_ground_clamp_pick_window(
    int32_t cam_local_x,
    int32_t cam_local_y,
    int32_t* out_bounds4);

int32_t tmclient_world_ground_pick_ray(
    const TmGroundPickInputC* input,
    const uint8_t* tiles_12b_4096,
    const int8_t* mask_128x128,
    float* out_hit_xyz3);

int32_t tmclient_world_ground_pick_tile_2m(
    int32_t k,
    int32_t j,
    float off_x,
    float off_y,
    const uint8_t* tiles_12b_4096,
    const int8_t* mask_128x128,
    const float* ray_orig3,
    const float* ray_dir3,
    float* out_quad_verts12,
    float* out_hit_xyz3);

int16_t tmclient_world_house_water_index(uint32_t obj_type);

int32_t tmclient_world_house_wheel_offsets(float angle, float* out_pos1_xy, float* out_pos2_xy);

int32_t tmclient_world_house_roof_fade(
    int8_t house_type,
    int32_t open_house,
    const float* pos_focus_xy4,
    uint32_t* out_dest_blend);

float tmclient_world_house_windmill_angle(uint32_t server_time);

int32_t tmclient_world_house_waterfall_step(
    const int32_t* meta5,
    uint32_t server_time,
    const float* floats7,
    uint32_t* inout_lp,
    TmHouseWaterfallOutC* out_step);

int32_t tmclient_world_gate_resolve_profile(
    int16_t item_index,
    int32_t mesh_index,
    TmGateProfileC* out_profile);

int32_t tmclient_world_gate_transition(
    int32_t new_state,
    int32_t right_index,
    uint32_t server_time,
    int32_t* inout_state,
    uint32_t* inout_last_time);

int32_t tmclient_world_gate_step(
    const int32_t* ints4,
    const uint32_t* times2,
    const float* floats5,
    TmGateStepOutC* out_step);

int32_t tmclient_world_gate_hit_ray(
    const TmGateProfileC* profile,
    int32_t state,
    const float* gate_xyz3,
    float angle,
    const float* ray_orig3,
    const float* ray_dir3);

int32_t tmclient_world_tree_resolve_look(
    int32_t obj_type,
    int32_t spring_tree,
    uint16_t* out_mesh0,
    uint16_t* out_skin0);

int32_t tmclient_world_tree_war_clan_swap(int32_t is_field_scene, uint32_t obj_type, int8_t war_clan);

int32_t tmclient_world_tree_evaluate_frame(
    const uint32_t* meta6,
    const float* rgb9,
    TmTreeFrameOutC* out_frame);

int32_t tmclient_world_ship_move_to(
    float cur_x,
    float cur_y,
    float target_x,
    float target_y,
    float* inout_cur_angle,
    float* out_move_to_angle);

int32_t tmclient_world_sun_evaluate(
    const int32_t* ints4,
    const float* floats5,
    int32_t* out_in_vp,
    float* out_dir3,
    float* out_quads_48f);

int32_t tmclient_audio_wav_scan(
    const uint8_t* bytes,
    size_t len,
    TmWavHeaderC* out_hdr,
    uint8_t* out_extra,
    size_t extra_cap);

size_t tmclient_audio_wav_fill_pcm(
    const uint8_t* wav_bytes,
    size_t wav_len,
    size_t data_offset,
    size_t data_len,
    uint16_t bits_per_sample,
    uint8_t* dst_buf,
    size_t dst_len,
    int32_t repeat_loop);

int32_t tmclient_audio_clamp_volume(int32_t vol);

int32_t tmclient_audio_is_any_playing(const uint32_t* statuses, size_t count);

int32_t tmclient_audio_select_channel_lru(
    const uint32_t* statuses,
    const uint64_t* last_ticks,
    size_t count);

int32_t tmclient_audio_parse_sound_list(
    const uint8_t* text_bytes,
    size_t text_len,
    uint8_t* out_paths_512x256,
    int32_t* out_channels_512);

int32_t tmclient_audio_bgm_resolve_bon_path(
    const char* media_path_cstr,
    uint8_t* out_bon_buf,
    size_t out_cap);

int32_t tmclient_audio_bgm_decode_bon(uint8_t* buf, size_t len);

int32_t tmclient_audio_bgm_select_channel(
    int32_t bgm_flag,
    int32_t channel_num,
    int32_t* inout_cur_channel);

} // extern "C"
