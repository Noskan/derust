#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmMixEngine;
struct TmQolEngine;

struct TmQolDestMeta {
    uint16_t id;
    int32_t category;
    int32_t x;
    int32_t y;
    int32_t min_level;
    uint8_t dynamic_kingdom;
    uint8_t name[40];
    uint8_t badge[16];
    uint8_t desc_joined[160];
};

// --- CItemMix (MrItemMix.cpp) Safe Rust FFI ---
TmMixEngine* tmclient_mix_create();
void tmclient_mix_destroy(TmMixEngine* eng);
int32_t tmclient_mix_sync_tables(TmMixEngine* eng, const uint8_t* res_bytes, const uint8_t* need_bytes);
void tmclient_mix_take_resource(TmMixEngine* eng, uint16_t char_id);
void tmclient_mix_clear_all(TmMixEngine* eng);

void tmclient_mix_result_list_set(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    uint32_t head,
    int32_t x,
    int32_t y,
    int32_t has_skill_87,
    uint32_t* out_index_list24,
    uint32_t* out_slot_recipe24,
    uint8_t* out_slot_items_24x8,
    int32_t* out_slot_count);

int32_t tmclient_mix_find_recipe_by_item(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    uint32_t head,
    int32_t x,
    int32_t y,
    int32_t item_index);

void tmclient_mix_prepare_recipe(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    int32_t rec_idx,
    int16_t* out_result_index,
    uint32_t* out_need_refer_8x3,
    uint8_t* out_need_items_8x8,
    uint8_t* out_need_present8,
    uint32_t* out_submenu_head);

void tmclient_mix_format_texts(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    const uint32_t* need_refer_8x3,
    int16_t result_index,
    const uint8_t* item_list_raw,
    const uint8_t* msg_table_raw,
    uint8_t* out_names_8x128,
    uint32_t* out_name_colors8,
    uint8_t* out_vols_8x32,
    uint32_t* out_vol_colors8,
    uint8_t* out_cost32,
    uint8_t* out_cost_comma);

void tmclient_mix_check_inv(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    uint32_t* need_refer_in_out_8x3,
    int16_t result_index,
    const uint8_t* inv_items_60x8,
    const uint8_t* inv_present60,
    const uint8_t* item_list_raw,
    const uint8_t* msg_table_raw,
    uint32_t* out_inv_colors60,
    uint8_t* out_combine84);

int32_t tmclient_mix_click_inv_item(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    uint32_t* need_refer_in_out_8x3,
    const uint8_t* need_slot_present8,
    int16_t result_index,
    const uint8_t* inv_items_60x8,
    uint32_t* inv_colors_in_out60,
    const uint8_t* inv_present60,
    uint8_t* combine_in_out84,
    int32_t page,
    int32_t y,
    int32_t x,
    const uint8_t* item_list_raw,
    const uint8_t* msg_table_raw,
    int32_t* out_bound_slot,
    uint8_t* out_bound_item8);

int32_t tmclient_mix_do_combine(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    const uint32_t* need_refer_8x3,
    int16_t result_index,
    uint32_t npc_head,
    uint32_t npc_x,
    uint32_t npc_y,
    const uint8_t* inv_items_60x8,
    const uint8_t* inv_present60,
    uint8_t* combine_in_out84,
    int32_t coin,
    const uint8_t* item_list_raw,
    const uint8_t* msg_table_raw,
    uint8_t* out_err_msg128);

int32_t tmclient_mix_my_get_item_sanc(const uint8_t* my_item14);
int32_t tmclient_mix_is_same_myitem(const uint8_t* my_item14, const uint8_t* item2_8, int16_t deep);
int32_t tmclient_mix_is_same_item(const uint8_t* item1_8, const uint8_t* item2_8, int16_t deep);
int32_t tmclient_mix_is_item_option_satisfaction(
    TmMixEngine* eng,
    const uint8_t* res_bytes,
    const uint8_t* need_bytes,
    int32_t need_index,
    const uint8_t* item8,
    const uint8_t* item_list_raw);

// --- QolHub (QolHub.cpp) Safe Rust FFI ---
TmQolEngine* tmclient_qol_create();
void tmclient_qol_destroy(TmQolEngine* q);
void tmclient_qol_reset(TmQolEngine* q);
void tmclient_qol_init(TmQolEngine* q, const uint8_t* cfg_bytes, size_t cfg_len);
int32_t tmclient_qol_is_initialized(const TmQolEngine* q);
void tmclient_qol_set_visible(TmQolEngine* q, int32_t visible);
void tmclient_qol_toggle(TmQolEngine* q);
int32_t tmclient_qol_is_visible(const TmQolEngine* q);

int32_t tmclient_qol_update_periodic(
    TmQolEngine* q,
    uint32_t char_id,
    int32_t in_field_with_human,
    uint8_t* out_pkt28);

void tmclient_qol_on_packet_loot_filter(TmQolEngine* q, const uint8_t* pkt28);

void tmclient_qol_player_info(
    int32_t raw_level,
    int32_t hp,
    int16_t equip0_index,
    int32_t* out_display_level,
    int32_t* out_is_evolved);

void tmclient_qol_format_hud(
    const TmQolEngine* q,
    int32_t* out_loot_enabled,
    uint8_t* out_tooltip,
    size_t tooltip_cap);

int32_t tmclient_qol_get_category_filter(const TmQolEngine* q);
void tmclient_qol_set_tp_filter(TmQolEngine* q, int32_t cat_filter, const char* search_cstr);
size_t tmclient_qol_filter_destinations(TmQolEngine* q, uint8_t* out_indices28, uint16_t* out_selected_id);
void tmclient_qol_set_selected_dest(TmQolEngine* q, uint16_t dest_id);
uint16_t tmclient_qol_get_selected_dest(const TmQolEngine* q);
int32_t tmclient_qol_get_dest_by_index(size_t idx, TmQolDestMeta* out_meta);
int32_t tmclient_qol_get_dest_by_id(const TmQolEngine* q, uint16_t id, TmQolDestMeta* out_meta);

int32_t tmclient_qol_eval_teleport(
    const TmQolEngine* q,
    uint16_t dest_id,
    uint32_t char_id,
    int32_t hp,
    int32_t raw_level,
    int16_t equip0_index,
    uint32_t server_time,
    uint8_t* out_reason,
    size_t reason_cap,
    int32_t* out_cooldown_permille);

int32_t tmclient_qol_try_teleport(
    TmQolEngine* q,
    uint16_t dest_id,
    uint32_t char_id,
    int32_t hp,
    int32_t raw_level,
    int16_t equip0_index,
    uint32_t server_time,
    uint8_t* out_pkt16);

void tmclient_qol_get_loot_view(
    const TmQolEngine* q,
    int32_t* out_enabled,
    uint16_t* out_cat_mask,
    uint8_t* out_grade_mask,
    uint8_t* out_qual_mask,
    uint32_t* out_sold,
    uint32_t* out_gold,
    int32_t* out_focus_idx,
    uint8_t* out_grade_sum48,
    uint8_t* out_qual_sum64,
    uint8_t* out_sold_dots32,
    uint8_t* out_gold_dots32,
    uint8_t* out_help_title64,
    uint8_t* out_help_desc256);

void tmclient_qol_set_loot_focus(TmQolEngine* q, int32_t focus_idx);

int32_t tmclient_qol_mutate_loot(
    TmQolEngine* q,
    int32_t kind,
    int32_t arg,
    int32_t keep,
    int32_t help_idx,
    uint32_t char_id,
    uint8_t* out_cfg128,
    size_t* out_cfg_len,
    uint8_t* out_pkt28,
    int32_t* out_has_pkt);

} // extern "C"
