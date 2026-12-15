#pragma once

#include <cstddef>
#include <cstdint>
#include <cstdio>
#include <string>
#include <vector>

namespace tm_vfs
{
void init(const char* root_dir);
const std::string& root_dir();

std::string normalize_rel(const char* raw_path);
std::string resolve_read(const char* raw_path);
std::string resolve_write(const char* raw_path);

bool exists(const char* raw_path);
bool is_local(const char* raw_path);
bool is_failed(const char* raw_path);
bool ensure_local_or_fetch_async(const char* raw_path);
bool read_all(const char* raw_path, std::vector<uint8_t>& out);

FILE* fopen_vfs(const char* raw_path, const char* mode);
int fopen_s_vfs(FILE** out_fp, const char* raw_path, const char* mode);
int open_vfs(const char* raw_path, int msvc_oflag, int pmode = 0644);
int32_t filelength_vfs(int fd);
int read_vfs(int fd, void* dst, unsigned int count);
int write_vfs(int fd, const void* src, unsigned int count);
int close_vfs(int fd);
int commit_vfs(int fd);
void persist_file(const char* raw_path);
} // namespace tm_vfs
