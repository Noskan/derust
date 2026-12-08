#pragma once

#include <cstddef>
#include <cstdint>

extern "C" {

struct TmTextureListInfo {
    char file_name[255];
    uint8_t alpha;
    uint32_t last_used_time;
    uint32_t show_time;
};

struct TmTextureCoordRect {
    int32_t texture_index;
    int32_t start_x;
    int32_t start_y;
    int32_t width;
    int32_t height;
    int32_t dest_x;
    int32_t dest_y;
};

struct TmTextureLoadPolicy {
    uint32_t d3d_format;
    uint32_t color_key;
    uint32_t mip_levels;
    uint32_t filter;
};

struct TmDynamicBlitParams {
    size_t src_surface_w;
    size_t src_surface_h;
    size_t dst_surface_w;
    size_t dst_surface_h;
    int32_t dst_x;
    int32_t dst_y;
    int32_t src_x;
    int32_t src_y;
    int32_t width;
    int32_t height;
};

struct TmMsaAttributeRange {
    uint32_t attrib_id;
    uint32_t face_start;
    uint32_t face_count;
    uint32_t vertex_start;
    uint32_t vertex_count;
};

struct TmMeshBounds3 {
    float min_x;
    float max_x;
    float min_y;
    float max_y;
    float min_z;
    float max_z;
    float center[3];
    float radius;
};

struct TmMsaParsedMeta {
    uint32_t dst_fvf;
    uint32_t dst_vertex_size;
    uint32_t vertex_count;
    uint32_t att_count;
    uint32_t index_byte_size;
    uint32_t vertex_byte_size;
    int32_t is_effect_namespace;
    TmMeshBounds3 bounds;
    TmMsaAttributeRange attributes[32];
    uint8_t texture_stems[32][32];
    uint8_t fallback_stem[32];
};

struct TmMshHeader {
    uint32_t parent_id;
    uint32_t bone_id;
    uint32_t fvf;
    uint32_t vertex_size;
    uint32_t num_face_influence;
    uint32_t num_palette;
    uint32_t vertex_count;
    uint32_t index_count;
};

struct TmMshParsedMeta {
    TmMshHeader header;
    uint32_t num_faces;
    uint32_t palette_matrix_bytes;
    uint32_t palette_name_bytes;
    uint32_t vertex_byte_size;
    uint32_t index_byte_size;
    TmMeshBounds3 bounds;
};

struct TmSkinFrameParams {
    int32_t bone_ani_index;
    uint32_t server_time_ms;
    uint32_t start_time_ms;
    uint32_t start_offset_ms;
    uint32_t fps;
    uint32_t num_ani_cut;
    uint32_t ani_base_index;
    uint32_t num_ani_frame;
};

struct TmSkinFrameTick {
    uint32_t frame_offset;
    uint32_t tick;
    uint32_t matrix_base_addr;
};

struct TmRcControlRecord {
    int32_t control_type;
    int32_t id;
    int32_t parent_id;
    int32_t texture_set_or_obj_index;
    int32_t start_x;
    int32_t start_y;
    int32_t width;
    int32_t height;
    int32_t color;
    int32_t param_a;
    int32_t param_b;
    int32_t param_c;
    int32_t param_d;
    int32_t param_e;
    int32_t edit_max_len;
    int32_t edit_password;
    char edit_initial_str[128];
};

static_assert(sizeof(TmTextureListInfo) == 264, "TmTextureListInfo C ABI size mismatch");
static_assert(sizeof(TmTextureCoordRect) == 28, "TmTextureCoordRect C ABI size mismatch");
static_assert(sizeof(TmMsaAttributeRange) == 20, "TmMsaAttributeRange C ABI size mismatch");
static_assert(sizeof(TmMeshBounds3) == 40, "TmMeshBounds3 C ABI size mismatch");
static_assert(sizeof(TmRcControlRecord) == 192, "TmRcControlRecord C ABI size mismatch");

// Texture list, transcoders, policies, atlas & dynamic blitters
int32_t tmclient_assets_read_tex_list_bytes(
    const uint8_t* raw_bytes,
    size_t raw_len,
    TmTextureListInfo* out_list,
    int32_t max_entries);

int32_t tmclient_assets_find_tex_index_by_stem(
    const TmTextureListInfo* list,
    int32_t max_entries,
    const char* query);

size_t tmclient_assets_transcoded_tex_size(size_t raw_len, int32_t is_wys);

size_t tmclient_assets_transcode_texture(
    const uint8_t* raw_bytes,
    size_t raw_len,
    int32_t is_wys,
    uint8_t* out_buf,
    size_t out_cap);

TmTextureLoadPolicy tmclient_assets_eval_tex_policy(
    uint8_t category,
    int32_t is_wys,
    uint8_t alpha_tag,
    int32_t tex_index,
    uint32_t default_d3d_format,
    int32_t supports_hw_dxt,
    int32_t force_16bit,
    int32_t mip_map_setting);

int32_t tmclient_assets_parse_ui_atlas(const uint8_t* txt_bytes, size_t txt_len);

int32_t tmclient_assets_copy_ui_atlas_set(
    int32_t set_index,
    TmTextureCoordRect* out_coords,
    size_t out_cap);

size_t tmclient_assets_blit_dynamic_32(
    const uint32_t* src,
    size_t src_pitch_elems,
    uint32_t* dst,
    size_t dst_pitch_elems,
    TmDynamicBlitParams params);

size_t tmclient_assets_blit_dynamic_16(
    const uint16_t* src,
    size_t src_pitch_elems,
    uint16_t* dst,
    size_t dst_pitch_elems,
    TmDynamicBlitParams params);

// Mesh, object.bin, UV scroll, quaternions & skin resolvers
int32_t tmclient_assets_decrypt_object_mask(
    const uint8_t* raw_bytes,
    size_t raw_len,
    size_t mask_count,
    uint8_t* out_masks);

int32_t tmclient_assets_begin_parse_msa(
    const char* file_path,
    const uint8_t* raw_bytes,
    size_t raw_len,
    TmMsaParsedMeta* out_meta);

int32_t tmclient_assets_copy_parsed_msa(
    uint8_t* ib_dst,
    size_t ib_len,
    float* vb_dst,
    size_t vb_float_len);

size_t tmclient_assets_step_msa_uv_scroll(
    float* vb_f32,
    uint32_t vertex_count,
    uint32_t dst_fvf,
    const TmMsaAttributeRange* ranges,
    uint32_t att_count,
    uint8_t c_multi,
    uint32_t server_time_ms,
    int32_t* first_frame);

int32_t tmclient_assets_begin_parse_msh(
    const uint8_t* raw_bytes,
    size_t raw_len,
    TmMshParsedMeta* out_meta);

int32_t tmclient_assets_copy_parsed_msh(
    float* out_bone_matrices,
    size_t bone_matrix_floats,
    uint32_t* out_bone_names,
    size_t bone_name_count,
    uint8_t* out_vb,
    size_t vb_bytes,
    uint8_t* out_ib,
    size_t ib_bytes);

void tmclient_assets_quat_batch_from_matrices(
    const float* matrices_f32,
    float* out_quats_f32,
    size_t count);

int32_t tmclient_assets_compute_skin_frame_tick(
    TmSkinFrameParams params,
    TmSkinFrameTick* out_tick);

int32_t tmclient_assets_is_mantle_exception(const char* texture);

int32_t tmclient_assets_is_god2_exception(const char* ani_name, int32_t part_index);

void tmclient_assets_apply_costume(
    int32_t cos_type,
    int32_t* cos_step,
    char* tex_buf,
    size_t tex_cap,
    char* msh_buf,
    size_t msh_cap);

// Binary UI layout (ReadRCBin) & color-tagged text/quest loaders
int32_t tmclient_assets_parse_rc_bin(const uint8_t* raw_bytes, size_t raw_len);

int32_t tmclient_assets_get_rc_record(size_t index, TmRcControlRecord* out_rec);

int32_t tmclient_assets_parse_msg_lines(
    const uint8_t* raw_bytes,
    size_t raw_len,
    int32_t mode,
    int32_t arg_a,
    int32_t arg_b,
    int32_t arg_c);

int32_t tmclient_assets_get_msg_line(
    size_t index,
    uint32_t* out_argb_color,
    char* out_text,
    size_t text_cap);

uint32_t tmclient_assets_find_msg_for_level(
    const uint8_t* raw_bytes,
    size_t raw_len,
    int32_t player_level,
    int32_t transcend_grade,
    char* out_text,
    size_t text_cap);

size_t tmclient_assets_parse_msg_level_flags(
    const uint8_t* raw_bytes,
    size_t raw_len,
    uint8_t marker,
    uint8_t* level_flags,
    size_t flags_cap);

} // extern "C"
