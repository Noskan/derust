#include "platform/audio_sdl.h"

#if !defined(_WIN32)

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <string>
#include <vector>

#if defined(__EMSCRIPTEN__)

#include <emscripten/emscripten.h>

EM_JS(int, tm_webaudio_init, (float master_gain), {
	try {
		if (!window.__tmAudio || !window.__tmAudio.ctx || window.__tmAudio.ctx.state === 'closed') {
			const AudioCtx = window.AudioContext || window.webkitAudioContext;
			if (!AudioCtx) return 0;
			const ctx = new AudioCtx();
			const masterGain = ctx.createGain();
			masterGain.gain.value = master_gain;
			masterGain.connect(ctx.destination);
			window.__tmAudio = {
				ctx,
				masterGain,
				clips: new Map(),
				voices: [],
				unlockBound: false,
			};
		}
		const st = window.__tmAudio;
		st.masterGain.gain.value = master_gain;
		if (st.ctx.state === 'suspended') {
			st.ctx.resume().catch(() => {});
		}
		if (!st.unlockBound) {
			st.unlockBound = true;
			const unlock = () => {
				if (st.ctx && st.ctx.state === 'suspended') {
					st.ctx.resume().catch(() => {});
				}
				if (st.bgmEl && st.bgmWantPlay && st.bgmEl.paused && !st.bgmUserPaused) {
					st.bgmEl.play().catch(() => {});
				}
				if (st.ctx && st.ctx.state === 'running' && (!st.bgmWantPlay || !st.bgmEl || !st.bgmEl.paused)) {
					window.removeEventListener('pointerdown', unlock, true);
					window.removeEventListener('keydown', unlock, true);
					st.unlockBound = false;
				}
			};
			window.addEventListener('pointerdown', unlock, true);
			window.addEventListener('keydown', unlock, true);
		}
		return st.ctx.sampleRate | 0;
	} catch (e) {
		console.warn('[tm_audio] Web Audio init failed:', e);
		return 0;
	}
});

EM_JS(void, tm_webaudio_shutdown, (), {
	const st = window.__tmAudio;
	if (!st) return;
	for (const v of st.voices) {
		try { v.src.onended = null; v.src.stop(); } catch (_) {}
		try { v.src.disconnect(); v.gainNode.disconnect(); } catch (_) {}
	}
	st.voices.length = 0;
	st.clips.clear();
});

EM_JS(int, tm_webaudio_register_clip, (uint32_t clip_id, int channels, int frames, int sample_rate, const float* ch0, const float* ch1), {
	const st = window.__tmAudio;
	if (!st || !st.ctx || frames <= 0 || (channels !== 1 && channels !== 2)) return 0;
	try {
		const buf = st.ctx.createBuffer(channels, frames, sample_rate);
		const p0 = ch0 >>> 2;
		buf.getChannelData(0).set(HEAPF32.subarray(p0, p0 + frames));
		if (channels === 2 && ch1) {
			const p1 = ch1 >>> 2;
			buf.getChannelData(1).set(HEAPF32.subarray(p1, p1 + frames));
		}
		st.clips.set(clip_id >>> 0, buf);
		return 1;
	} catch (e) {
		console.warn('[tm_audio] createBuffer failed:', e);
		return 0;
	}
});

EM_JS(void, tm_webaudio_unregister_clip, (uint32_t clip_id), {
	const st = window.__tmAudio;
	if (!st) return;
	const id = clip_id >>> 0;
	for (let i = st.voices.length - 1; i >= 0; --i) {
		const v = st.voices[i];
		if (v.clipId === id) {
			st.voices.splice(i, 1);
			try { v.src.onended = null; v.src.stop(); } catch (_) {}
			try { v.src.disconnect(); v.gainNode.disconnect(); } catch (_) {}
		}
	}
	st.clips.delete(id);
});

EM_JS(int, tm_webaudio_play, (uint32_t clip_id, int loop, float gain, int max_voices), {
	const st = window.__tmAudio;
	if (!st || !st.ctx) return -1;
	const id = clip_id >>> 0;
	const buf = st.clips.get(id);
	if (!buf) return -1;
	if (st.ctx.state === 'suspended') {
		st.ctx.resume().catch(() => {});
	}
	const isLoop = loop !== 0;
	if (isLoop) {
		for (let i = st.voices.length - 1; i >= 0; --i) {
			const existing = st.voices[i];
			if (existing.clipId === id && existing.loop) {
				st.voices.splice(i, 1);
				try { existing.src.onended = null; existing.src.stop(); } catch (_) {}
				try { existing.src.disconnect(); existing.gainNode.disconnect(); } catch (_) {}
			}
		}
	}
	while (st.voices.length >= max_voices) {
		const oldest = st.voices.shift();
		if (oldest) {
			try { oldest.src.onended = null; oldest.src.stop(); } catch (_) {}
			try { oldest.src.disconnect(); oldest.gainNode.disconnect(); } catch (_) {}
		}
	}
	try {
		const src = st.ctx.createBufferSource();
		src.buffer = buf;
		src.loop = isLoop;
		const gainNode = st.ctx.createGain();
		gainNode.gain.value = gain;
		src.connect(gainNode);
		gainNode.connect(st.masterGain);
		const voice = { clipId: id, loop: isLoop, src, gainNode };
		src.onended = () => {
			const idx = st.voices.indexOf(voice);
			if (idx !== -1) st.voices.splice(idx, 1);
			try { src.disconnect(); gainNode.disconnect(); } catch (_) {}
		};
		st.voices.push(voice);
		src.start(0);
		return st.voices.length - 1;
	} catch (e) {
		console.warn('[tm_audio] play failed:', e);
		return -1;
	}
});

EM_JS(void, tm_webaudio_stop, (uint32_t clip_id), {
	const st = window.__tmAudio;
	if (!st) return;
	const id = clip_id >>> 0;
	for (let i = st.voices.length - 1; i >= 0; --i) {
		const v = st.voices[i];
		if (v.clipId === id) {
			st.voices.splice(i, 1);
			try { v.src.onended = null; v.src.stop(); } catch (_) {}
			try { v.src.disconnect(); v.gainNode.disconnect(); } catch (_) {}
		}
	}
});

EM_JS(void, tm_webaudio_set_clip_gain, (uint32_t clip_id, float gain), {
	const st = window.__tmAudio;
	if (!st) return;
	const id = clip_id >>> 0;
	for (const v of st.voices) {
		if (v.clipId === id) {
			v.gainNode.gain.value = gain;
		}
	}
});

EM_JS(int, tm_webaudio_is_playing, (uint32_t clip_id), {
	const st = window.__tmAudio;
	if (!st) return 0;
	const id = clip_id >>> 0;
	for (const v of st.voices) {
		if (v.clipId === id) return 1;
	}
	return 0;
});

EM_JS(void, tm_webaudio_set_master_gain, (float gain), {
	const st = window.__tmAudio;
	if (!st || !st.masterGain) return;
	st.sfxGainValue = gain;
	st.masterGain.gain.value = st.shellMuted ? 0.0 : gain;
});

EM_JS(void, tm_webaudio_play_bgm, (const char* path_ptr, float gain), {
	try {
		const norm = UTF8ToString(path_ptr);
		if (!norm) return;
		if (!window.__tmAudio) {
			window.__tmAudio = { ctx: null, masterGain: null, clips: new Map(), voices: [], unlockBound: false };
		}
		const st = window.__tmAudio;
		const encoded = norm.split("/").map(encodeURIComponent).join("/");
		const url = "/assets/" + encoded;
		if (!st.bgmEl) {
			const el = new Audio();
			el.loop = true;
			el.preload = "auto";
			st.bgmEl = el;
		}
		const el = st.bgmEl;
		st.bgmGainValue = Math.max(0.0, Math.min(1.0, gain));
		el.volume = st.shellMuted ? 0.0 : st.bgmGainValue;
		el.muted = !!st.shellMuted;
		st.bgmWantPlay = true;
		st.bgmUserPaused = false;
		if (st.bgmUrl !== url) {
			st.bgmUrl = url;
			el.src = url;
			el.currentTime = 0;
		}
		const p = el.play();
		if (p && typeof p.catch === "function") {
			p.catch(() => {
				if (!st.unlockBound) {
					st.unlockBound = true;
					const resumeBgm = () => {
						if (st.ctx && st.ctx.state === "suspended") st.ctx.resume().catch(() => {});
						if (st.bgmEl && st.bgmWantPlay && !st.bgmUserPaused && st.bgmEl.paused) {
							st.bgmEl.play().catch(() => {});
						}
						if (!st.bgmEl || !st.bgmEl.paused) {
							window.removeEventListener("pointerdown", resumeBgm, true);
							window.removeEventListener("keydown", resumeBgm, true);
							st.unlockBound = false;
						}
					};
					window.addEventListener("pointerdown", resumeBgm, true);
					window.addEventListener("keydown", resumeBgm, true);
				}
			});
		}
	} catch (e) {
		console.warn("[tm_audio] play_bgm failed:", e);
	}
});

EM_JS(void, tm_webaudio_stop_bgm, (), {
	const st = window.__tmAudio;
	if (!st || !st.bgmEl) return;
	st.bgmWantPlay = false;
	st.bgmUserPaused = false;
	st.bgmUrl = "";
	try {
		st.bgmEl.pause();
		st.bgmEl.currentTime = 0;
	} catch (_) {}
});

EM_JS(void, tm_webaudio_pause_bgm, (int paused), {
	const st = window.__tmAudio;
	if (!st || !st.bgmEl) return;
	if (paused) {
		st.bgmUserPaused = true;
		try { st.bgmEl.pause(); } catch (_) {}
	} else {
		st.bgmUserPaused = false;
		if (st.bgmWantPlay) {
			st.bgmEl.play().catch(() => {});
		}
	}
});

EM_JS(void, tm_webaudio_set_bgm_gain, (float gain), {
	const st = window.__tmAudio;
	if (!st) return;
	st.bgmGainValue = Math.max(0.0, Math.min(1.0, gain));
	if (st.bgmEl) {
		st.bgmEl.volume = st.shellMuted ? 0.0 : st.bgmGainValue;
	}
});

namespace tm_audio
{
namespace
{
constexpr int kMaxVoices = 32;
bool g_ready = false;
uint32_t g_next_clip = 1;
float g_master_gain = 1.0f;

float mb_to_gain(int mb)
{
	if (mb <= -9999)
		return 0.0f;
	if (mb >= 0)
		return 1.0f;
	return std::pow(10.0f, static_cast<float>(mb) / 2000.0f);
}
} // namespace

bool init()
{
	if (g_ready)
		return true;
	int sr = tm_webaudio_init(g_master_gain);
	if (sr <= 0)
		return false;
	g_ready = true;
	std::fprintf(stderr, "[tm_audio] Web Audio API ready (%d Hz, native off-main-thread graph)\n", sr);
	return true;
}

void shutdown()
{
	tm_webaudio_stop_bgm();
	tm_webaudio_shutdown();
	g_ready = false;
}

uint32_t register_pcm(const uint8_t* pcm_bytes, size_t byte_len, int sample_rate, int channels, int bits_per_sample)
{
	if (!pcm_bytes || byte_len == 0 || sample_rate <= 0 || (channels != 1 && channels != 2) ||
	    (bits_per_sample != 8 && bits_per_sample != 16))
		return 0;

	if (!g_ready && !init())
		return 0;

	const size_t bytes_per_sample = static_cast<size_t>(bits_per_sample / 8);
	const size_t src_frames = byte_len / (bytes_per_sample * static_cast<size_t>(channels));
	if (src_frames == 0)
		return 0;

	auto read_f32 = [&](size_t frame, int ch) -> float {
		int c = (channels == 1) ? 0 : ch;
		size_t idx = (frame * static_cast<size_t>(channels) + static_cast<size_t>(c)) * bytes_per_sample;
		if (bits_per_sample == 8)
			return (static_cast<float>(pcm_bytes[idx]) - 128.0f) / 128.0f;
		int16_t s = 0;
		std::memcpy(&s, pcm_bytes + idx, 2);
		return static_cast<float>(s) / 32768.0f;
	};

	// W3C Web Audio guarantees [8000, 96000] Hz; WYD has a few legacy 5512/7350 Hz WAVs.
	const int dst_rate = (sample_rate < 8000) ? 22050 : (sample_rate > 96000 ? 48000 : sample_rate);
	size_t dst_frames = src_frames;
	std::vector<float> ch0;
	std::vector<float> ch1;

	if (dst_rate == sample_rate)
	{
		ch0.resize(dst_frames);
		if (channels == 2)
			ch1.resize(dst_frames);
		for (size_t i = 0; i < dst_frames; ++i)
		{
			ch0[i] = read_f32(i, 0);
			if (channels == 2)
				ch1[i] = read_f32(i, 1);
		}
	}
	else
	{
		const double ratio = static_cast<double>(sample_rate) / static_cast<double>(dst_rate);
		dst_frames = std::max<size_t>(1, static_cast<size_t>(std::llround(static_cast<double>(src_frames) / ratio)));
		ch0.resize(dst_frames);
		if (channels == 2)
			ch1.resize(dst_frames);
		for (size_t i = 0; i < dst_frames; ++i)
		{
			double pos = static_cast<double>(i) * ratio;
			size_t i0 = std::min(src_frames - 1, static_cast<size_t>(pos));
			size_t i1 = std::min(src_frames - 1, i0 + 1);
			float frac = static_cast<float>(pos - static_cast<double>(i0));
			float s0 = read_f32(i0, 0);
			float s1 = read_f32(i1, 0);
			ch0[i] = s0 + (s1 - s0) * frac;
			if (channels == 2)
			{
				float r0 = read_f32(i0, 1);
				float r1 = read_f32(i1, 1);
				ch1[i] = r0 + (r1 - r0) * frac;
			}
		}
	}

	uint32_t id = g_next_clip++;
	if (id == 0)
		id = g_next_clip++;

	int ok = tm_webaudio_register_clip(
	    id,
	    channels,
	    static_cast<int>(dst_frames),
	    dst_rate,
	    ch0.data(),
	    channels == 2 ? ch1.data() : nullptr);
	return ok ? id : 0;
}

void unregister_pcm(uint32_t clip_id)
{
	if (clip_id != 0)
		tm_webaudio_unregister_clip(clip_id);
}

int play_clip(uint32_t clip_id, bool loop, int volume_mb)
{
	if (clip_id == 0 || !g_ready)
		return -1;
	return tm_webaudio_play(clip_id, loop ? 1 : 0, mb_to_gain(volume_mb), kMaxVoices);
}

void stop_clip(uint32_t clip_id)
{
	if (clip_id != 0)
		tm_webaudio_stop(clip_id);
}

void set_clip_volume(uint32_t clip_id, int volume_mb)
{
	if (clip_id != 0)
		tm_webaudio_set_clip_gain(clip_id, mb_to_gain(volume_mb));
}

bool is_clip_playing(uint32_t clip_id)
{
	if (clip_id == 0 || !g_ready)
		return false;
	return tm_webaudio_is_playing(clip_id) != 0;
}

void set_master_volume(int volume_mb)
{
	g_master_gain = mb_to_gain(volume_mb);
	tm_webaudio_set_master_gain(g_master_gain);
}

void play_bgm(const char* rel_path, int volume_mb)
{
	if (!rel_path || !rel_path[0])
		return;
	std::string s = rel_path;
	for (char& ch : s)
	{
		if (ch == '\\')
			ch = '/';
	}
	while (s.size() >= 2 && s[0] == '.' && s[1] == '/')
		s.erase(0, 2);
	std::string clean;
	clean.reserve(s.size());
	bool prev_slash = false;
	for (char ch : s)
	{
		if (ch == '/')
		{
			if (!prev_slash && !clean.empty())
				clean.push_back('/');
			prev_slash = true;
		}
		else
		{
			clean.push_back(ch);
			prev_slash = false;
		}
	}
	if (!clean.empty())
		tm_webaudio_play_bgm(clean.c_str(), mb_to_gain(volume_mb));
}

void stop_bgm()
{
	tm_webaudio_stop_bgm();
}

void pause_bgm(bool paused)
{
	tm_webaudio_pause_bgm(paused ? 1 : 0);
}

void set_bgm_volume(int volume_mb)
{
	tm_webaudio_set_bgm_gain(mb_to_gain(volume_mb));
}
} // namespace tm_audio

#else // Native POSIX / Linux SDL2 Audio mixer

#include <SDL2/SDL.h>

#include <mutex>
#include <unordered_map>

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

void play_bgm(const char*, int) {}
void stop_bgm() {}
void pause_bgm(bool) {}
void set_bgm_volume(int) {}
} // namespace tm_audio

#endif // defined(__EMSCRIPTEN__)

#endif // !defined(_WIN32)
