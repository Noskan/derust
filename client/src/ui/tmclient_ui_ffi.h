#pragma once

#include <cstddef>
#include <cstdint>

struct TmSTextResultC
{
	int32_t changed;
	int32_t split_active;
	int32_t check_zero_flag;
	uint32_t seg_colors[4];
	uint8_t primary[256];
	uint8_t seg2[256];
	uint8_t seg3[256];
	uint8_t seg4[256];
};
static_assert(sizeof(TmSTextResultC) == 1052, "TmSTextResultC ABI mismatch");

struct TmListBoxAddPlanC
{
	int32_t evict_head;
	int32_t new_num_item;
	int32_t new_start_idx;
	int32_t update_scroll_max;
	int32_t scroll_max;
	int32_t update_scroll_pos;
	int32_t scroll_pos;
	int32_t stamp_time;
};
static_assert(sizeof(TmListBoxAddPlanC) == 32, "TmListBoxAddPlanC ABI mismatch");

struct TmHudEvalInC
{
	int64_t exp;
	uint32_t un_flag;
	int32_t fake_exp;
	int32_t rmb_count;
	int32_t cargo_coin;
	int32_t bet_coin;
	int32_t weather;
	int32_t weapon_damage;
	int32_t pos_x;
	int32_t pos_y;
	int32_t human_class;
	int32_t mount_skin_mesh_type;
	float current_max_speed;
	uint16_t total_kill;
	int16_t orig_face_s_index;
	int16_t helm_index;
	int16_t score_bonus;
	int16_t special_bonus;
	int16_t skill_bonus;
	int16_t resist[4];
	int8_t select_short_skill;
	int8_t short_skills[20];
	uint8_t mount_dead;
	uint8_t only_move;
	uint8_t face_mesh;
	int8_t speed_up;
	int8_t speed_down;
	int8_t freeze;
	uint8_t has_mantua;
	uint8_t mantua_skin0;
	uint8_t mounted;
	uint8_t mount_mesh0;
	uint8_t running;
	uint8_t pad0[4];
};
static_assert(sizeof(TmHudEvalInC) == 112, "TmHudEvalInC ABI mismatch");

struct TmHudEvalOutC
{
	int64_t next_level_exp;
	int32_t hp_bar_tex;
	int32_t clamped_hp;
	int32_t max_hp;
	int32_t mp;
	int32_t max_mp;
	int32_t class_tier;
	int32_t char_face_tex_idx;
	int32_t sl_panel_tex_idx;
	int32_t display_level;
	int32_t fake_exp_pct;
	uint32_t fake_exp_color;
	int32_t lamps[3];
	int32_t bars_max[10];
	int32_t bars_cur[10];
	int32_t mastery_caps[4];
	int32_t caption_msg_indices[7];
	int32_t skill_damage;
	float new_max_speed;
	int32_t speed_int;
	int32_t attack_speed_pct;
	int32_t critical_tenths;
	int32_t kingdom_flag_tex_idx;
	int16_t resists_display[4];
	int16_t sec_mortal[24];
	int16_t sec_sephira[12];
	int16_t belt_passive[8];
	uint8_t pre_class;
	uint8_t resolved_class;
	uint8_t has_exp_hud;
	uint8_t exp_hold_visible;
	uint8_t sl_panel_visible;
	uint8_t skill_dam_tinted;
	uint8_t kingdom_flag_visible;
	uint8_t mount_run_enabled;
	uint8_t mount_run_selected;
	uint8_t pad0[3];
};
static_assert(sizeof(TmHudEvalOutC) == 320, "TmHudEvalOutC ABI mismatch");

struct TmHudAffectsOutC
{
	uint32_t active_mask;
	uint32_t has_slot0_color;
	uint32_t slot0_food_color;
	int32_t icon_tex[32];
	int32_t rental_free_days[32];
	int8_t label_type_idx[32];
	uint8_t is_rental[32];
};
static_assert(sizeof(TmHudAffectsOutC) == 332, "TmHudAffectsOutC ABI mismatch");

struct TmCameraPresetC
{
	int32_t new_mode;
	float vertical_angle;
	float horizon_angle;
	float sight_length;
	float cam_height;
};
static_assert(sizeof(TmCameraPresetC) == 20, "TmCameraPresetC ABI mismatch");

struct TmCcSyncC
{
	int32_t game_auto;
	int32_t position_mode;
	int32_t anchor_x;
	int32_t anchor_y;
	int32_t hp_threshold;
	int32_t mount_threshold;
	int32_t potion_mode;
	int32_t skill_belt_page;
	int32_t main_btn_tex;
	int32_t main_btn_ui_str_idx;
	int32_t potion_btn_tex;
	int32_t pos_btn_tex;
	uint8_t sub_buttons_visible;
	uint8_t reset_auto_target;
	uint8_t reset_attack_delay;
	uint8_t has_chat_notice;
	uint8_t percent_label[16];
	uint8_t tooltip[64];
	uint8_t chat_notice[128];
};
static_assert(sizeof(TmCcSyncC) == 260, "TmCcSyncC ABI mismatch");

extern "C" {

int32_t tmclient_ui_stext_format(
	const uint8_t* raw_ptr,
	int8_t comma_mode,
	int32_t check_zero,
	const uint8_t* cur_primary_ptr,
	TmSTextResultC* out_res);

uint32_t tmclient_ui_bright_text_color(uint32_t color, int32_t bright);

int32_t tmclient_ui_listbox_plan_add(
	int32_t num_item,
	int32_t max_count,
	int32_t visible_count,
	int32_t start_idx,
	int32_t editable,
	int32_t has_scrollbar,
	int32_t set_time_nonzero,
	TmListBoxAddPlanC* out_plan);

int32_t tmclient_ui_listbox_plan_delete(
	int32_t num_item,
	int32_t target_idx,
	int32_t* out_new_num);

int32_t tmclient_ui_eval_hud_score(
	const uint8_t* mob_ptr,
	const uint8_t* item_list_bytes,
	const uint8_t* spell_bytes,
	const TmHudEvalInC* inp_ptr,
	TmHudEvalOutC* out_ptr);

int32_t tmclient_ui_eval_affects_soa(
	const uint16_t* us_affect32,
	const uint8_t* st_affect32_bytes,
	int32_t cur_year,
	int32_t cur_days,
	TmHudAffectsOutC* out_ptr);

int32_t tmclient_ui_eval_skill_belts(
	const int8_t* short_skills20,
	int8_t select_short_skill,
	int16_t* out_bar1_10,
	int16_t* out_bar2_10,
	int8_t* out_highlight);

int32_t tmclient_ui_eval_camera(
	int32_t cur_mode,
	int32_t target_mode,
	int32_t is_dungeon,
	int32_t pos_x,
	int32_t pos_y,
	float max_cam_len,
	TmCameraPresetC* out_cam);

int32_t tmclient_ui_cc_mutate(
	int32_t op,
	int32_t arg,
	int32_t has_pos,
	int32_t pos_x,
	int32_t pos_y,
	int32_t notify_chat,
	const uint8_t* msg_a,
	const uint8_t* msg_b,
	TmCcSyncC* inout_cc);

uint32_t tmclient_ui_chat_backdrop_color(int32_t step);
int32_t tmclient_ui_chat_backdrop_step_from_color(uint32_t color);

int32_t tmclient_ui_eval_chat_select(
	uint32_t control_id,
	const uint8_t* whisper_name_ptr,
	const uint8_t* msg_389_ptr,
	const uint8_t* btn_label_ptr,
	uint8_t* out_chat_type32,
	uint8_t* out_chat_select32);

int32_t tmclient_ui_validate_coin_input(
	const uint8_t* input_ptr,
	int32_t coin_msg_type,
	int32_t inv_coin,
	int32_t cargo_coin,
	int32_t* out_val,
	int32_t* out_status);

int32_t tmclient_ui_eval_add_special(
	size_t slot,
	int32_t is_dead,
	int16_t special_bonus,
	int16_t cur_special_val,
	uint8_t cls,
	int16_t cur_level,
	int32_t class_tier,
	const uint32_t* learned2_ptr,
	uint16_t my_id,
	uint8_t* out_pkt20);

int32_t tmclient_ui_eval_add_score(
	int16_t detail,
	int32_t is_dead,
	int16_t score_bonus,
	int32_t ctrl_held,
	uint16_t my_id,
	uint8_t* out_pkt20);

int32_t tmclient_ui_eval_page_buttons(
	int32_t is_cargo,
	size_t page,
	int16_t bag60_idx,
	int16_t bag61_idx,
	int32_t* out_tex4);

int32_t tmclient_ui_encode_rps_or_guild(
	int32_t mode,
	uint16_t char_id,
	int32_t has_btn,
	int32_t btn_selected,
	int8_t* inout_guild_flag,
	uint8_t* out_pkt);

int32_t tmclient_ui_eval_player_submenu(
	int32_t sub,
	int32_t has_my_human,
	uint16_t my_guild,
	int16_t my_guild_level,
	int32_t has_target,
	uint16_t target_guild,
	int16_t target_guild_level,
	uint8_t* out_vis16);

int32_t tmclient_ui_eval_msgbox_case84(
	const uint8_t* spell_bytes,
	uint8_t cls,
	uint8_t save_mana,
	int32_t cur_mp,
	const int16_t* special4_ptr,
	uint16_t my_id,
	int16_t next_x,
	int16_t next_y,
	int16_t dest_type,
	int16_t dest_pos,
	uint8_t* out_atk72,
	uint8_t* out_sell20);

} // extern "C"
