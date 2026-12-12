#include "platform/audio_sdl.h"

#if !defined(_WIN32)

#include <SDL2/SDL.h>

#include <algorithm>
#include <cmath>
#include <cstring>
#include <mutex>
#include <unordered_map>
#include <vector>

namespace tm_audio
{
namespace
{
constexpr int kMixRate = 44100;
constexpr int kMaxVoices = 32;

struct Clip
{
	std::vector<int16_t> stereo_pcm; // resampled to 44100 Hz stereo interleaved
};

struct Voice
{
	uint32_t clip_id = 0;
	size_t frame_pos = 0;
	float gain = 1.0f;
	bool loop = false;
	bool active = false;
};

SDL_AudioDeviceID g_dev = 0;
std::mutex g_mutex;
std::unordered_map<uint32_t, Clip> g_clips;
uint32_t g_next_clip = 1;
Voice g_voices[kMaxVoices]{};
float g_master_gain = 1.0f;

float mb_to_gain(int mb)
{
	if (mb <= -9999)
		return 0.0f;
	if (mb >= 0)
		return 1.0f;
	return std::pow(10.0f, static_cast<float>(mb) / 2000.0f);
}

void audio_callback(void*, Uint8* stream, int len)
{
	std::memset(stream, 0, static_cast<size_t>(len));
	int16_t* out = reinterpret_cast<int16_t*>(stream);
	const int frames = len / static_cast<int>(sizeof(int16_t) * 2);
	if (frames <= 0)
		return;

	std::lock_guard<std::mutex> lock(g_mutex);
	std::vector<float> accum(static_cast<size_t>(frames) * 2, 0.0f);

	for (Voice& v : g_voices)
	{
		if (!v.active)
			continue;
		auto it = g_clips.find(v.clip_id);
		if (it == g_clips.end() || it->second.stereo_pcm.empty())
		{
			v.active = false;
			continue;
		}
		const auto& pcm = it->second.stereo_pcm;
		const size_t total_frames = pcm.size() / 2;
		const float gain = v.gain * g_master_gain;

		for (int i = 0; i < frames; ++i)
		{
			if (v.frame_pos >= total_frames)
			{
				if (v.loop && total_frames > 0)
					v.frame_pos = 0;
				else
				{
					v.active = false;
					break;
				}
			}
			accum[static_cast<size_t>(i) * 2] += static_cast<float>(pcm[v.frame_pos * 2]) * gain;
			accum[static_cast<size_t>(i) * 2 + 1] += static_cast<float>(pcm[v.frame_pos * 2 + 1]) * gain;
			++v.frame_pos;
		}
	}

	for (int i = 0; i < frames * 2; ++i)
	{
		float s = std::max(-32767.0f, std::min(32767.0f, accum[static_cast<size_t>(i)]));
		out[i] = static_cast<int16_t>(s);
	}
}
} // namespace

bool init()
{
	if (g_dev != 0)
		return true;
	if ((SDL_WasInit(SDL_INIT_AUDIO) & SDL_INIT_AUDIO) == 0)
	{
		if (SDL_InitSubSystem(SDL_INIT_AUDIO) != 0)
			return false;
	}
	SDL_AudioSpec want{};
	want.freq = kMixRate;
	want.format = AUDIO_S16SYS;
	want.channels = 2;
	want.samples = 1024;
	want.callback = audio_callback;

	SDL_AudioSpec have{};
	g_dev = SDL_OpenAudioDevice(nullptr, 0, &want, &have, 0);
	if (g_dev == 0)
		return false;
	SDL_PauseAudioDevice(g_dev, 0);
	return true;
}

void shutdown()
{
	if (g_dev != 0)
	{
		SDL_CloseAudioDevice(g_dev);
		g_dev = 0;
	}
	std::lock_guard<std::mutex> lock(g_mutex);
	g_clips.clear();
	for (Voice& v : g_voices)
		v.active = false;
}

uint32_t register_pcm(const uint8_t* pcm_bytes, size_t byte_len, int sample_rate, int channels, int bits_per_sample)
{
	if (!pcm_bytes || byte_len == 0 || sample_rate <= 0 || (channels != 1 && channels != 2) ||
	    (bits_per_sample != 8 && bits_per_sample != 16))
		return 0;

	const size_t bytes_per_sample = static_cast<size_t>(bits_per_sample / 8);
	const size_t src_frames = byte_len / (bytes_per_sample * static_cast<size_t>(channels));
	if (src_frames == 0)
		return 0;

	auto read_sample = [&](size_t frame, int ch) -> int16_t {
		int c = (channels == 1) ? 0 : ch;
		size_t idx = (frame * static_cast<size_t>(channels) + static_cast<size_t>(c)) * bytes_per_sample;
		if (bits_per_sample == 8)
			return static_cast<int16_t>((static_cast<int>(pcm_bytes[idx]) - 128) << 8);
		int16_t s = 0;
		std::memcpy(&s, pcm_bytes + idx, 2);
		return s;
	};

	const double ratio = static_cast<double>(sample_rate) / static_cast<double>(kMixRate);
	const size_t dst_frames = std::max<size_t>(1, static_cast<size_t>(static_cast<double>(src_frames) / ratio));
	Clip clip;
	clip.stereo_pcm.resize(dst_frames * 2);
	for (size_t i = 0; i < dst_frames; ++i)
	{
		size_t sf = std::min(src_frames - 1, static_cast<size_t>(static_cast<double>(i) * ratio));
		clip.stereo_pcm[i * 2] = read_sample(sf, 0);
		clip.stereo_pcm[i * 2 + 1] = read_sample(sf, 1);
	}

	std::lock_guard<std::mutex> lock(g_mutex);
	uint32_t id = g_next_clip++;
	if (id == 0)
		id = g_next_clip++;
	g_clips.emplace(id, std::move(clip));
	return id;
}

void unregister_pcm(uint32_t clip_id)
{
	std::lock_guard<std::mutex> lock(g_mutex);
	for (Voice& v : g_voices)
	{
		if (v.clip_id == clip_id)
			v.active = false;
	}
	g_clips.erase(clip_id);
}

int play_clip(uint32_t clip_id, bool loop, int volume_mb)
{
	if (clip_id == 0 || g_dev == 0)
		return -1;
	std::lock_guard<std::mutex> lock(g_mutex);
	if (g_clips.find(clip_id) == g_clips.end())
		return -1;

	int slot = -1;
	for (int i = 0; i < kMaxVoices; ++i)
	{
		if (!g_voices[i].active)
		{
			slot = i;
			break;
		}
	}
	if (slot < 0)
		slot = 0;

	Voice& v = g_voices[slot];
	v.clip_id = clip_id;
	v.frame_pos = 0;
	v.gain = mb_to_gain(volume_mb);
	v.loop = loop;
	v.active = true;
	return slot;
}

void stop_clip(uint32_t clip_id)
{
	std::lock_guard<std::mutex> lock(g_mutex);
	for (Voice& v : g_voices)
	{
		if (v.clip_id == clip_id)
			v.active = false;
	}
}

void set_clip_volume(uint32_t clip_id, int volume_mb)
{
	std::lock_guard<std::mutex> lock(g_mutex);
	float g = mb_to_gain(volume_mb);
	for (Voice& v : g_voices)
	{
		if (v.clip_id == clip_id)
			v.gain = g;
	}
}

bool is_clip_playing(uint32_t clip_id)
{
	std::lock_guard<std::mutex> lock(g_mutex);
	for (const Voice& v : g_voices)
	{
		if (v.active && v.clip_id == clip_id)
			return true;
	}
	return false;
}

void set_master_volume(int volume_mb)
{
	std::lock_guard<std::mutex> lock(g_mutex);
	g_master_gain = mb_to_gain(volume_mb);
}
} // namespace tm_audio

#endif // !defined(_WIN32)
