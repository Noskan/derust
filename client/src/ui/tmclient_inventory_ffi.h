#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmGridItemVisualC {
    int16_t mesh_index;
    int16_t pad0;
    int32_t cell_w;
    int32_t cell_h;
    int32_t texture_set_index;
    int32_t texture_index;
    int16_t legend;
    int16_t sanc;
    uint32_t label_color;
    uint8_t label_str[16];
};

struct TmTooltipOutputC {
    uint32_t name_color;
    char name_text[160];
    uint32_t param_colors[14];
    char param_texts[14][160];
    uint32_t nightmare_time;
    uint32_t last_nightmare_time;
    uint16_t nightmare_hms[3];
    uint16_t pad0;
    int32_t out_pkt_len;
    uint8_t out_pkt_bytes[160];
};

void tmclient_grid_item_dimensions(int32_t size_idx, int32_t* out_w, int32_t* out_h);
int16_t tmclient_grid_check_pos(int32_t item_type);
int16_t tmclient_grid_check_type(int32_t item_type, int32_t grid_kind);
int32_t tmclient_grid_can_it_add(
    const int32_t* filled_i32,
    int32_t rows,
    int32_t cols,
    int32_t cell_x,
    int32_t cell_y,
    int32_t cell_w,
    int32_t cell_h);
void tmclient_grid_can_add_in_empty(
    const int32_t* filled_i32,
    int32_t rows,
    int32_t cols,
    int32_t w,
    int32_t h,
    int32_t* out_x,
    int32_t* out_y);
int32_t tmclient_resolve_grid_item_visual(
    const uint8_t* item_ptr,
    const uint8_t* item_list_bytes,
    const int32_t* item_icons_i32,
    const uint8_t* mix_help_bytes,
    size_t mix_help_entries,
    TmGridItemVisualC* out_vis);
int8_t tmclient_auto_sell_show_price(
    int32_t grid_kind,
    int32_t trade_money,
    const uint8_t* messages_256k,
    uint8_t* out_price128);
int32_t tmclient_check_item_right_click(int32_t volatile_type, int16_t item_sindex);
int32_t tmclient_is_quickslot_eligible(int16_t item_index, int32_t size_ability_33);
int32_t tmclient_is_shift_splittable(const uint8_t* item_ptr);
int32_t tmclient_validate_combine_item4_slot(
    size_t slot_idx,
    const uint8_t* candidate_ptr,
    const uint8_t* existing3_ptr,
    const uint8_t* item_list_bytes);
int32_t tmclient_encode_inventory_packet(
    int32_t kind,
    uint16_t sender_id,
    int32_t a,
    int32_t b,
    int32_t c,
    int32_t d,
    uint32_t target_id,
    const uint8_t* extra_bytes,
    uint8_t* out_buf);
int32_t tmclient_evaluate_pickup_hover_raw(
    uint32_t control_id,
    int32_t rows,
    int32_t cols,
    int32_t item_type,
    int32_t grid_kind,
    int32_t cell_x,
    int32_t cell_y,
    const uint8_t* dst_item_ptr,
    const uint8_t* drag_item_ptr,
    int32_t drag_w,
    int32_t drag_h,
    int16_t drag_src_type,
    int16_t drag_src_pos,
    const uint8_t* mob_ptr,
    int32_t original_face,
    const uint8_t* item_list_bytes,
    uint32_t* out_enable_color);
int32_t tmclient_evaluate_tooltip_raw(
    uint32_t control_id,
    int32_t grid_kind,
    int32_t trade_money,
    const uint8_t* hovered_item_ptr,
    bool pt_in_rect,
    const uint8_t* mob_ptr,
    int32_t original_face,
    int16_t skill_bonus,
    int32_t tax,
    int32_t is_mp,
    bool is_undo_shoplist,
    bool event_coupon_open,
    const int16_t* repurchase10_ptr,
    uint32_t server_time,
    int32_t weather,
    float human_x,
    float human_y,
    uint16_t my_human_id,
    uint32_t char_id,
    int32_t weapon_damage,
    const uint8_t* item_list_bytes,
    const uint8_t* spell_bytes,
    const uint8_t* item_help_bytes,
    const uint8_t* mix_help_bytes,
    const uint8_t* capsules12_bytes,
    const uint8_t* messages_256k,
    TmTooltipOutputC* inout_out);

} // extern "C"
