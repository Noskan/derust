#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmGroundHandle;

struct TmSeaSnapshotC {
    int32_t present;
    int32_t left;
    int32_t top;
    int32_t right;
    int32_t bottom;
    float height;
    float wave_delta;
};

TmGroundHandle* tmclient_ground_new();
void tmclient_ground_free(TmGroundHandle* handle);
const float (*tmclient_ground_get_tile_coord(uint8_t coord))[2];
int32_t tmclient_ground_set_pos(TmGroundHandle* handle, int32_t nx, int32_t ny, float* out_offset2);
void tmclient_ground_set_attach_enable(TmGroundHandle* handle, int32_t nx, int32_t ny, int8_t* inout_flags4);

int32_t tmclient_ground_load_trn(
    TmGroundHandle* handle,
    const uint8_t* trn_bytes,
    size_t trn_len,
    const int32_t* checksum_i32_64x32,
    bool verify_checksum,
    const int8_t* initial_attach4,
    uint8_t* out_map_name128,
    int32_t* out_pos_xy2,
    float* out_offset_xy2,
    int32_t* out_dungeon,
    int8_t* out_attach4,
    uint8_t* out_tiles4096,
    float* out_normals4096,
    int8_t* out_mask128x128);

int32_t tmclient_ground_attach(
    TmGroundHandle* self_h,
    TmGroundHandle* other_h,
    uint8_t* self_tiles4096,
    float* self_normals4096,
    int32_t* self_minimap,
    uint8_t* other_tiles4096,
    float* other_normals4096,
    int32_t* other_minimap);

float tmclient_ground_get_height(const TmGroundHandle* handle, float px, float py);
int32_t tmclient_ground_get_mask_raw(float offset_x, float offset_y, const int8_t* mask128x128, float px, float py);
void tmclient_ground_get_color(const TmGroundHandle* handle, float px, float py, float* out_rgba4);
void tmclient_ground_set_color(TmGroundHandle* handle, uint8_t* tiles4096, float px, float py, uint32_t dw_color);
int32_t tmclient_ground_get_tile_type(const TmGroundHandle* handle, const int8_t* vattr128x128, float px, float py);
void tmclient_ground_get_normal_raw(const uint8_t* tiles4096, int32_t nx, int32_t ny, float* out_xyz3);
float tmclient_ground_water_query(
    const TmSeaSnapshotC* seas10,
    float px,
    float py,
    float terrain_h,
    bool mode_is_in_water,
    float* out_water_h);

} // extern "C"
