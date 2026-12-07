#pragma once

#include <cstddef>
#include <cstdint>
#include "common/Structures.h"

struct TmMountLookC
{
	int16_t mesh0;
	int16_t skin0;
	int16_t mesh1;
	int16_t skin1;
	int16_t mesh2;
	int16_t skin2;
};

struct TmMountSancC
{
	uint8_t sanc0;
	uint8_t sanc1;
	uint8_t sanc2;
};

struct TmResolvedHumanEquipC
{
	int16_t head_index;
	int16_t helm_index;
	int16_t citizen;
	int16_t familiar;
	int16_t costume;
	int16_t fam_count;
	int16_t mantua_index;
	uint16_t mantua_skin;
	int8_t legend;
	int8_t mantua;
	int8_t mantua_legend;
	int8_t mantua_sanc;
	int8_t damage_rate;
	int8_t mounted;
	int8_t last_mount;
	uint8_t play_sound_276;
	int32_t mount_dead;
	int32_t mount_skin_mesh_type;
	int16_t mount_index;
	int16_t pad0;
	float mount_scale;
	int32_t mount_hp;
	int32_t mount_max_hp;
	HUMAN_LOOKINFO look;
	SANC_INFO sanc_info;
	SANC_INFO color_info;
	TmMountLookC mount_look;
	TmMountSancC mount_sanc;
	TmMountSancC mount_old_sanc;
	uint16_t pad1;
};
static_assert(sizeof(TmResolvedHumanEquipC) == 132, "TmResolvedHumanEquipC ABI mismatch");

struct TmHumanAffectFlagsC
{
	int8_t poison;
	int8_t haste;
	int8_t assert_flag;
	int8_t freeze;
	int8_t slow_slash;
	int8_t power_up;
	int8_t speed_up;
	int8_t speed_down;
	int8_t shield;
	int8_t cancel;
	int8_t aurora;
	int8_t weapon;
	int8_t skill_amp;
	int8_t lighten;
	int8_t waste;
	int8_t protector;
	int8_t enchant;
	int8_t shadow;
	int8_t life_drain;
	int8_t dodge;
	int8_t hunters_vision;
	int8_t over_exp;
	int8_t god_cos;
	int8_t mana_control;
	int8_t immunity;
	int8_t armor_class;
	int8_t coin_armor;
	int8_t elimental;
	int8_t cant_move;
	int8_t critical_armor;
	int8_t soul;
	int8_t cant_attk;
	int8_t shield2;
	int8_t avatar;
	int8_t dilpunch_jewel;
	int8_t moonlight_jewel;
	int8_t jewel_glasses;
	int8_t blood_jewel;
	int8_t red_jewel;
	int32_t skill_black;
	int32_t swing_hand_effect;
	int8_t swing_magic_right;
	int8_t swing_magic_left;
};
static_assert(sizeof(TmHumanAffectFlagsC) == 52, "TmHumanAffectFlagsC ABI mismatch");

struct TmHumanMoveStateC
{
	uint8_t is_dead;
	uint8_t is_my_human;
	uint8_t is_field_scene;
	int8_t only_move;
	int8_t same_height;
	uint8_t pad0[3];
	int32_t sliding;
	float max_speed;
	int32_t last_route_index;
	float progress_rate;
	int32_t target_x;
	int32_t target_y;
	int32_t max_route_index;
	uint8_t route_bytes[48];
	TMVector2 route_table[48];
};
static_assert(sizeof(TmHumanMoveStateC) == 468, "TmHumanMoveStateC ABI mismatch");

struct TmGetRouteIoC
{
	uint16_t entity_id;
	uint16_t last_stop_opcode;
	uint8_t is_my_human;
	uint8_t has_recent_quit_or_teleport_6s;
	int8_t last_move_stop;
	uint8_t pad0;
	int32_t scene_type;
	float pos_x;
	float pos_y;
	float max_speed;
	int32_t my_human_speed;
	float progress_rate;
	int32_t last_route_index;
	int32_t cur_target_x;
	int32_t cur_target_y;
	int32_t last_send_target_x;
	int32_t last_send_target_y;
	uint32_t old_move_packet_time;
	int32_t vec_my_next_x;
	int32_t vec_my_next_y;
	int32_t move_stop_last_x;
	int32_t move_stop_last_y;
	int32_t move_stop_next_x;
	int32_t move_stop_next_y;
	int32_t has_wire_pkt;
	uint8_t wire_pkt52[52];
	int32_t fire_scene_action;
	int32_t fire_self_action;
	uint8_t action_pkt52[52];
};
static_assert(sizeof(TmGetRouteIoC) == 196, "TmGetRouteIoC ABI mismatch");

struct TmTargetHpC
{
	int16_t hp;
	int16_t max_hp;
	int16_t mp;
	int16_t max_mp;
	uint32_t big_hp;
	uint32_t max_big_hp;
	int8_t damage_rate;
	uint8_t pad0[3];
};
static_assert(sizeof(TmTargetHpC) == 20, "TmTargetHpC ABI mismatch");

struct TmVisibleHumanEntityC
{
	uint32_t id;
	int32_t x;
	int32_t y;
	int32_t class_id;
	int16_t head_index;
	uint16_t guild;
	int8_t mantua;
	uint8_t flags;
};
static_assert(sizeof(TmVisibleHumanEntityC) == 24, "TmVisibleHumanEntityC ABI mismatch");

struct TmAutoHuntStateC
{
	int32_t game_auto_mode;
	int32_t hp_pct_threshold;
	int32_t mount_pct_threshold;
	int32_t auto_hp_mp_mode;
	int32_t position_mode;
	int32_t anchor_x;
	int32_t anchor_y;
	uint32_t auto_target_id;
	uint32_t scene_attack_delay;
	uint32_t human_attack_delay;
	uint32_t old_attack_time;
	uint16_t progress;
	uint8_t motion_index;
	uint8_t pad0;
	int32_t skill_belt_switch;
	int32_t vec_my_next_x;
	int32_t vec_my_next_y;
};
static_assert(sizeof(TmAutoHuntStateC) == 60, "TmAutoHuntStateC ABI mismatch");

struct TmAutoHuntCtxC
{
	uint32_t my_id;
	uint16_t scene_id;
	uint16_t war_guild;
	int32_t my_x;
	int32_t my_y;
	int32_t last_send_target_x;
	int32_t last_send_target_y;
	int32_t move_stop_next_x;
	int32_t move_stop_next_y;
	int32_t my_motion;
	uint32_t server_time;
	int8_t my_mantua;
	uint8_t my_merchant_nibble;
	uint8_t my_hide;
	uint8_t my_die;
	uint8_t my_delay_del;
	uint8_t my_skill_black;
	uint8_t my_jewel_glasses;
	uint8_t my_in_town;
	uint8_t has_pending_transition;
	uint8_t pk_enabled;
	uint8_t castle_war;
	uint8_t shift_held;
	int8_t short_skills[20];
	uint32_t skill_last_time[248];
	STRUCT_AFFECT my_affects[32];
};
static_assert(sizeof(TmAutoHuntCtxC) == 1320, "TmAutoHuntCtxC ABI mismatch");

extern "C" {

int32_t tmclient_scene_resolve_packet_mob_item(
	const uint8_t* item_list_bytes,
	const uint8_t* equip16_bytes,
	uint16_t total_kill,
	int8_t prev_mounted,
	int16_t prev_mantua_index,
	uint16_t prev_mantua_skin,
	int8_t prev_mantua_legend,
	int8_t prev_mantua_sanc,
	uint8_t is_my_human,
	TmResolvedHumanEquipC* out_res);

int32_t tmclient_scene_resolve_packet_equip_item(
	const uint8_t* item_list_bytes,
	const uint16_t* s_equip16_ptr,
	uint16_t total_kill,
	TmResolvedHumanEquipC* inout_res);

void tmclient_scene_mirror_dual_wield(
	const uint8_t* item_list_bytes,
	int16_t equip6_idx,
	HUMAN_LOOKINFO* inout_look,
	SANC_INFO* inout_sanc);

void tmclient_scene_apply_color_item(
	SANC_INFO* inout_sanc,
	SANC_INFO* inout_color,
	const uint8_t* equip2_16_ptr);

void tmclient_scene_apply_mount_costume(
	uint32_t index,
	TmMountLookC* inout_look,
	TmMountSancC* inout_sanc,
	TmMountSancC* inout_old_sanc,
	int32_t* inout_skin_type,
	float* inout_scale);

void tmclient_scene_check_affect(
	const uint16_t* us_affect32_ptr,
	const STRUCT_AFFECT* st_affect32_ptr,
	int32_t class_id,
	int16_t face_mesh,
	int16_t left_index,
	int16_t right_index,
	int8_t has_shield,
	TmHumanAffectFlagsC* inout_flags);

int32_t tmclient_scene_update_affect(
	const STRUCT_AFFECT* inc_affect32_ptr,
	STRUCT_AFFECT* inout_cur_affect32_ptr,
	uint32_t* inout_start_times32_ptr,
	TmHumanAffectFlagsC* inout_flags,
	uint32_t server_time,
	int32_t year,
	int32_t days,
	uint32_t* inout_event_time);

int32_t tmclient_scene_affect_skill_type(int32_t affect_type);

void tmclient_scene_step_affect_blink(
	int32_t s_time,
	int32_t n_time,
	uint32_t server_time,
	uint32_t* inout_blink_time,
	int32_t* inout_visible);

int32_t tmclient_scene_generate_route_table(
	int32_t sx,
	int32_t sy,
	const uint8_t* route_ptr,
	size_t route_cap,
	TMVector2* out_table48_ptr);

int32_t tmclient_scene_straight_route_table(
	float pos_x,
	float pos_y,
	int32_t sx,
	int32_t sy,
	int32_t target_x,
	int32_t target_y,
	TMVector2* out_table48_ptr,
	int32_t h_pos_x,
	int32_t h_pos_y,
	int32_t h_width,
	int32_t h_height,
	const int8_t* hmap_ptr,
	int32_t max_height_diff);

int32_t tmclient_scene_change_route_buffer(
	int32_t sx,
	int32_t sy,
	TMVector2* inout_table48_ptr,
	int32_t h_pos_x,
	int32_t h_pos_y,
	int32_t h_width,
	int32_t h_height,
	const int8_t* hmap_ptr);

int32_t tmclient_scene_apply_packet_move(
	TmHumanMoveStateC* inout_move,
	int32_t pos_x,
	int32_t pos_y,
	int32_t effect,
	int32_t speed,
	const uint8_t* route24_ptr,
	int32_t target_x,
	int32_t target_y,
	int32_t h_pos_x,
	int32_t h_pos_y,
	int32_t h_width,
	int32_t h_height,
	const int8_t* hmap_ptr,
	int32_t* inout_move_stop4_ptr);

void tmclient_scene_plan_get_route(
	TmGetRouteIoC* inout_io,
	uint8_t* inout_route_bytes48,
	TMVector2* inout_route_table48,
	int32_t target_x,
	int32_t target_y,
	int32_t b_stop,
	uint32_t server_time,
	int32_t h_pos_x,
	int32_t h_pos_y,
	int32_t h_width,
	int32_t h_height,
	const int8_t* hmap_ptr,
	const int32_t* occupied_xy_ptr,
	size_t occupied_count,
	void* ground_ctx,
	int32_t (*ground_cb)(void*, int32_t, int32_t));

void tmclient_scene_compute_boss_big_hp(
	uint16_t equip13,
	int16_t score_hp,
	int16_t score_max_hp,
	uint32_t* out_big_hp,
	uint32_t* out_max_big_hp);

int32_t tmclient_scene_apply_trade_mannequin(
	uint16_t* inout_equip16,
	uint8_t* inout_equip2_16,
	uint16_t* inout_affect32,
	int16_t* inout_score_con,
	const uint8_t* trade_desc24);

int32_t tmclient_scene_resolve_create_mob_meta(
	uint16_t us_guild,
	uint8_t guild_level,
	uint8_t merchant_byte,
	int32_t* out_guild4,
	float* out_angle);

int32_t tmclient_scene_validate_slot_bank(
	int32_t bank_type,
	int32_t slot_pos,
	int32_t* out_page,
	int32_t* out_cx,
	int32_t* out_cy);

void tmclient_scene_normalize_shop_5027(uint8_t* inout_items27_bytes);

int32_t tmclient_scene_compute_resale_price(int32_t base_price);

int32_t tmclient_scene_check_offscreen_req_mob(
	const uint8_t* dam_bytes_ptr,
	uint16_t opcode,
	uint16_t my_human_id,
	int16_t skill_index);

void tmclient_scene_apply_hp_impact(
	int32_t mode,
	TmTargetHpC* inout_hp,
	uint8_t is_my_human,
	uint8_t flag_local,
	int32_t raw_damage,
	uint16_t attacker_id,
	int32_t pkt_req_mp,
	uint16_t* inout_req_hp,
	uint32_t* inout_req_mp);

int32_t tmclient_scene_clamp_post_attack_req(
	uint8_t flag_local,
	uint8_t attacker_is_me,
	uint8_t primary_target_is_me,
	int32_t pkt_req_mp,
	int16_t my_hp,
	int16_t my_max_hp,
	int16_t my_mp,
	int16_t my_max_mp,
	uint16_t* inout_req_hp,
	uint32_t* inout_req_mp,
	uint32_t* out_ui_code);

uint32_t tmclient_scene_compute_punch_delay_ms(
	int32_t n_class,
	uint8_t has_attacker,
	int32_t attacker_skin_mesh_type,
	int16_t skill_index,
	uint8_t motion_raw);

int32_t tmclient_scene_format_pvp_killer_memo(
	uint16_t hour,
	uint16_t minute,
	uint16_t second,
	const uint8_t* killer_name_ptr,
	uint8_t* out_buf,
	size_t out_cap);

int32_t tmclient_scene_gameauto_mount_max_hp(int16_t equip14_idx);

int32_t tmclient_scene_gameauto_upkeep(
	TmAutoHuntStateC* inout_state,
	const TmAutoHuntCtxC* ctx_ptr,
	const uint8_t* mob_ptr,
	const uint8_t* item_list_bytes,
	const uint8_t* spell_bytes,
	uint8_t skip_potions,
	uint8_t* out_slot);

int32_t tmclient_scene_mauto_attack(
	TmAutoHuntStateC* inout_state,
	const TmAutoHuntCtxC* ctx_ptr,
	const TmVisibleHumanEntityC* target_ptr,
	const TmVisibleHumanEntityC* entities_ptr,
	size_t entity_count,
	uint8_t allow_move,
	const uint8_t* mob_ptr,
	const uint8_t* item_list_bytes,
	int32_t h_pos_x,
	int32_t h_pos_y,
	int32_t h_width,
	int32_t h_height,
	const int8_t* hmap_ptr,
	uint8_t* out_wire168,
	int32_t* out_wire_len,
	uint8_t* out_local168);

} // extern "C"
