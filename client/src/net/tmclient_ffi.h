#pragma once

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

int32_t tmclient_next_send_keyword(const uint8_t* send_queue, int32_t* send_count);

int32_t tmclient_encrypt_into_send_buf(
    uint8_t* plain_msg,
    int32_t size,
    uint8_t keyword,
    uint32_t current_time,
    uint8_t* send_buf,
    int32_t* send_pos);

int32_t tmclient_append_raw_send_buf(
    const uint8_t* msg,
    int32_t size,
    uint8_t* send_buf,
    int32_t* send_pos);

int32_t tmclient_read_message(
    const uint8_t* recv_buf,
    int32_t* recv_pos,
    int32_t* proc_pos,
    int32_t* init,
    const uint8_t* recv_queue,
    int32_t* recv_count,
    const uint8_t* encode_bytes,
    uint8_t* aligned_out,
    int32_t* error_code,
    int32_t* error_type);

int32_t tmclient_read_raw_message(
    const uint8_t* recv_buf,
    int32_t* recv_pos,
    int32_t* proc_pos,
    uint8_t* aligned_out,
    int32_t* error_code,
    int32_t* error_type);

void tmclient_compact_buffer(
    uint8_t* buf,
    int32_t cap,
    int32_t* write_pos,
    int32_t* read_pos);

#ifdef __cplusplus
}
#endif
