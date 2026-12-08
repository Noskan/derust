#include "core/pch.h"
#include "audio/DirShow.h"
#include "core/TMGlobal.h"
#include "world/tmclient_world_audio_ffi.h"

#include <cstdio>
#include <vector>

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

void ConvertBGM(const char* szFileName)
{
    if (!szFileName || szFileName[0] == '\0')
        return;

    // Fixed DirShow.cpp:59-60 format-string UB + stack over-read + char-to-char* AV crash.
    char szBonPath[MAX_PATH] = {};
    if (!tmclient_audio_bgm_resolve_bon_path(
            szFileName,
            reinterpret_cast<uint8_t*>(szBonPath),
            sizeof(szBonPath)))
    {
        return;
    }

    FILE* fpIn = fopen(szBonPath, "rb");
    if (!fpIn)
        return;

    if (fseek(fpIn, 0, SEEK_END) != 0)
    {
        fclose(fpIn);
        return;
    }
    const long fileLen = ftell(fpIn);
    if (fileLen <= 0 || fseek(fpIn, 0, SEEK_SET) != 0)
    {
        fclose(fpIn);
        return;
    }

    std::vector<uint8_t> buffer(static_cast<size_t>(fileLen));
    const size_t bytesRead = fread(buffer.data(), 1, buffer.size(), fpIn);
    fclose(fpIn);
    if (bytesRead != buffer.size())
        return;

    if (!tmclient_audio_bgm_decode_bon(buffer.data(), buffer.size()))
        return;

    FILE* fpOut = fopen(szFileName, "wb");
    if (fpOut)
    {
        fwrite(buffer.data(), 1, buffer.size(), fpOut);
        fclose(fpOut);
    }
}

DS_SOUND_CHANNEL::DS_SOUND_CHANNEL()
{
    basic_audio = nullptr;
    media_seeking = nullptr;
    media_control = nullptr;
    graph_builder = nullptr;
    media_event = nullptr;
    init_flag = false;

    CoInitialize(nullptr);

    if (FAILED(CoCreateInstance(
            CLSID_FilterGraph,
            nullptr,
            CLSCTX_INPROC_SERVER | CLSCTX_INPROC_HANDLER,
            IID_IGraphBuilder,
            reinterpret_cast<LPVOID*>(&graph_builder))))
    {
        init_flag = false;
    }
    else if (FAILED(graph_builder->QueryInterface(IID_IMediaControl, reinterpret_cast<void**>(&media_control))))
    {
        init_flag = false;
    }
    else if (FAILED(graph_builder->QueryInterface(IID_IMediaSeeking, reinterpret_cast<void**>(&media_seeking))))
    {
        init_flag = false;
    }
    else if (FAILED(graph_builder->QueryInterface(IID_IBasicAudio, reinterpret_cast<void**>(&basic_audio))))
    {
        init_flag = false;
    }
    else if (FAILED(graph_builder->QueryInterface(IID_IMediaEventEx, reinterpret_cast<void**>(&media_event))))
    {
        init_flag = false;
    }
    else if (g_pApp != nullptr)
    {
        init_flag = SUCCEEDED(media_event->SetNotifyWindow(reinterpret_cast<OAHWND>(g_pApp->GetSafeHwnd()), 1125, 0));
    }
}

DS_SOUND_CHANNEL::~DS_SOUND_CHANNEL()
{
    CleanGraph();

    SAFE_RELEASE(media_event);
    SAFE_RELEASE(basic_audio);
    SAFE_RELEASE(media_seeking);
    SAFE_RELEASE(media_control);
    SAFE_RELEASE(graph_builder);

    CoUninitialize();
}

void DS_SOUND_CHANNEL::InitClass()
{
    CleanGraph();

    SAFE_RELEASE(media_event);
    SAFE_RELEASE(basic_audio);
    SAFE_RELEASE(media_seeking);
    SAFE_RELEASE(media_control);
    SAFE_RELEASE(graph_builder);

    CoUninitialize();
}

char DS_SOUND_CHANNEL::CleanGraph()
{
    if (!init_flag || !graph_builder)
        return 0;

    if (media_control)
        media_control->Stop();

    IEnumFilters* pFilterEnum = nullptr;
    if (FAILED(graph_builder->EnumFilters(&pFilterEnum)) || !pFilterEnum)
        return 0;

    IBaseFilter* ppFilters[32] = {};
    int iFiltCount = 0;
    pFilterEnum->Reset();
    while (iFiltCount < 32 && pFilterEnum->Next(1, &ppFilters[iFiltCount], nullptr) == S_OK)
        ++iFiltCount;

    SAFE_RELEASE(pFilterEnum);

    for (int iPos = 0; iPos < iFiltCount; ++iPos)
    {
        graph_builder->RemoveFilter(ppFilters[iPos]);
        ppFilters[iPos]->Release();
    }

    return 1;
}

bool DS_SOUND_CHANNEL::HasFilter(IBaseFilter* filter)
{
    return false;
}

FILTER_STATE DS_SOUND_CHANNEL::GetState()
{
    return FILTER_STATE();
}

void DS_SOUND_CHANNEL::OnEvent()
{
    if (!media_event)
        return;

    long lParam1 = 0;
    long lParam2 = 0;
    long lEventCode = 0;

    if (SUCCEEDED(media_event->GetEvent(&lEventCode, &lParam1, &lParam2, 0)))
    {
        const bool completed = (lEventCode == 1);
        media_event->FreeEventParams(lEventCode, lParam1, lParam2);
        if (completed)
        {
            Stop();
            SetPosition(0ll);
            Run();
        }
    }
}

IGraphBuilder* DS_SOUND_CHANNEL::GetGraphBuilder()
{
    return graph_builder;
}

HRESULT DS_SOUND_CHANNEL::GetVolume(long* vol)
{
    if (!vol)
        return E_POINTER;
    if (!basic_audio)
    {
        *vol = -10000;
        return E_FAIL;
    }
    return basic_audio->get_Volume(vol);
}

HRESULT DS_SOUND_CHANNEL::SetVolume(long vol)
{
    const long clamped = static_cast<long>(tmclient_audio_clamp_volume(static_cast<int32_t>(vol)));
    return basic_audio ? basic_audio->put_Volume(clamped) : E_FAIL;
}

HRESULT DS_SOUND_CHANNEL::SetBalance(long bal)
{
    return basic_audio ? basic_audio->put_Balance(bal) : E_FAIL;
}

HRESULT DS_SOUND_CHANNEL::Run()
{
    return media_control ? media_control->Run() : E_FAIL;
}

HRESULT DS_SOUND_CHANNEL::Stop()
{
    return media_control ? media_control->Stop() : E_FAIL;
}

HRESULT DS_SOUND_CHANNEL::Pause()
{
    return media_control ? media_control->Pause() : E_FAIL;
}

HRESULT DS_SOUND_CHANNEL::SetPosition(long long pos)
{
    return media_seeking ? media_seeking->SetPositions(&pos, 1u, &pos, 0) : E_FAIL;
}

DS_SOUND_MANAGER::DS_SOUND_MANAGER(int nChannelNum, int lBGMVolume)
{
    m_hwndASFPlayer = nullptr;
    channels = nullptr;
    cur_channel = 1;
    channel_num = 0;
    m_lBGMVolume = tmclient_audio_clamp_volume(lBGMVolume);

    if (nChannelNum >= 1)
    {
        channels = new DS_SOUND_CHANNEL[nChannelNum];
        this->channel_num = nChannelNum;
        init_flag = true;
    }
    else
    {
        init_flag = false;
    }
}

DS_SOUND_MANAGER::~DS_SOUND_MANAGER()
{
    if (channels)
    {
        delete[] channels;
        channels = nullptr;
    }

    if (m_szMusicPathOrigin[13][0])
        DeleteFileA(m_szMusicPathOrigin[13]);
    if (m_szMusicPathOrigin[14][0])
        DeleteFileA(m_szMusicPathOrigin[14]);
}

void DS_SOUND_MANAGER::InitClass(int nChannelNum)
{
    if (channels)
    {
        delete[] channels;
        channels = nullptr;
    }
    channel_num = 0;
    init_flag = false;
}

int DS_SOUND_MANAGER::PlaySoundA(const char* path, const bool BGM_flag)
{
    if (!init_flag || !channels || !path || path[0] == '\0')
        return -1;

    int32_t nextCur = static_cast<int32_t>(cur_channel);
    const int channel = tmclient_audio_bgm_select_channel(BGM_flag ? 1 : 0, channel_num, &nextCur);
    if (channel < 0 || channel >= channel_num)
        return -1;

    IGraphBuilder* graph_builder = channels[channel].GetGraphBuilder();
    if (!graph_builder)
        return -1;

    struct _stat64i32 temp = {};
    if (_stat64i32(path, &temp))
        return -1;

    wchar_t wFileName[260] = {};
    MultiByteToWideChar(0, 0, path, -1, wFileName, static_cast<int>(sizeof(wFileName) / sizeof(wchar_t)));

    if (channel && channels[channel].Stop())
        return -1;

    if (!channels[channel].CleanGraph())
        return -1;

    IBaseFilter* temp_filter = nullptr;
    if (FAILED(graph_builder->AddSourceFilter(wFileName, wFileName, &temp_filter)) || !temp_filter)
        return -1;

    IPin* pPin = nullptr;
    if (FAILED(temp_filter->FindPin(L"Output", &pPin)) || !pPin)
    {
        SAFE_RELEASE(temp_filter);
        return -1;
    }

    if (graph_builder->Render(pPin))
    {
        SAFE_RELEASE(pPin);
        SAFE_RELEASE(temp_filter);
        return -1;
    }

    SAFE_RELEASE(pPin);
    SAFE_RELEASE(temp_filter);

    channels[channel].SetPosition(0ll);
    channels[channel].Run();

    cur_channel = static_cast<int>(nextCur);
    return channel;
}

int DS_SOUND_MANAGER::PlayBGM(const char* path)
{
    return PlaySoundA(path, true);
}

void DS_SOUND_MANAGER::PlayMusic(int nIndex)
{
    m_nMusicIndex = nIndex;

    if (nIndex >= 0 && nIndex < 15)
    {
        StopBGM();

        if (nIndex == 13)
            ConvertBGM(m_szMusicPathOrigin[13]);
        else if (nIndex == 14)
            ConvertBGM(m_szMusicPathOrigin[14]);

        struct _stat64i32 temp = {};
        if (_stat64i32(m_szMusicPath[nIndex], &temp))
            PlayBGM(m_szMusicPathOrigin[nIndex]);
        else
            PlayBGM(m_szMusicPath[nIndex]);

        if (GetVolume(0) != -10000)
            SetVolume(0, m_lBGMVolume);
    }
}

void DS_SOUND_MANAGER::PlayMusic2(int nIndex)
{
    m_nCastleIndex = nIndex;

    if (nIndex >= 0 && nIndex < 15)
    {
        StopBGM();

        if (nIndex == 13)
            ConvertBGM(m_szMusicPathOrigin[13]);
        else if (nIndex == 14)
            ConvertBGM(m_szMusicPathOrigin[14]);

        struct _stat64i32 temp = {};
        if (_stat64i32(m_szMusicPath[nIndex], &temp))
            PlayBGM(m_szMusicPathOrigin[nIndex]);
        else
            PlayBGM(m_szMusicPath[nIndex]);

        if (GetVolume(0) != -10000)
            SetVolume(0, m_lBGMVolume);
    }
}

void DS_SOUND_MANAGER::PlayASF(char* szURL)
{
}

void DS_SOUND_MANAGER::StopASF()
{
}

void DS_SOUND_MANAGER::OnEvent()
{
    if (channels && channel_num > 0)
        channels[0].OnEvent();
}

HRESULT DS_SOUND_MANAGER::RunAll()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::StopAll()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::PauseAll()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::RunSounds()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::StopSounds()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::PauseSounds()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::StopBGM()
{
    return (channels && channel_num > 0) ? channels[0].Stop() : E_FAIL;
}

HRESULT DS_SOUND_MANAGER::Run()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::Stop()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::Pause()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::SetEntVolume()
{
    return E_NOTIMPL;
}

HRESULT DS_SOUND_MANAGER::SetEntBalance()
{
    return E_NOTIMPL;
}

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
