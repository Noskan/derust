#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmCombatEntityC {
    uint32_t id;
    float pos_x;
    float pos_y;
    float height;
    int32_t class_id;
    int16_t head_index;
    int16_t face_mesh;
    uint16_t guild;
    int8_t mantua;
    int8_t summons;
    int8_t die;
    int8_t shadow;
    uint8_t party;
    uint8_t mouse_over;
    uint8_t merchant_nibble;
    uint8_t has_trade_desc;
    uint8_t in_castle_zone;
    uint8_t pad0;
};

struct TmCombatStateC {
    uint32_t caster_id;
    float caster_x;
    float caster_y;
    int32_t caster_class;
    int16_t caster_head;
    int16_t caster_costume;
    uint16_t caster_guild;
    int8_t caster_mantua;
    int8_t caster_hide;
    int8_t caster_cant_attk;
    int8_t caster_cant_move;
    uint8_t caster_skill_black;
    uint8_t caster_party;
    uint8_t caster_moving;
    uint8_t caster_sliding;
    int8_t caster_mount;
    uint8_t caster_dilpunch;
    uint8_t caster_jewel_glasses;
    int8_t caster_last_move_stop;
    int32_t caster_motion;
    float caster_progress_rate;
    int32_t last_send_target_x;
    int32_t last_send_target_y;
    int32_t vec_target_x;
    int32_t vec_target_y;
    uint32_t old_move_packet_time;
    uint32_t attack_dest_id;
    uint8_t has_move_target;
    uint8_t has_move_skill_target;
    uint8_t pk_enabled;
    uint8_t castle_war;
    uint16_t scene_id;
    uint16_t ally_guild;
    uint16_t war_guild;
    uint16_t progress;
    uint8_t portal_visible;
    uint8_t cargo_visible;
    uint8_t alt_pressed;
    uint8_t left_btn_down;
    uint8_t app_active;
    uint8_t has_ground;
    uint8_t belt3_visible;
    int8_t auto_attack;
    int32_t my_sanc;
    int32_t human_speed;
    uint32_t auto_trade_target_id;
    uint32_t old_attack_time;
    uint32_t get_item_time;
    uint32_t last_set_target_time;
    uint32_t skill_last_time[248];
    int32_t move_stop_next_x;
    int32_t move_stop_next_y;
    int32_t move_stop_cur_x;
    int32_t move_stop_cur_y;
    int32_t move_stop_last_x;
    int32_t move_stop_last_y;
    int32_t vec_my_next_x;
    int32_t vec_my_next_y;
    int8_t short_skills[20];
    int8_t select_short_skill;
    uint8_t pad1[3];
    int32_t auto_skill_num;
    uint8_t belt2_has_item[10];
    uint8_t belt3_has_item[10];
    int32_t belt2_tex_set[10];
    int32_t belt3_tex_set[10];
    int32_t motion_index;
    uint16_t last_stop_opcode;
    uint16_t pad2;
    int32_t mouse_over_idx;
    int32_t target_idx;
    int32_t coin;
};

struct TmCombatEffectsC {
    int32_t num_sent_pkts;
    int32_t sent_pkt_lens[4];
    uint8_t sent_pkts[4][168];
    int32_t has_local_attack;
    uint16_t local_attack_opcode;
    uint16_t pad0;
    uint8_t local_attack_168[168];
    int32_t chat_msg_index;
    int32_t trigger_approach_route;
    int32_t panel_msg_index;
    int32_t try_get_item_from_ground;
    int32_t ignore_ground_item_ret;
    int32_t clear_target_item;
    int32_t toggle_mix_panel;
};

int32_t tmclient_combat_weapon_damage(const uint8_t* mob_ptr, const uint8_t* item_list_bytes);
int32_t tmclient_combat_skill_color(
    uint32_t attacker_id,
    int16_t attacker_head,
    int8_t skill_idx,
    int32_t music_index,
    uint32_t* out_tex,
    int32_t* out_hide);
void tmclient_combat_inc_skill_sel(TmCombatStateC* inout_state);
int32_t tmclient_combat_mob_move(
    TmCombatStateC* inout_state,
    float vx,
    float vy,
    float vz,
    uint32_t server_time,
    bool mode2,
    int32_t* out_trigger_route);
int32_t tmclient_combat_mob_stop(
    TmCombatStateC* inout_state,
    float aim_x,
    float aim_z,
    uint32_t server_time,
    int32_t h_pos_x,
    int32_t h_pos_y,
    int32_t h_width,
    int32_t h_height,
    const int8_t* hmap_ptr,
    float ground_off_x,
    float ground_off_y,
    const int8_t* ground_mask128x128,
    uint8_t* out_pkt52);
int32_t tmclient_combat_execute_tactical(
    int32_t mode,
    TmCombatStateC* inout_state,
    const TmCombatEntityC* entities_ptr,
    size_t entity_count,
    const uint32_t* party_ids_ptr,
    size_t party_count,
    int32_t target_idx,
    uint32_t w_param,
    float aim_x,
    float aim_z,
    uint32_t server_time,
    bool b_moving,
    const uint8_t* mob_ptr,
    const uint8_t* item_list_bytes,
    const uint8_t* spell_bytes,
    int32_t h_pos_x,
    int32_t h_pos_y,
    int32_t h_width,
    int32_t h_height,
    const int8_t* hmap_ptr,
    const uint8_t* attr_1024x1024_ptr,
    TmCombatEffectsC* out_effects);

} // extern "C"
