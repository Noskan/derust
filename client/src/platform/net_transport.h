#pragma once

#include <cstddef>
#include <cstdint>

namespace tm_net
{
// Returns opaque socket handle (>= 1) or 0 on failure.
uint32_t connect_tcp(const char* host, int port);
void close_socket(uint32_t handle);
// Returns bytes sent, 0 if would block, -1 on fatal error.
int send_bytes(uint32_t handle, const char* data, int len);
// Returns bytes read, 0 if would block, -1 on remote close/error.
int recv_bytes(uint32_t handle, char* dst, int max_len);
// Returns bitmask: 1 = readable, 2 = closed/error.
int poll_state(uint32_t handle);
// Waits up to timeout_ms for readable/closed events; returns same bitmask as poll_state.
int wait_state(uint32_t handle, int timeout_ms);
// Optional CLI override (--connect ip:port)
void set_connect_override(const char* host, int port);
bool get_connect_override(const char** out_host, int* out_port);
// Optional browser WebSocket bridge URL (e.g., "ws://localhost:8282/ws")
void set_ws_url(const char* url);
} // namespace tm_net
