#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmW11AppConfig {
    int16_t version;
    int16_t raw_config[14];
    int16_t pad0;
    int32_t res_index;
    uint32_t screen_width;
    uint32_t screen_height;
    uint32_t color_bit;
    int32_t font_size;
    int32_t sound_level;
    int32_t music_level;
    int32_t bright;
    int32_t cursor_type;
    int32_t play_demo;
    int32_t fullscreen;
    int32_t camera_rot;
    int32_t dxt_enabled;
    int32_t key_type;
    int32_t smooth;
};

struct TmW11GroupSchedule {
    int32_t admit_group;
    int32_t max_group;
    int32_t active_groups;
    int32_t daily_channel[10];
};

struct TmW11DemoActorRecord {
    int32_t equip[6];
    int32_t sanc;
    int32_t mount;
    float pos[2];
    float target[2];
    int32_t angle_deg;
    int32_t speed;
    int32_t human_ani;
};

struct TmW11PanelTransitionOutcome {
    uint32_t visible_mask;
    uint32_t actions;
    int32_t inv_grid_mode;
    uint8_t equip_grid_default;
    uint8_t esc_action_code;
    uint8_t pad[2];
};

struct TmW11FieldTransitionTimers {
    uint32_t quit_game_ms;
    uint32_t last_logout_ms;
    uint32_t last_sel_server_ms;
    uint32_t last_town_ms;
    uint32_t last_resurrect_ms;
    uint32_t last_teleport_ms;
    uint32_t last_relo_ms;
    uint32_t last_whisper_ms;
};

struct TmW11MouseSampleInput {
    int32_t raw_lx;
    int32_t raw_ly;
    int32_t raw_lz;
    int32_t last_buttons[3];
    uint8_t raw_rgb_buttons[3];
    uint8_t camera_rot;
    uint8_t imgui_capture_mouse;
    uint8_t alt_down;
    uint8_t active_wb;
    uint8_t pad;
};

struct TmW11MouseSampleOutput {
    int32_t dx;
    int32_t dy;
    int32_t wheel;
    int32_t viewchange;
    int32_t buttons[3];
    uint8_t l_pressed;
    uint8_t l_released;
    uint8_t r_pressed;
    uint8_t r_released;
};

struct TmW11CameraStepInput {
    int32_t scene_type;
    int16_t play_demo;
    int8_t mount;
    uint8_t has_my_human;
    uint8_t has_ground;
    uint8_t alt_down;
    uint8_t btn1_down;
    uint8_t btn2_down;
    int32_t con_stat;
    int32_t mount_skin_mesh_type;
    int16_t mount_index;
    int16_t pad;
    int32_t quater_view;
    int32_t earth_level;
    int32_t dx;
    int32_t dy;
    int32_t wheel;
    uint32_t server_time;
    uint32_t set_time;
    float vertical_angle;
    float horizon_angle;
    float back_vertical_angle;
    float back_horizon_angle;
    float sight_length;
    float want_length;
    float max_cam_len;
};

struct TmW11CameraStepOutput {
    float vertical_angle;
    float horizon_angle;
    float back_vertical_angle;
    float back_horizon_angle;
    float sight_length;
    float want_length;
    float min_close;
};

struct TmW11MissionResourceInit {
    float panel_pos_x;
    float panel_pos_y;
    uint32_t cost_text_color;
    uint16_t char_id;
    uint16_t pad;
    int8_t carry_pos[8];
};

struct TmW11MissionVolumeSlot {
    uint32_t have_volume;
    uint32_t need_volume[2];
};

static_assert(sizeof(TmW11AppConfig) == 92, "TmW11AppConfig C ABI size mismatch");
static_assert(sizeof(TmW11GroupSchedule) == 52, "TmW11GroupSchedule C ABI size mismatch");
static_assert(sizeof(TmW11DemoActorRecord) == 60, "TmW11DemoActorRecord C ABI size mismatch");
static_assert(sizeof(TmW11PanelTransitionOutcome) == 16, "TmW11PanelTransitionOutcome C ABI size mismatch");
static_assert(sizeof(TmW11FieldTransitionTimers) == 32, "TmW11FieldTransitionTimers C ABI size mismatch");
static_assert(sizeof(TmW11MouseSampleInput) == 32, "TmW11MouseSampleInput C ABI size mismatch");
static_assert(sizeof(TmW11MouseSampleOutput) == 32, "TmW11MouseSampleOutput C ABI size mismatch");
static_assert(sizeof(TmW11CameraStepInput) == 80, "TmW11CameraStepInput C ABI size mismatch");
static_assert(sizeof(TmW11CameraStepOutput) == 28, "TmW11CameraStepOutput C ABI size mismatch");
static_assert(sizeof(TmW11MissionResourceInit) == 24, "TmW11MissionResourceInit C ABI size mismatch");
static_assert(sizeof(TmW11MissionVolumeSlot) == 12, "TmW11MissionVolumeSlot C ABI size mismatch");

enum TmW11PanelBit : uint32_t {
    TM_W11_PNL_INVEN = 1u << 0,
    TM_W11_PNL_CHAR = 1u << 1,
    TM_W11_PNL_SKILL = 1u << 2,
    TM_W11_PNL_SKILLM = 1u << 3,
    TM_W11_PNL_SHOP = 1u << 4,
    TM_W11_PNL_CARGO = 1u << 5,
    TM_W11_PNL_CARGO1 = 1u << 6,
    TM_W11_PNL_TRADE = 1u << 7,
    TM_W11_PNL_AUTOTRADE = 1u << 8,
    TM_W11_PNL_ITEMMIX = 1u << 9,
    TM_W11_PNL_ITEMMIX4 = 1u << 10,
    TM_W11_PNL_HELLGATE = 1u << 11,
    TM_W11_PNL_GAMBLE = 1u << 12,
    TM_W11_PNL_MRMIX = 1u << 13,
    TM_W11_PNL_MISSION = 1u << 14,
    TM_W11_PNL_PORTAL = 1u << 15,
    TM_W11_PNL_PARTY = 1u << 16,
    TM_W11_PNL_SYSTEM = 1u << 17,
    TM_W11_PNL_INPUTGOLD = 1u << 18,
    TM_W11_PNL_HELP = 1u << 19,
    TM_W11_PNL_QUEST = 1u << 20,
    TM_W11_PNL_PGT = 1u << 21,
    TM_W11_PNL_FIREWORK = 1u << 22,
    TM_W11_PNL_TOTO = 1u << 23,
    TM_W11_PNL_MSG = 1u << 24,
    TM_W11_PNL_SERVER = 1u << 25,
    TM_W11_PNL_MSGBOX = 1u << 26,
    TM_W11_PNL_QOL = 1u << 27,
    TM_W11_PNL_WEB = 1u << 28,
};

enum TmW11PanelAction : uint32_t {
    TM_W11_ACT_CLEAR_COMBINE = 1u << 0,
    TM_W11_ACT_CLEAR_COMBINE4 = 1u << 1,
    TM_W11_ACT_CLEAR_MRMIX = 1u << 2,
    TM_W11_ACT_CLEAR_MISSION = 1u << 3,
    TM_W11_ACT_DETACH_CURSOR = 1u << 4,
    TM_W11_ACT_CLOSE_INPUT_COIN = 1u << 5,
    TM_W11_ACT_CLOSE_AUTOTRADE = 1u << 6,
    TM_W11_ACT_CLOSE_TRADE = 1u << 7,
    TM_W11_ACT_CLOSE_GAMBLE = 1u << 8,
    TM_W11_ACT_CLOSE_SHOP = 1u << 9,
    TM_W11_ACT_PLAY_SFX_51 = 1u << 10,
    TM_W11_ACT_SEND_CLOSE_TRADE = 1u << 11,
    TM_W11_ACT_POS_INVEN_RIGHT = 1u << 12,
};

int32_t tmclient_w11_decode_app_config(
    const uint8_t* raw_ptr,
    size_t raw_len,
    int32_t default_fullscreen,
    TmW11AppConfig* out_cfg);

int32_t tmclient_w11_encode_app_config(
    int16_t version,
    const int16_t* raw_words_14,
    uint8_t* out_30_bytes,
    size_t out_cap);

int32_t tmclient_w11_resolve_resolution(
    int32_t raw_res_index,
    uint32_t* out_w,
    uint32_t* out_h,
    uint32_t* out_bpp);

int32_t tmclient_w11_adjust_mipmap_vram(uint32_t mem_mb, int32_t cur_mipmap);
int32_t tmclient_w11_sound_volume_db(int32_t sound_level);
int32_t tmclient_w11_bgm_volume_db(int32_t music_level);

int32_t tmclient_w11_trim_music_line(
    const uint8_t* line_ptr,
    size_t line_len,
    uint8_t* out_buf,
    size_t out_cap);

int32_t tmclient_w11_compute_group_schedule(
    const int32_t* counts_11,
    const uint8_t* has_url_11,
    const uint8_t* sub_counts_10,
    uint16_t day_of_month,
    TmW11GroupSchedule* out_sched);

int32_t tmclient_w11_map_group_row(int32_t active_groups, int32_t row, const int32_t* counts_11);
int32_t tmclient_w11_is_castle(int32_t week, int32_t server_idx);
int32_t tmclient_w11_eval_channel_castle(
    int32_t asp_week,
    int32_t asp_day,
    int32_t fallback_week,
    int32_t channel_num);

int32_t tmclient_w11_format_channel_label(
    const uint8_t* group_name,
    const uint8_t* sub_name,
    int32_t channel_num,
    int32_t user_count,
    uint8_t* out_buf,
    size_t out_cap);

int32_t tmclient_w11_decode_demo_actors(
    const uint8_t* bytes_ptr,
    size_t bytes_len,
    TmW11DemoActorRecord* out_actors,
    size_t actor_cap);

int32_t tmclient_w11_eval_login_attempt(
    uint32_t now_ms,
    uint32_t last_send_ms,
    const uint8_t* id_cstr,
    const uint8_t* pw_cstr,
    uint16_t* out_msg);

uint32_t tmclient_w11_server_panel_argb(
    uint32_t start_ms,
    uint32_t now_ms,
    uint32_t term_ms,
    int32_t fade_out,
    int32_t play_demo);

int32_t tmclient_w11_login_panel_argb(
    uint32_t start_ms,
    uint32_t now_ms,
    uint32_t term_ms,
    int32_t fade_out,
    uint32_t* out_argb);

int32_t tmclient_w11_push_virtual_key(
    const uint8_t* keybuf_10,
    uint8_t* keypass_10,
    uint8_t* mask_out_10,
    int32_t button_idx);

int32_t tmclient_w11_validate_char_name(
    const uint8_t* raw_cstr,
    const uint8_t* filtered_cstr,
    uint16_t* out_err_msg);

int32_t tmclient_w11_validate_char_slot(int32_t slot);

int32_t tmclient_w11_toggle_inventory(
    uint32_t visible_mask,
    uint32_t present_mask,
    TmW11PanelTransitionOutcome* out);

int32_t tmclient_w11_eval_panel_transition(
    uint32_t visible_mask,
    uint32_t present_mask,
    uint8_t kind,
    int32_t show,
    int32_t extra_guard,
    TmW11PanelTransitionOutcome* out);

int32_t tmclient_w11_init_mission_resource(
    uint16_t char_id,
    float width_ratio,
    float height_ratio,
    uint16_t opcode,
    TmW11MissionResourceInit* out_init,
    uint8_t* out_pkt_88,
    size_t pkt_cap);

int32_t tmclient_w11_validate_combine_slots(
    int32_t combine_mode_or_tiny,
    const int16_t* item_indices_8,
    const int8_t* carry_pos_8,
    uint16_t* out_err);

int32_t tmclient_w11_apply_key_transition(
    int32_t* keys_256,
    size_t keys_cap,
    uint32_t key_code,
    int32_t is_down,
    int32_t has_obj_mgr);

int32_t tmclient_w11_normalize_mouse_sample(
    const TmW11MouseSampleInput* input,
    TmW11MouseSampleOutput* out);

int32_t tmclient_w11_step_camera(
    const TmW11CameraStepInput* input,
    TmW11CameraStepOutput* out);

int32_t tmclient_w11_resolve_ctrl_accel(uint32_t vk, int32_t ctrl_down);

int32_t tmclient_w11_is_transition_locked(
    uint32_t server_time,
    const TmW11FieldTransitionTimers* timers);

uint8_t tmclient_w11_eval_esc_cascade(uint32_t visible_mask);

int32_t tmclient_w11_next_chat_metrics(
    int32_t current_size,
    float height_ratio,
    int32_t* out_next_size,
    float* out_px_height,
    int32_t* out_vis_count);

int32_t tmclient_w11_resolve_short_skill(uint8_t ch, int32_t belt3_visible);

int32_t tmclient_w11_resolve_numpad_emote(
    uint32_t vk,
    int32_t mounted,
    int32_t dead,
    int32_t send_motion,
    int32_t cur_motion);

int32_t tmclient_w11_validate_mission_combine(
    uint16_t char_id,
    uint16_t opcode,
    int32_t mission_no,
    const int32_t* params_6,
    const uint8_t* items_64,
    const int8_t* carry_8,
    const TmW11MissionVolumeSlot* volumes_8,
    uint8_t* out_pkt_88,
    size_t pkt_cap);

} // extern "C"
