#if !defined(_WIN32)

#include "core/pch.h"
#include "audio/DirShow.h"
#include "audio/TMVideoWnd.h"
#include "audio/dsutil.h"
#include "core/TMGlobal.h"
#include "platform/audio_sdl.h"
#include "platform/vfs.h"
#include "world/tmclient_world_audio_ffi.h"

#include <cstdio>
#include <cstring>
#include <vector>

// ---------------------------------------------------------------------------
// Portable CSound / CSoundManager / CWaveFile backed by SDL2 Audio + Rust FFI
// ---------------------------------------------------------------------------
namespace
{
class SdlSoundBuffer final : public IDirectSoundBuffer
{
public:
	explicit SdlSoundBuffer(uint32_t clip_id) : clip_id_(clip_id) {}
	~SdlSoundBuffer() override
	{
		if (clip_id_ != 0)
			tm_audio::unregister_pcm(clip_id_);
	}
	uint32_t clip_id() const { return clip_id_; }
	HRESULT GetStatus(LPDWORD pdwStatus) override
	{
		if (pdwStatus)
			*pdwStatus = tm_audio::is_clip_playing(clip_id_) ? DSBSTATUS_PLAYING : 0u;
		return S_OK;
	}
	HRESULT SetVolume(LONG vol) override
	{
		vol_ = tmclient_audio_clamp_volume(vol);
		tm_audio::set_clip_volume(clip_id_, vol_);
		return S_OK;
	}
	HRESULT Play(DWORD, DWORD, DWORD dwFlags) override
	{
		tm_audio::play_clip(clip_id_, (dwFlags & DSBPLAY_LOOPING) != 0, vol_);
		return S_OK;
	}
	HRESULT Stop() override
	{
		tm_audio::stop_clip(clip_id_);
		return S_OK;
	}

private:
	uint32_t clip_id_ = 0;
	int vol_ = 0;
};
} // namespace

CWaveFile::CWaveFile()
    : m_pwfx(nullptr), m_hmmio(nullptr), m_ck{}, m_ckRiff{}, m_dwSize(0), m_mmioinfoOut{},
      m_dwFlags(0), m_bIsReadingFromMemory(FALSE), m_pbData(nullptr), m_pbDataCur(nullptr),
      m_ulDataSize(0), m_pResourceBuffer(nullptr) {}
CWaveFile::~CWaveFile() { Close(); }
HRESULT CWaveFile::Open(LPTSTR, WAVEFORMATEX*, DWORD) { return S_OK; }
HRESULT CWaveFile::OpenFromMemory(BYTE*, ULONG, WAVEFORMATEX*, DWORD) { return S_OK; }
HRESULT CWaveFile::Close() { return S_OK; }
HRESULT CWaveFile::ReadMMIO() { return S_OK; }
HRESULT CWaveFile::WriteMMIO(WAVEFORMATEX*) { return S_OK; }

CSound::CSound(LPDIRECTSOUNDBUFFER* apDSBuffer, DWORD dwDSBufferSize, DWORD dwNumBuffers, CWaveFile* pWaveFile)
    : m_apDSBuffer(apDSBuffer), m_dwDSBufferSize(dwDSBufferSize), m_pWaveFile(pWaveFile),
      m_dwNumBuffers(dwNumBuffers), m_dwCreationFlags(0) {}

CSound::~CSound()
{
	if (m_apDSBuffer)
	{
		for (DWORD i = 0; i < m_dwNumBuffers; ++i)
			delete m_apDSBuffer[i];
		delete[] m_apDSBuffer;
		m_apDSBuffer = nullptr;
	}
	delete m_pWaveFile;
}

unsigned int CSound::GetBufferCount() { return m_dwNumBuffers; }
HRESULT CSound::Get3DBufferInterface(DWORD, LPDIRECTSOUND3DBUFFER* pp) { if (pp) *pp = nullptr; return E_NOTIMPL; }
HRESULT CSound::FillBufferWithSound(LPDIRECTSOUNDBUFFER, BOOL) { return S_OK; }
HRESULT CSound::RestoreBuffer(LPDIRECTSOUNDBUFFER, BOOL* pb) { if (pb) *pb = FALSE; return S_OK; }
LPDIRECTSOUNDBUFFER CSound::GetBuffer(DWORD dwIndex)
{
	return (m_apDSBuffer && dwIndex < m_dwNumBuffers) ? m_apDSBuffer[dwIndex] : nullptr;
}
LPDIRECTSOUNDBUFFER CSound::GetFreeBuffer()
{
	return (m_apDSBuffer && m_dwNumBuffers > 0) ? m_apDSBuffer[0] : nullptr;
}
HRESULT CSound::Play(DWORD, DWORD dwFlags, LONG lVolume, LONG, LONG)
{
	LPDIRECTSOUNDBUFFER buf = GetFreeBuffer();
	if (!buf)
		return E_FAIL;
	if (lVolume != 0)
		buf->SetVolume(lVolume);
	return buf->Play(0, 0, dwFlags);
}
HRESULT CSound::Play3D(LPDS3DBUFFER, DWORD dwPriority, DWORD dwFlags, LONG)
{
	return Play(dwPriority, dwFlags, 0, -1, 0);
}
HRESULT CSound::Stop()
{
	if (!m_apDSBuffer) return S_OK;
	for (DWORD i = 0; i < m_dwNumBuffers; ++i)
		if (m_apDSBuffer[i]) m_apDSBuffer[i]->Stop();
	return S_OK;
}
HRESULT CSound::Reset() { return Stop(); }
BOOL CSound::IsSoundPlaying()
{
	if (!m_apDSBuffer) return FALSE;
	for (DWORD i = 0; i < m_dwNumBuffers; ++i)
	{
		DWORD st = 0;
		if (m_apDSBuffer[i] && SUCCEEDED(m_apDSBuffer[i]->GetStatus(&st)) && (st & DSBSTATUS_PLAYING))
			return TRUE;
	}
	return FALSE;
}

CStreamingSound::CStreamingSound(LPDIRECTSOUNDBUFFER pDSBuffer, DWORD dwDSBufferSize, CWaveFile* pWaveFile, DWORD dwNotifySize)
    : CSound(&pDSBuffer, dwDSBufferSize, 1, pWaveFile),
      m_dwLastPlayPos(0), m_dwPlayProgress(0), m_dwNotifySize(dwNotifySize),
      m_dwNextWriteOffset(0), m_bFillNextNotificationWithSilence(FALSE) {}
CStreamingSound::~CStreamingSound() = default;
HRESULT CStreamingSound::HandleWaveStreamNotification(BOOL) { return S_OK; }
HRESULT CStreamingSound::Reset() { return S_OK; }

CSoundManager::CSoundManager()
    : m_pDS(nullptr), m_stSoundDataList{}, m_nSoundVolume(0), m_bMute(0),
      m_pDSListener(nullptr), m_dsListenerParams{}
{
	g_pSoundManager = this;
}

CSoundManager::~CSoundManager()
{
	for (int i = 0; i < MAX_SOUNDLIST; ++i)
	{
		delete m_stSoundDataList[i].pSoundData;
		m_stSoundDataList[i].pSoundData = nullptr;
	}
	if (g_pSoundManager == this)
		g_pSoundManager = nullptr;
}

HRESULT CSoundManager::Initialize(HWND, DWORD, DWORD, DWORD, DWORD)
{
	tm_audio::init();
	return S_OK;
}

HRESULT CSoundManager::SetPrimaryBufferFormat(DWORD, DWORD, DWORD) { return S_OK; }
HRESULT CSoundManager::Get3DListenerInterface(LPDIRECTSOUND3DLISTENER* pp) { if (pp) *pp = nullptr; return S_OK; }

int CSoundManager::LoadSoundData()
{
	std::vector<uint8_t> text_bytes;
	if (!tm_vfs::read_all(SoundList_Path, text_bytes) || text_bytes.empty())
		return 0;

	std::vector<uint8_t> paths(MAX_SOUNDLIST * 256, 0);
	std::vector<int32_t> channels(MAX_SOUNDLIST, 0);
	tmclient_audio_parse_sound_list(text_bytes.data(), text_bytes.size(), paths.data(), channels.data());

	for (int i = 0; i < MAX_SOUNDLIST; ++i)
	{
		std::memcpy(m_stSoundDataList[i].szFileName, &paths[static_cast<size_t>(i) * 256], 256);
		m_stSoundDataList[i].szFileName[255] = '\0';
		m_stSoundDataList[i].nChannel = channels[i];
	}
	return 1;
}

HRESULT CSoundManager::Create(CSound** ppSound, LPTSTR strWaveFileName, DWORD, GUID, DWORD)
{
	if (!ppSound || !strWaveFileName)
		return E_INVALIDARG;
	*ppSound = nullptr;

#if defined(__EMSCRIPTEN__)
	if (!tm_vfs::ensure_local_or_fetch_async(strWaveFileName))
		return E_FAIL;
#endif

	std::vector<uint8_t> raw;
	if (!tm_vfs::read_all(strWaveFileName, raw) || raw.empty())
		return E_FAIL;

	TmWavHeaderC hdr{};
	if (tmclient_audio_wav_scan(raw.data(), raw.size(), &hdr, nullptr, 0) != 1)
		return E_FAIL;
	if (hdr.data_offset + hdr.data_len > raw.size())
		return E_FAIL;

	uint32_t clip_id = tm_audio::register_pcm(
	    raw.data() + hdr.data_offset,
	    hdr.data_len,
	    static_cast<int>(hdr.samples_per_sec),
	    static_cast<int>(hdr.channels),
	    static_cast<int>(hdr.bits_per_sample));
	if (clip_id == 0)
		return E_FAIL;

	auto** bufs = new LPDIRECTSOUNDBUFFER[1];
	bufs[0] = new SdlSoundBuffer(clip_id);
	bufs[0]->SetVolume(m_nSoundVolume);
	*ppSound = new CSound(bufs, hdr.data_len, 1, nullptr);
	return S_OK;
}

HRESULT CSoundManager::CreateFromMemory(CSound** ppSound, BYTE*, ULONG, LPWAVEFORMATEX, DWORD, GUID, DWORD)
{
	if (ppSound) *ppSound = nullptr;
	return E_NOTIMPL;
}

HRESULT CSoundManager::CreateStreaming(CStreamingSound** pp, LPTSTR, DWORD, GUID, DWORD, DWORD, HANDLE)
{
	if (pp) *pp = nullptr;
	return E_NOTIMPL;
}

CSound* CSoundManager::GetSoundData(int nIndex)
{
	if (nIndex < 0 || nIndex >= MAX_SOUNDLIST || m_bMute)
		return nullptr;
	if (m_stSoundDataList[nIndex].pSoundData == nullptr && m_stSoundDataList[nIndex].szFileName[0] != '\0')
	{
		Create(&m_stSoundDataList[nIndex].pSoundData, m_stSoundDataList[nIndex].szFileName, 0, GUID_NULL, 1);
	}
	return m_stSoundDataList[nIndex].pSoundData;
}

void CSoundManager::SetSoundVolumeByIndex(int nIndex, int nVolume)
{
	if (nIndex < 0 || nIndex >= MAX_SOUNDLIST)
		return;
	int clamped = tmclient_audio_clamp_volume(nVolume);
	if (m_stSoundDataList[nIndex].pSoundData && m_stSoundDataList[nIndex].pSoundData->GetBuffer(0))
		m_stSoundDataList[nIndex].pSoundData->GetBuffer(0)->SetVolume(clamped);
}

void CSoundManager::SetSoundVolume(int nVolume)
{
	m_nSoundVolume = tmclient_audio_clamp_volume(nVolume);
	tm_audio::set_master_volume(m_nSoundVolume);
}

// ---------------------------------------------------------------------------
// Portable DS_SOUND_CHANNEL / DS_SOUND_MANAGER (BGM) & TMVideoWnd
// ---------------------------------------------------------------------------
int DS_SOUND_MANAGER::m_nMusicIndex = -1;
int DS_SOUND_MANAGER::m_nCastleIndex = -1;
char DS_SOUND_MANAGER::m_szMusicPathOrigin[15][256] = {
    "music\\login.mp3",
    "music\\town01.mp3",
    "music\\field01.mp3",
    "music\\town02.mp3",
    "music\\field02.mp3",
    "music\\dungeon01.mp3",
    "music\\kingdom.mp3",
    "music\\dungeon02.mp3",
    "music\\town03.mp3",
    "music\\field03.mp3",
    "music\\CastleWar.mp3",
    "music\\kepra.mp3",
    "music\\khepraBoss.mp3",
    "",
    ""
};
char DS_SOUND_MANAGER::m_szMusicPath[15][256] = {
    "music\\login.mp3",
    "music\\town01.mp3",
    "music\\field01.mp3",
    "music\\town02.mp3",
    "music\\field02.mp3",
    "music\\dungeon01.mp3",
    "music\\kingdom.mp3",
    "music\\dungeon02.mp3",
    "music\\town03.mp3",
    "music\\field03.mp3",
    "music\\CastleWar.mp3",
    "music\\kepra.mp3",
    "music\\khepraBoss.mp3",
    "",
    ""
};

namespace
{
int g_bgm_live_vol_mb = 0;
} // namespace

DS_SOUND_CHANNEL::DS_SOUND_CHANNEL()
    : graph_builder(nullptr), media_control(nullptr), media_seeking(nullptr),
      basic_audio(nullptr), media_event(nullptr), init_flag(false) {}
DS_SOUND_CHANNEL::~DS_SOUND_CHANNEL() = default;
void DS_SOUND_CHANNEL::InitClass() { init_flag = true; }
char DS_SOUND_CHANNEL::CleanGraph() { return 1; }
bool DS_SOUND_CHANNEL::HasFilter(IBaseFilter*) { return false; }
FILTER_STATE DS_SOUND_CHANNEL::GetState() { return State_Stopped; }
void DS_SOUND_CHANNEL::OnEvent() {}
IGraphBuilder* DS_SOUND_CHANNEL::GetGraphBuilder() { return nullptr; }
HRESULT DS_SOUND_CHANNEL::GetVolume(long* vol) { if (vol) *vol = g_bgm_live_vol_mb; return S_OK; }
HRESULT DS_SOUND_CHANNEL::SetVolume(long vol)
{
	g_bgm_live_vol_mb = tmclient_audio_clamp_volume(static_cast<int>(vol));
	tm_audio::set_bgm_volume(g_bgm_live_vol_mb);
	return S_OK;
}
HRESULT DS_SOUND_CHANNEL::SetBalance(long) { return S_OK; }
HRESULT DS_SOUND_CHANNEL::Run() { tm_audio::pause_bgm(false); return S_OK; }
HRESULT DS_SOUND_CHANNEL::Stop() { tm_audio::stop_bgm(); return S_OK; }
HRESULT DS_SOUND_CHANNEL::Pause() { tm_audio::pause_bgm(true); return S_OK; }
HRESULT DS_SOUND_CHANNEL::SetPosition(long long) { return S_OK; }

DS_SOUND_MANAGER::DS_SOUND_MANAGER(int num, int vol)
    : m_lBGMVolume(tmclient_audio_clamp_volume(vol)), channels(nullptr), init_flag(false),
      cur_channel(0), channel_num(num > 0 ? num : 1), m_hwndASFPlayer(nullptr)
{
	g_bgm_live_vol_mb = m_lBGMVolume;
	tm_audio::set_bgm_volume(g_bgm_live_vol_mb);
	InitClass(channel_num);
}
DS_SOUND_MANAGER::~DS_SOUND_MANAGER()
{
	tm_audio::stop_bgm();
	delete[] channels;
	channels = nullptr;
}
void DS_SOUND_MANAGER::InitClass(int num)
{
	delete[] channels;
	channel_num = num > 0 ? num : 1;
	channels = new DS_SOUND_CHANNEL[channel_num];
	init_flag = true;
}
int DS_SOUND_MANAGER::PlaySoundA(const char* path, const bool BGM_flag)
{
	if (!BGM_flag || !path || !path[0])
		return 0;
	tm_audio::play_bgm(path, g_bgm_live_vol_mb);
	return 1;
}
int DS_SOUND_MANAGER::PlayBGM(const char* path)
{
	return PlaySoundA(path, true);
}
void DS_SOUND_MANAGER::PlayMusic(int nIndex)
{
	m_nMusicIndex = nIndex;
	if (nIndex < 0 || nIndex >= 15)
		return;
	const char* path = (m_szMusicPath[nIndex][0] != '\0') ? m_szMusicPath[nIndex] : m_szMusicPathOrigin[nIndex];
	if (!path || !path[0])
		return;
	PlayBGM(path);
	if (GetVolume(0) != -10000)
		SetVolume(0, m_lBGMVolume);
}
void DS_SOUND_MANAGER::PlayMusic2(int nIndex)
{
	m_nCastleIndex = nIndex;
	if (nIndex < 0 || nIndex >= 15)
		return;
	const char* path = (m_szMusicPath[nIndex][0] != '\0') ? m_szMusicPath[nIndex] : m_szMusicPathOrigin[nIndex];
	if (!path || !path[0])
		return;
	PlayBGM(path);
	if (GetVolume(0) != -10000)
		SetVolume(0, m_lBGMVolume);
}
void DS_SOUND_MANAGER::PlayASF(char*) {}
void DS_SOUND_MANAGER::StopASF() {}
void DS_SOUND_MANAGER::OnEvent() {}
HRESULT DS_SOUND_MANAGER::RunAll() { tm_audio::pause_bgm(false); return S_OK; }
HRESULT DS_SOUND_MANAGER::StopAll() { tm_audio::stop_bgm(); return S_OK; }
HRESULT DS_SOUND_MANAGER::PauseAll() { tm_audio::pause_bgm(true); return S_OK; }
HRESULT DS_SOUND_MANAGER::RunSounds() { return S_OK; }
HRESULT DS_SOUND_MANAGER::StopSounds() { return S_OK; }
HRESULT DS_SOUND_MANAGER::PauseSounds() { return S_OK; }
HRESULT DS_SOUND_MANAGER::StopBGM() { tm_audio::stop_bgm(); return S_OK; }
HRESULT DS_SOUND_MANAGER::Run() { tm_audio::pause_bgm(false); return S_OK; }
HRESULT DS_SOUND_MANAGER::Stop() { tm_audio::stop_bgm(); return S_OK; }
HRESULT DS_SOUND_MANAGER::Pause() { tm_audio::pause_bgm(true); return S_OK; }
HRESULT DS_SOUND_MANAGER::SetEntVolume() { return S_OK; }
HRESULT DS_SOUND_MANAGER::SetEntBalance() { return S_OK; }
HRESULT DS_SOUND_MANAGER::SetVolume(const int which, const int vol)
{
	if (!channels || which < 0 || which >= channel_num)
		return E_INVALIDARG;
	return channels[which].SetVolume(tmclient_audio_clamp_volume(vol));
}
int DS_SOUND_MANAGER::GetVolume(const int which)
{
	if (!channels || which < 0 || which >= channel_num)
		return -10000;
	long vol = -10000;
	if (FAILED(channels[which].GetVolume(&vol)))
		return -10000;
	return static_cast<int>(vol);
}

TMVideoWnd::TMVideoWnd(int bFull)
    : m_szFileName{}, m_bFullscreen(bFull), m_psCurrent(PLAYSTATE::Stopped),
      m_pGB(nullptr), m_pMC(nullptr), m_pME(nullptr), m_pVW(nullptr), m_pBV(nullptr) {}
TMVideoWnd::~TMVideoWnd() = default;
HRESULT TMVideoWnd::PlayMovieInWindow(char*) { return E_FAIL; }
HRESULT TMVideoWnd::InitVideoWindow() { return E_FAIL; }
void TMVideoWnd::MoveVideoWindow() {}
void TMVideoWnd::CheckVisibility() {}
int TMVideoWnd::OpenClip(const char*) { return 0; } // Skip intro AVI cleanly on non-Windows
void TMVideoWnd::CloseClip() { m_psCurrent = PLAYSTATE::Stopped; }
void TMVideoWnd::CloseInterfaces() {}
HRESULT TMVideoWnd::ToggleFullScreen() { return S_OK; }
int TMVideoWnd::HandleGraphEvent() { return 1; }

#endif // !defined(_WIN32)
