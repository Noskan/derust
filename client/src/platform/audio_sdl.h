#pragma once

#include <cstddef>
#include <cstdint>

namespace tm_audio
{
bool init();
void shutdown();

// Register a decoded 8/16-bit PCM clip (returns clip_id >= 1, or 0 on error)
uint32_t register_pcm(const uint8_t* pcm_bytes, size_t byte_len, int sample_rate, int channels, int bits_per_sample);
void unregister_pcm(uint32_t clip_id);

// Play a registered clip. volume_mb is DirectSound millibels (-10000..0).
int play_clip(uint32_t clip_id, bool loop, int volume_mb);
void stop_clip(uint32_t clip_id);
void set_clip_volume(uint32_t clip_id, int volume_mb);
bool is_clip_playing(uint32_t clip_id);
void set_master_volume(int volume_mb);

// Streaming BGM control (e.g. music/login.mp3). volume_mb is DirectSound millibels (-10000..0).
void play_bgm(const char* rel_path, int volume_mb);
void stop_bgm();
void pause_bgm(bool paused);
void set_bgm_volume(int volume_mb);
} // namespace tm_audio
