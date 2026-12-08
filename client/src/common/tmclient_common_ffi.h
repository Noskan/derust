#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

// Diagnostic Rust panic hook sink into WYD.log
void tmclient_install_panic_hook(void (*sink)(const uint8_t* ptr, size_t len));

// Basedef.cpp — checksums, codecs & strings
void tmclient_init_hit_rate(int32_t* out_hit_rate);
int32_t tmclient_get_sum(const uint8_t* ptr, int32_t size);
int32_t tmclient_get_sum2(const uint8_t* ptr, int32_t size);
void tmclient_xor_5a(uint8_t* buf, int32_t size);
int32_t tmclient_apply_extra_items(uint8_t* item_list_bytes, const uint8_t* extra_bytes, size_t extra_len);
int32_t tmclient_is_valid_mixlist_size(size_t byte_len);
int32_t tmclient_decode_server_list(uint8_t* buf, size_t byte_len);
void tmclient_decode_item_name(uint8_t* name64);
void tmclient_underbar_to_space(uint8_t* str_ptr);
int32_t tmclient_parse_user_count(
    const uint8_t* page,
    int32_t* out_counts,
    int32_t max_counts,
    int32_t* out_week,
    int32_t* out_day);
int32_t tmclient_is_clear_string(const uint8_t* str_ptr, int32_t target);
int32_t tmclient_is_clear_string2(const uint8_t* str_ptr, int32_t target);
int8_t tmclient_check_valid_string(const uint8_t* name_ptr);
int8_t tmclient_check_chat_valid(const uint8_t* chat_ptr);
uint8_t* tmclient_trans_curse(uint8_t* sz_ptr, const uint8_t* curse_bytes, size_t curse_count);
int32_t tmclient_wrap_chat_text(
    const uint8_t* text_ptr,
    size_t max_line_len,
    char (*out_lines)[128],
    int32_t max_lines);
int8_t tmclient_check_guild_name(const uint8_t* guild_ptr, bool subguild);
bool tmclient_parse_item_help_line(
    const uint8_t* line_ptr,
    uint32_t* out_color,
    uint8_t* out_help,
    size_t help_cap);
bool tmclient_item_icon_sheet_coord(
    int32_t icon_index,
    int32_t sheet_width,
    int32_t* out_sheet,
    int32_t* out_sx,
    int32_t* out_sy,
    int32_t* out_size);

// BaseItem.cpp — sanc, abilities, colors, grids & equip
int32_t tmclient_get_item_sanc(const uint8_t* item_ptr);
int32_t tmclient_get_item_ability(const uint8_t* item_list_bytes, const uint8_t* item_ptr, int8_t ty);
int32_t tmclient_get_sub_guild(int32_t item_code);
uint32_t tmclient_get_item_ten_color(const uint8_t* item_ptr);
int32_t tmclient_get_item_color_effect(const uint8_t* item_ptr);
int32_t tmclient_get_static_item_ability(const uint8_t* item_list_bytes, const uint8_t* item_ptr, int8_t ty);
int32_t tmclient_get_item_amount(const uint8_t* item_ptr);
int32_t tmclient_can_carry(const uint8_t* carry_ptr, int32_t pos);
int32_t tmclient_can_trade(
    const uint8_t* item_list_bytes,
    uint8_t* dest_ptr,
    const uint8_t* carry_ptr,
    const int8_t* my_trade_ptr,
    const uint8_t* opp_trade_ptr);
void tmclient_clear_item(uint8_t* item_ptr);
void tmclient_sort_trade_item(const uint8_t* item_list_bytes, uint8_t* trade_ptr, int32_t ty);
int32_t tmclient_can_cargo(
    const uint8_t* item_list_bytes,
    const uint8_t* item_ptr,
    const uint8_t* cargo_ptr,
    int32_t dest_x,
    int32_t dest_y);
int32_t tmclient_can_equip(
    const uint8_t* item_list_bytes,
    const uint8_t* item_ptr,
    const uint8_t* score_ptr,
    int32_t pos,
    int32_t cls,
    const uint8_t* base_equip_ptr,
    int32_t original_face,
    bool has_soul_limit_skill);
int32_t tmclient_can_equip_recv_res(
    const uint8_t* item_list_bytes,
    uint8_t* req_out6,
    const uint8_t* item_ptr,
    const uint8_t* score_ptr,
    int32_t pos,
    int32_t cls,
    const uint8_t* base_equip_ptr,
    int32_t original_face);
uint32_t tmclient_get_item_color(const uint8_t* item_list_bytes, const uint8_t* item_ptr);
int32_t tmclient_get_color_count(uint32_t color);
int32_t tmclient_get_bonus_item_ability_nosanc(const uint8_t* item_ptr, int8_t ty);
int32_t tmclient_get_bonus_item_ability(const uint8_t* item_list_bytes, const uint8_t* item_ptr, int8_t ty);
int32_t tmclient_get_item_ability_nosanc(const uint8_t* item_list_bytes, const uint8_t* item_ptr, int8_t ty);
uint32_t tmclient_get_option_color(int32_t n_pos, uint32_t param, int32_t value);
void tmclient_set_item_amount(uint8_t* item_ptr, int32_t amount);
int32_t tmclient_is_quest_stack_item(int16_t index);
int32_t tmclient_get_mesh_index(const uint8_t* item_list_bytes, int16_t index);
bool tmclient_can_refine(const uint8_t* item_ptr);
bool tmclient_has_sanc_add(uint8_t effect, uint8_t value);
int32_t tmclient_get_sanc_eff_value(const uint8_t* item_ptr);
int32_t tmclient_get_item_sanc_success(const uint8_t* item_ptr);
int32_t tmclient_get_effect_value(const uint8_t* item_ptr, int32_t effect);
void tmclient_change_or_add_effect_value(uint8_t* item_ptr, int32_t effect, int32_t value);
void tmclient_remove_effect(uint8_t* item_ptr, int32_t effect);

// BaseCombat.cpp & BaseWorld.cpp
int32_t tmclient_get_speed(const uint8_t* score_ptr);
int32_t tmclient_is_skill(int32_t skill_index);
int32_t tmclient_get_skill_index(int32_t skill_index);
int32_t tmclient_is_valid_skill(int32_t skill_index, uint32_t learned0, uint32_t learned1);
int32_t tmclient_is_valid_class_skill(int32_t skill_index, uint8_t cls, uint32_t learned0);
int32_t tmclient_get_mana_spent(const uint8_t* spell_bytes, int32_t skill_number, int32_t save_mana, int32_t special);
int32_t tmclient_get_skill_damage_pvp(int32_t dam, int32_t ac, int32_t combat, int32_t rand_val);
int32_t tmclient_get_skill_damage_spell(
    const uint8_t* spell_bytes,
    int32_t skillnum,
    const uint8_t* mob_ptr,
    int32_t weather,
    int32_t weapon_damage,
    int32_t original_face);
int32_t tmclient_get_mob_ability(const uint8_t* item_list_bytes, const uint8_t* mob_ptr, int8_t ty);
int32_t tmclient_get_max_ability(const uint8_t* item_list_bytes, const uint8_t* mob_ptr, int8_t ty);
int32_t tmclient_get_double_critical(
    const int32_t* hit_rate_ptr,
    const uint8_t* mob_ptr,
    uint16_t* s_progress,
    uint16_t* c_progress,
    int8_t* out_dc);
int32_t tmclient_is_passive_skill(const uint8_t* spell_bytes, int32_t skill_index);
void tmclient_apply_attribute(
    const int8_t* attr_ptr,
    int32_t pos_x,
    int32_t pos_y,
    int32_t width,
    int32_t height,
    int8_t* height_buf,
    int32_t size);
int32_t tmclient_define_skin_mesh_type(int32_t cls);
float tmclient_get_mount_scale(int32_t skin_mesh_type, int32_t mesh_index);
int32_t tmclient_get_route(
    int32_t x,
    int32_t y,
    int32_t* target_x,
    int32_t* target_y,
    uint8_t* route_out24,
    int32_t distance,
    int32_t pos_x,
    int32_t pos_y,
    int32_t width,
    int32_t height,
    const int8_t* height_buf,
    int32_t mh);
int32_t tmclient_get_distance(int32_t x1, int32_t y1, int32_t x2, int32_t y2);
int32_t tmclient_get_village(const uint8_t* guild_zones_ptr, int32_t x, int32_t y);
int8_t tmclient_get_attribute(const int8_t* attr_ptr, int32_t x, int32_t y);
int8_t tmclient_get_attr(const int8_t* attr_ptr, int32_t nx, int32_t ny);
int32_t tmclient_check_low_zone(const int8_t* attr_ptr, int32_t nx, int32_t ny);
void tmclient_get_hit_position(
    int32_t sx,
    int32_t sy,
    int32_t* tx,
    int32_t* ty,
    int32_t pos_x,
    int32_t pos_y,
    int32_t width,
    int32_t height,
    const int8_t* height_buf,
    int32_t mh);
void tmclient_get_hit_position2(
    int32_t sx,
    int32_t sy,
    int32_t* tx,
    int32_t* ty,
    int32_t pos_x,
    int32_t pos_y,
    int32_t width,
    int32_t height,
    const int8_t* height_buf,
    int32_t mh);
void tmclient_set_bit(uint8_t* byte_ptr, int32_t pos);
int32_t tmclient_update_item2(
    int32_t mask_idx,
    int32_t current_state,
    int32_t next_state,
    int32_t xx,
    int32_t yy,
    int32_t pos_x,
    int32_t pos_y,
    int32_t width,
    int32_t height,
    int8_t* height_buf,
    int32_t rotate,
    int32_t height_val);

// Wave 4 Front 4 — Basedef.cpp binary/text stream loaders & helpers
float tmclient_screen_resize(uint32_t screen_width, float size);
int32_t tmclient_get_week_number(int64_t unix_secs);
int32_t tmclient_decode_item_list_raw(
    const uint8_t* item_list_file,
    size_t item_list_file_len,
    const uint8_t* extra_file,
    size_t extra_len,
    uint8_t* out_item_list);
int32_t tmclient_decode_message_bin_raw(
    const uint8_t* file_ptr,
    size_t file_len,
    uint8_t* out_messages);
void tmclient_initial_item_reprice_raw(uint8_t* item_list_bytes);
size_t tmclient_apply_item_price_stream_raw(
    const uint8_t* stream_ptr,
    size_t stream_len,
    uint8_t* item_list_bytes);
size_t tmclient_apply_item_name_stream_raw(
    const uint8_t* stream_ptr,
    size_t stream_len,
    uint8_t* item_list_bytes);
size_t tmclient_read_ui_string_stream(
    const uint8_t* stream_ptr,
    size_t stream_len,
    char (*out_ui_strings)[64]);
size_t tmclient_read_effect_string_stream(
    const uint8_t* stream_ptr,
    size_t stream_len,
    char (*out_table)[24],
    bool skip_slot_zero,
    size_t max_entries);
int32_t tmclient_read_item_help_stream(
    const uint8_t* stream_ptr,
    size_t stream_len,
    uint8_t* out_table,
    int32_t max_index);
int32_t tmclient_read_mix_help_stream(
    const uint8_t* stream_ptr,
    size_t stream_len,
    uint8_t* out_table,
    int32_t max_index);

} // extern "C"
