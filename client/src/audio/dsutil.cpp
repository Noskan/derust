#include "core/pch.h"
#include "audio/dsutil.h"
#include "world/tmclient_world_audio_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include <vector>

CSoundManager::CSoundManager()
{
    m_pDS = nullptr;
    m_nSoundVolume = 0;

    g_pSoundManager = this;
    m_bMute = 0;
    m_pDSListener = nullptr;
    memset(&m_dsListenerParams, 0, sizeof(m_dsListenerParams));

    for (int i = 0; i < MAX_SOUNDLIST; ++i)
    {
        memset(m_stSoundDataList[i].szFileName, 0, sizeof(m_stSoundDataList[i].szFileName));
        m_stSoundDataList[i].pSoundData = nullptr;
        m_stSoundDataList[i].nChannel = 1;
    }
}

CSoundManager::~CSoundManager()
{
    SAFE_RELEASE(m_pDSListener);

    for (int i = 0; i < MAX_SOUNDLIST; ++i)
    {
        if (m_stSoundDataList[i].pSoundData)
        {
            delete m_stSoundDataList[i].pSoundData;
            m_stSoundDataList[i].pSoundData = nullptr;
        }
    }

    SAFE_RELEASE(m_pDS);
}

int CSoundManager::LoadSoundData()
{
    return 1;
}

HRESULT CSoundManager::Initialize(HWND hWnd, DWORD dwCoopLevel, DWORD dwPrimaryChannels, DWORD dwPrimaryFreq, DWORD dwPrimaryBitRate)
{
    SAFE_RELEASE(m_pDS);

    HRESULT hr = DirectSoundCreate8(nullptr, &m_pDS, nullptr);
    if (SUCCEEDED(hr))
    {
        hr = m_pDS->SetCooperativeLevel(hWnd, dwCoopLevel);
        if (SUCCEEDED(hr))
        {
            SetPrimaryBufferFormat(dwPrimaryChannels, dwPrimaryFreq, dwPrimaryBitRate);

            FILE* fp = nullptr;
            fopen_s(&fp, SoundList_Path, "rb");
            if (fp)
            {
                std::vector<uint8_t> rawTxt;
                uint8_t chunk[4096];
                for (;;)
                {
                    const size_t n = fread(chunk, 1u, sizeof(chunk), fp);
                    if (n > 0)
                        rawTxt.insert(rawTxt.end(), chunk, chunk + n);
                    if (n < sizeof(chunk))
                        break;
                }
                fclose(fp);

                std::vector<uint8_t> parsedPaths(static_cast<size_t>(MAX_SOUNDLIST) * 256u, 0u);
                std::vector<int32_t> parsedChans(static_cast<size_t>(MAX_SOUNDLIST), 1);
                if (tmclient_audio_parse_sound_list(
                        rawTxt.data(),
                        rawTxt.size(),
                        parsedPaths.data(),
                        parsedChans.data()) >= 0)
                {
                    for (int idx = 1; idx < MAX_SOUNDLIST; ++idx)
                    {
                        const uint8_t* srcPath = &parsedPaths[static_cast<size_t>(idx) * 256u];
                        if (srcPath[0] != 0)
                        {
                            memcpy(m_stSoundDataList[idx].szFileName, srcPath, 256u);
                            m_stSoundDataList[idx].szFileName[255] = '\0';
                            m_stSoundDataList[idx].nChannel = parsedChans[static_cast<size_t>(idx)];
                        }
                    }
                }
            }

            Get3DListenerInterface(&m_pDSListener);
            memset(&m_dsListenerParams, 0, sizeof(m_dsListenerParams));
            m_dsListenerParams.dwSize = sizeof(DS3DLISTENER);
            if (m_pDSListener)
                m_pDSListener->GetAllParameters(&m_dsListenerParams);

            return S_OK;
        }

        LOG_WRITEERROR(1u);
        g_pSoundManager = nullptr;
        return hr;
    }

    LOG_WRITEERROR(0);
    LOG_WRITELOG("Sound Error Tpye: 0x%x\r\n", hr);
    g_pSoundManager = nullptr;
    return hr;
}

HRESULT CSoundManager::SetPrimaryBufferFormat(DWORD dwPrimaryChannels, DWORD dwPrimaryFreq, DWORD dwPrimaryBitRate)
{
    IDirectSoundBuffer* pDSBPrimary = nullptr;
    if (!m_pDS)
        return DDERR_NOTINITIALIZED;

    _DSBUFFERDESC dsbd{};
    dsbd.dwSize = sizeof(_DSBUFFERDESC);
    dsbd.dwFlags = DSBCAPS_PRIMARYBUFFER;
    dsbd.dwBufferBytes = 0;
    dsbd.lpwfxFormat = nullptr;

    HRESULT hr = m_pDS->CreateSoundBuffer(&dsbd, &pDSBPrimary, nullptr);
    if (FAILED(hr))
        return hr;

    tWAVEFORMATEX wfx{};
    wfx.wFormatTag = WAVE_FORMAT_PCM;
    wfx.nChannels = static_cast<WORD>(dwPrimaryChannels);
    wfx.nSamplesPerSec = dwPrimaryFreq;
    wfx.wBitsPerSample = static_cast<WORD>(dwPrimaryBitRate);
    wfx.nBlockAlign = static_cast<WORD>(dwPrimaryChannels * (dwPrimaryBitRate >> 3));
    wfx.nAvgBytesPerSec = dwPrimaryFreq * wfx.nBlockAlign;

    HRESULT hra = pDSBPrimary->SetFormat(&wfx);
    SAFE_RELEASE(pDSBPrimary);
    return SUCCEEDED(hra) ? S_OK : hra;
}

HRESULT CSoundManager::Get3DListenerInterface(LPDIRECTSOUND3DLISTENER* ppDSListener)
{
    IDirectSoundBuffer* pDSBPrimary = nullptr;
    if (!ppDSListener)
        return E_INVALIDARG;
    if (!m_pDS)
        return DDERR_NOTINITIALIZED;

    *ppDSListener = nullptr;
    _DSBUFFERDESC dsbdesc{};
    dsbdesc.dwSize = sizeof(_DSBUFFERDESC);
    dsbdesc.dwFlags = DSBCAPS_CTRL3D | DSBCAPS_PRIMARYBUFFER;

    HRESULT hr = m_pDS->CreateSoundBuffer(&dsbdesc, &pDSBPrimary, nullptr);
    if (FAILED(hr))
        return hr;

    HRESULT hra = pDSBPrimary->QueryInterface(IID_IDirectSound3DListener, reinterpret_cast<void**>(ppDSListener));
    SAFE_RELEASE(pDSBPrimary);
    return SUCCEEDED(hra) ? S_OK : hra;
}

HRESULT CSoundManager::Create(CSound** ppSound, LPTSTR strWaveFileName, DWORD dwCreationFlags, GUID guid3DAlgorithm, DWORD dwNumBuffers)
{
    CWaveFile* pWaveFile = nullptr;
    _DSBUFFERDESC dsbd{};
    HRESULT hrRet = S_OK;
    HRESULT hra = S_OK;
    DWORD dwDSBufferSize = 0;

    if (!m_pDS)
        return DDERR_NOTINITIALIZED;
    if (!strWaveFileName || !ppSound || dwNumBuffers < 1)
        return E_INVALIDARG;

    IDirectSoundBuffer** apDSBuffer = new IDirectSoundBuffer*[dwNumBuffers]{};
    pWaveFile = new CWaveFile();

    pWaveFile->Open(strWaveFileName, nullptr, WAVEFILE_READ);
    if (!pWaveFile->GetSize() || !pWaveFile->m_pwfx)
    {
        hrRet = E_FAIL;
        goto cleanup;
    }

    dwDSBufferSize = pWaveFile->GetSize();
    dsbd.dwSize = sizeof(_DSBUFFERDESC);
    dsbd.dwFlags = dwCreationFlags;
    dsbd.dwBufferBytes = dwDSBufferSize;
    dsbd.guid3DAlgorithm = guid3DAlgorithm;
    dsbd.lpwfxFormat = pWaveFile->m_pwfx;

    hra = m_pDS->CreateSoundBuffer(&dsbd, &apDSBuffer[0], nullptr);
    if (hra == DS_NO_VIRTUALIZATION)
        hrRet = DS_NO_VIRTUALIZATION;

    if (SUCCEEDED(hra) || hra == DSERR_BUFFERTOOSMALL)
    {
        for (DWORD i = 1; i < dwNumBuffers; ++i)
        {
            const HRESULT hrb = m_pDS->DuplicateSoundBuffer(apDSBuffer[0], &apDSBuffer[i]);
            if (FAILED(hrb))
            {
                hrRet = hrb;
                goto cleanup;
            }
        }

        *ppSound = new CSound(apDSBuffer, dwDSBufferSize, dwNumBuffers, pWaveFile);
        delete[] apDSBuffer;
        return hrRet;
    }
    hrRet = hra;

cleanup:
    for (DWORD i = 0; i < dwNumBuffers; ++i)
        SAFE_RELEASE(apDSBuffer[i]);
    delete pWaveFile;
    delete[] apDSBuffer;
    return hrRet;
}

HRESULT CSoundManager::CreateFromMemory(CSound** ppSound, BYTE* pbData, ULONG ulDataSize, LPWAVEFORMATEX pwfx, DWORD dwCreationFlags, GUID guid3DAlgorithm, DWORD dwNumBuffers)
{
    return E_NOTIMPL;
}

HRESULT CSoundManager::CreateStreaming(CStreamingSound** ppStreamingSound, LPTSTR strWaveFileName, DWORD dwCreationFlags, GUID guid3DAlgorithm, DWORD dwNotifyCount, DWORD dwNotifySize, HANDLE hNotifyEvent)
{
    return E_NOTIMPL;
}

CSound* CSoundManager::GetSoundData(int nIndex)
{
    if (nIndex <= 0 || nIndex >= MAX_SOUNDLIST)
        return nullptr;
    if (m_nSoundVolume == -10000)
        return nullptr;

    if (!m_stSoundDataList[nIndex].pSoundData)
    {
        if (FAILED(Create(
                &m_stSoundDataList[nIndex].pSoundData,
                m_stSoundDataList[nIndex].szFileName,
                DSBCAPS_CTRLVOLUME,
                GUID_NULL,
                static_cast<DWORD>(m_stSoundDataList[nIndex].nChannel))))
        {
            LOG_WRITELOG("Load Sound Error %d : %s\n", nIndex, m_stSoundDataList[nIndex].szFileName);
            return nullptr;
        }

        const unsigned int nBufferCount = m_stSoundDataList[nIndex].pSoundData->GetBufferCount();
        for (unsigned int j = 0; j < nBufferCount; ++j)
        {
            IDirectSoundBuffer* buff = m_stSoundDataList[nIndex].pSoundData->GetBuffer(j);
            if (buff)
                buff->SetVolume(m_nSoundVolume);
        }
    }

    return m_stSoundDataList[nIndex].pSoundData;
}

void CSoundManager::SetSoundVolumeByIndex(int nIndex, int nVolume)
{
    if (nIndex > 0 && nIndex < MAX_SOUNDLIST && m_nSoundVolume != -10000 && m_stSoundDataList[nIndex].pSoundData)
    {
        const int clamped = tmclient_audio_clamp_volume(nVolume);
        const unsigned int nBufferCount = m_stSoundDataList[nIndex].pSoundData->GetBufferCount();
        for (unsigned int j = 0; j < nBufferCount; ++j)
        {
            if (auto pBuf = m_stSoundDataList[nIndex].pSoundData->GetBuffer(j))
                pBuf->SetVolume(clamped);
        }
    }
}

void CSoundManager::SetSoundVolume(int nVolume)
{
    m_nSoundVolume = tmclient_audio_clamp_volume(nVolume);

    for (int i = 0; i < MAX_SOUNDLIST; ++i)
    {
        if (m_stSoundDataList[i].pSoundData)
        {
            const unsigned int nBufferCount = m_stSoundDataList[i].pSoundData->GetBufferCount();
            for (unsigned int j = 0; j < nBufferCount; ++j)
            {
                if (auto pBuf = m_stSoundDataList[i].pSoundData->GetBuffer(j))
                    pBuf->SetVolume(m_nSoundVolume);
            }
        }
    }
}

HRESULT CSound::RestoreBuffer(LPDIRECTSOUNDBUFFER pDSB, BOOL* pbWasRestored)
{
    if (!pDSB)
        return DDERR_NOTINITIALIZED;

    if (pbWasRestored)
        *pbWasRestored = FALSE;

    DWORD dwStatus = 0;
    HRESULT hr = pDSB->GetStatus(&dwStatus);
    if (FAILED(hr))
        return hr;

    if (!(dwStatus & DSBSTATUS_BUFFERLOST))
        return S_FALSE;

    do
    {
        hr = pDSB->Restore();
        if (hr == DSERR_BUFFERLOST)
            Sleep(10);
        hr = pDSB->Restore();
    } while (hr);

    if (pbWasRestored)
        *pbWasRestored = TRUE;

    return S_OK;
}

CSound::CSound(LPDIRECTSOUNDBUFFER* apDSBuffer, DWORD dwDSBufferSize, DWORD dwNumBuffers, CWaveFile* pWaveFile)
{
    // Fix Mandatory Bug #2: exact element allocation paired with SAFE_DELETE_ARRAY in ~CSound().
    m_apDSBuffer = new IDirectSoundBuffer*[dwNumBuffers]{};
    for (DWORD i = 0; i < dwNumBuffers; ++i)
        m_apDSBuffer[i] = apDSBuffer[i];

    m_dwDSBufferSize = dwDSBufferSize;
    m_dwNumBuffers = dwNumBuffers;
    m_dwCreationFlags = 0;
    m_pWaveFile = pWaveFile;

    if (dwNumBuffers > 0 && m_apDSBuffer[0])
        FillBufferWithSound(m_apDSBuffer[0], FALSE);

    for (DWORD ia = 0; ia < dwNumBuffers; ++ia)
    {
        if (m_apDSBuffer[ia])
            m_apDSBuffer[ia]->SetCurrentPosition(0);
    }
}

CSound::~CSound()
{
    if (m_apDSBuffer)
    {
        for (DWORD i = 0; i < m_dwNumBuffers; ++i)
            SAFE_RELEASE(m_apDSBuffer[i]);
        SAFE_DELETE_ARRAY(m_apDSBuffer);
    }
    SAFE_DELETE(m_pWaveFile);
}

unsigned int CSound::GetBufferCount()
{
    return m_dwNumBuffers;
}

HRESULT CSound::Get3DBufferInterface(DWORD dwIndex, LPDIRECTSOUND3DBUFFER* ppDS3DBuffer)
{
    if (!m_apDSBuffer)
        return DDERR_NOTINITIALIZED;
    if (dwIndex >= m_dwNumBuffers || !m_apDSBuffer[dwIndex])
        return E_INVALIDARG;

    return m_apDSBuffer[dwIndex]->QueryInterface(IID_IDirectSound3DBuffer, reinterpret_cast<void**>(ppDS3DBuffer));
}

HRESULT CSound::FillBufferWithSound(LPDIRECTSOUNDBUFFER pDSB, BOOL bRepeatWavIfBufferLarger)
{
    void* pDSLockedBuffer = nullptr;
    DWORD dwDSLockedBufferSize = 0;
    DWORD dwWavDataRead = 0;

    if (!pDSB || !m_pWaveFile || !m_pWaveFile->m_pwfx)
        return E_INVALIDARG;

    HRESULT hr = RestoreBuffer(pDSB, nullptr);
    if (FAILED(hr))
        return hr;

    hr = pDSB->Lock(0, m_dwDSBufferSize, &pDSLockedBuffer, &dwDSLockedBufferSize, nullptr, nullptr, 0);
    if (FAILED(hr))
        return hr;

    m_pWaveFile->ResetFile();
    hr = m_pWaveFile->Read(static_cast<BYTE*>(pDSLockedBuffer), dwDSLockedBufferSize, &dwWavDataRead);
    if (FAILED(hr))
    {
        pDSB->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
        return hr;
    }

    if (dwWavDataRead == 0 || !bRepeatWavIfBufferLarger)
    {
        if (dwWavDataRead < dwDSLockedBufferSize)
        {
            const int silence = (m_pWaveFile->m_pwfx->wBitsPerSample == 8) ? 128 : 0;
            memset(static_cast<char*>(pDSLockedBuffer) + dwWavDataRead, silence, dwDSLockedBufferSize - dwWavDataRead);
        }
    }
    else if (dwWavDataRead < dwDSLockedBufferSize)
    {
        for (DWORD dwReadSoFar = dwWavDataRead; dwReadSoFar < dwDSLockedBufferSize; dwReadSoFar += dwWavDataRead)
        {
            hr = m_pWaveFile->ResetFile();
            if (FAILED(hr))
            {
                pDSB->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
                return hr;
            }
            hr = m_pWaveFile->Read(
                static_cast<BYTE*>(pDSLockedBuffer) + dwReadSoFar,
                dwDSLockedBufferSize - dwReadSoFar,
                &dwWavDataRead);
            if (FAILED(hr) || dwWavDataRead == 0)
            {
                pDSB->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
                return FAILED(hr) ? hr : E_FAIL;
            }
        }
    }

    pDSB->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
    return S_OK;
}

LPDIRECTSOUNDBUFFER CSound::GetFreeBuffer()
{
    if (!m_apDSBuffer || m_dwNumBuffers == 0)
        return nullptr;

    std::vector<uint32_t> statuses(m_dwNumBuffers, 0u);
    for (DWORD i = 0; i < m_dwNumBuffers; ++i)
    {
        if (m_apDSBuffer[i])
        {
            DWORD dwStatus = 0;
            m_apDSBuffer[i]->GetStatus(&dwStatus);
            statuses[i] = static_cast<uint32_t>(dwStatus);
        }
    }

    const int chosen = tmclient_audio_select_channel_lru(statuses.data(), nullptr, m_dwNumBuffers);
    if (chosen >= 0 && static_cast<DWORD>(chosen) < m_dwNumBuffers)
        return m_apDSBuffer[chosen];

    return m_apDSBuffer[0];
}

LPDIRECTSOUNDBUFFER CSound::GetBuffer(DWORD dwIndex)
{
    if (!m_apDSBuffer)
        return nullptr;
    if (dwIndex < m_dwNumBuffers)
        return m_apDSBuffer[dwIndex];
    return nullptr;
}

HRESULT CSound::Play(DWORD dwPriority, DWORD dwFlags, LONG lVolume, LONG lFrequency, LONG lPan)
{
    if (g_pSoundManager && g_pSoundManager->m_bMute == 1)
        return S_OK;
    if (!m_apDSBuffer)
        return DDERR_NOTINITIALIZED;

    IDirectSoundBuffer* pDSB = GetFreeBuffer();
    if (!pDSB)
        return E_FAIL;

    BOOL bRestored = FALSE;
    HRESULT hr = RestoreBuffer(pDSB, &bRestored);
    if (FAILED(hr))
        return hr;

    if (bRestored)
    {
        hr = FillBufferWithSound(pDSB, FALSE);
        if (FAILED(hr))
            return hr;
        Reset();
    }

    return pDSB->Play(0, dwPriority, dwFlags);
}

HRESULT CSound::Play3D(LPDS3DBUFFER p3DBuffer, DWORD dwPriority, DWORD dwFlags, LONG lFrequency)
{
    return E_NOTIMPL;
}

HRESULT CSound::Stop()
{
    if (!m_apDSBuffer)
        return DDERR_NOTINITIALIZED;

    HRESULT hr = S_OK;
    for (DWORD i = 0; i < m_dwNumBuffers; ++i)
    {
        if (m_apDSBuffer[i])
            hr |= m_apDSBuffer[i]->Stop();
    }
    return hr;
}

HRESULT CSound::Reset()
{
    if (!m_apDSBuffer)
        return DDERR_NOTINITIALIZED;

    HRESULT hr = S_OK;
    for (DWORD i = 0; i < m_dwNumBuffers; ++i)
    {
        if (m_apDSBuffer[i])
            hr |= m_apDSBuffer[i]->SetCurrentPosition(0);
    }
    return hr;
}

BOOL CSound::IsSoundPlaying()
{
    if (!m_apDSBuffer || m_dwNumBuffers == 0)
        return FALSE;

    std::vector<uint32_t> statuses(m_dwNumBuffers, 0u);
    for (DWORD i = 0; i < m_dwNumBuffers; ++i)
    {
        if (m_apDSBuffer[i])
        {
            DWORD dwStatus = 0;
            m_apDSBuffer[i]->GetStatus(&dwStatus);
            statuses[i] = static_cast<uint32_t>(dwStatus);
        }
    }

    return tmclient_audio_is_any_playing(statuses.data(), m_dwNumBuffers) == 1 ? TRUE : FALSE;
}

CStreamingSound::CStreamingSound(LPDIRECTSOUNDBUFFER pDSBuffer, DWORD dwDSBufferSize, CWaveFile* pWaveFile, DWORD dwNotifySize)
    : CSound(&pDSBuffer, dwDSBufferSize, 1, pWaveFile)
{
    m_dwLastPlayPos = 0;
    m_dwPlayProgress = 0;
    m_dwNotifySize = dwNotifySize;
    m_dwNextWriteOffset = 0;
    m_bFillNextNotificationWithSilence = 0;
}

CStreamingSound::~CStreamingSound()
{
}

HRESULT CStreamingSound::HandleWaveStreamNotification(BOOL bLoopedPlay)
{
    if (!m_apDSBuffer || !m_pWaveFile || !m_pWaveFile->m_pwfx)
        return DDERR_NOTINITIALIZED;

    void* pDSLockedBuffer = nullptr;
    void* pDSLockedBuffer2 = nullptr;
    DWORD dwBytesWrittenToBuffer = 0;
    DWORD dwDSLockedBufferSize = 0;
    DWORD dwDSLockedBufferSize2 = 0;
    BOOL bRestored = FALSE;
    HRESULT hr = RestoreBuffer(m_apDSBuffer[0], &bRestored);
    if (FAILED(hr))
        return hr;

    if (bRestored)
        return FillBufferWithSound(m_apDSBuffer[0], FALSE);

    hr = m_apDSBuffer[0]->Lock(
        m_dwNextWriteOffset,
        m_dwNotifySize,
        &pDSLockedBuffer,
        &dwDSLockedBufferSize,
        &pDSLockedBuffer2,
        &dwDSLockedBufferSize2,
        0);
    if (FAILED(hr))
        return hr;

    if (pDSLockedBuffer2)
    {
        m_apDSBuffer[0]->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, pDSLockedBuffer2, dwDSLockedBufferSize2);
        return E_UNEXPECTED;
    }

    if (m_bFillNextNotificationWithSilence)
    {
        memset(pDSLockedBuffer, m_pWaveFile->m_pwfx->wBitsPerSample == 8 ? 128 : 0, dwDSLockedBufferSize);
        dwBytesWrittenToBuffer = dwDSLockedBufferSize;
    }
    else
    {
        hr = m_pWaveFile->Read(static_cast<BYTE*>(pDSLockedBuffer), dwDSLockedBufferSize, &dwBytesWrittenToBuffer);
        if (FAILED(hr))
        {
            m_apDSBuffer[0]->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
            return hr;
        }
    }

    if (dwBytesWrittenToBuffer < dwDSLockedBufferSize)
    {
        if (bLoopedPlay)
        {
            for (DWORD dwReadSoFar = dwBytesWrittenToBuffer; dwReadSoFar < dwDSLockedBufferSize; dwReadSoFar += dwBytesWrittenToBuffer)
            {
                hr = m_pWaveFile->ResetFile();
                if (FAILED(hr))
                {
                    m_apDSBuffer[0]->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
                    return hr;
                }
                hr = m_pWaveFile->Read(
                    static_cast<BYTE*>(pDSLockedBuffer) + dwReadSoFar,
                    dwDSLockedBufferSize - dwReadSoFar,
                    &dwBytesWrittenToBuffer);
                if (FAILED(hr) || dwBytesWrittenToBuffer == 0)
                {
                    m_apDSBuffer[0]->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);
                    return FAILED(hr) ? hr : E_FAIL;
                }
            }
        }
        else
        {
            memset(
                static_cast<char*>(pDSLockedBuffer) + dwBytesWrittenToBuffer,
                m_pWaveFile->m_pwfx->wBitsPerSample == 8 ? 128 : 0,
                dwDSLockedBufferSize - dwBytesWrittenToBuffer);
            m_bFillNextNotificationWithSilence = 1;
        }
    }

    m_apDSBuffer[0]->Unlock(pDSLockedBuffer, dwDSLockedBufferSize, nullptr, 0);

    DWORD dwCurrentPlayPos = 0;
    hr = m_apDSBuffer[0]->GetCurrentPosition(&dwCurrentPlayPos, nullptr);
    if (SUCCEEDED(hr))
    {
        const unsigned int dwPlayDelta = (dwCurrentPlayPos >= m_dwLastPlayPos)
            ? (dwCurrentPlayPos - m_dwLastPlayPos)
            : (dwCurrentPlayPos + m_dwDSBufferSize - m_dwLastPlayPos);

        m_dwPlayProgress += dwPlayDelta;
        m_dwLastPlayPos = dwCurrentPlayPos;

        if (m_bFillNextNotificationWithSilence && m_dwPlayProgress >= m_pWaveFile->GetSize())
            m_apDSBuffer[0]->Stop();

        m_dwNextWriteOffset = (m_dwNextWriteOffset + dwDSLockedBufferSize) % m_dwDSBufferSize;
        return S_OK;
    }

    return hr;
}

HRESULT CStreamingSound::Reset()
{
    if (!m_apDSBuffer || !m_pWaveFile)
        return DDERR_NOTINITIALIZED;

    m_dwLastPlayPos = 0;
    m_dwPlayProgress = 0;
    m_dwNextWriteOffset = 0;
    m_bFillNextNotificationWithSilence = 0;

    BOOL bRestored = FALSE;
    HRESULT hr = RestoreBuffer(m_apDSBuffer[0], &bRestored);
    if (FAILED(hr))
        return hr;

    if (bRestored)
    {
        hr = FillBufferWithSound(m_apDSBuffer[0], FALSE);
        if (FAILED(hr))
            return hr;
    }

    m_pWaveFile->ResetFile();
    return m_apDSBuffer[0]->SetCurrentPosition(0);
}

HRESULT CWaveFile::ReadMMIO()
{
    m_pwfx = nullptr;
    if (mmioDescend(m_hmmio, &m_ckRiff, nullptr, 0))
        return E_FAIL;
    if (m_ckRiff.ckid != FOURCC_RIFF || m_ckRiff.fccType != mmioFOURCC('W', 'A', 'V', 'E'))
        return E_FAIL;

    _MMCKINFO ckIn{};
    ckIn.ckid = mmioFOURCC('f', 'm', 't', ' ');
    if (mmioDescend(m_hmmio, &ckIn, &m_ckRiff, MMIO_FINDCHUNK))
        return E_FAIL;
    if (ckIn.cksize < sizeof(PCMWAVEFORMAT))
        return E_FAIL;

    pcmwaveformat_tag pcmWaveFormat{};
    if (mmioRead(m_hmmio, reinterpret_cast<HPSTR>(&pcmWaveFormat), 16) != 16)
        return E_FAIL;

    if (pcmWaveFormat.wf.wFormatTag == WAVE_FORMAT_PCM)
    {
        m_pwfx = reinterpret_cast<tWAVEFORMATEX*>(new char[sizeof(tWAVEFORMATEX)]());
        memcpy(m_pwfx, &pcmWaveFormat, 16u);
        m_pwfx->cbSize = 0;

        if (!mmioAscend(m_hmmio, &ckIn, 0))
            return S_OK;

        delete[] reinterpret_cast<char*>(m_pwfx);
        m_pwfx = nullptr;
        return E_FAIL;
    }

    unsigned short cbExtraBytes = 0;
    if (mmioRead(m_hmmio, reinterpret_cast<HPSTR>(&cbExtraBytes), 2) != 2)
        return E_FAIL;

    // Allocate sizeof(WAVEFORMATEX) + cbExtraBytes to eliminate heap overflow past &m_pwfx[1].
    m_pwfx = reinterpret_cast<tWAVEFORMATEX*>(new char[sizeof(tWAVEFORMATEX) + cbExtraBytes]());
    memcpy(m_pwfx, &pcmWaveFormat, 16u);
    m_pwfx->cbSize = cbExtraBytes;

    if (mmioRead(m_hmmio, reinterpret_cast<HPSTR>(&m_pwfx[1]), cbExtraBytes) == cbExtraBytes)
    {
        if (!mmioAscend(m_hmmio, &ckIn, 0))
            return S_OK;
    }

    delete[] reinterpret_cast<char*>(m_pwfx);
    m_pwfx = nullptr;
    return E_FAIL;
}

HRESULT CWaveFile::WriteMMIO(WAVEFORMATEX* pwfxDest)
{
    unsigned int dwFactChunk = static_cast<unsigned int>(-1);
    m_ckRiff.fccType = mmioFOURCC('W', 'A', 'V', 'E');
    m_ckRiff.cksize = 0;
    if (mmioCreateChunk(m_hmmio, &m_ckRiff, MMIO_CREATERIFF))
        return E_FAIL;

    m_ck.ckid = mmioFOURCC('f', 'm', 't', ' ');
    m_ck.cksize = 16;
    if (mmioCreateChunk(m_hmmio, &m_ck, 0))
        return E_FAIL;
    if (pwfxDest->wFormatTag == WAVE_FORMAT_PCM)
    {
        if (mmioWrite(m_hmmio, reinterpret_cast<const char*>(pwfxDest), 16) != 16)
            return E_FAIL;
    }
    else
    {
        const LONG totalFmt = static_cast<LONG>(pwfxDest->cbSize) + 18;
        if (mmioWrite(m_hmmio, reinterpret_cast<const char*>(pwfxDest), totalFmt) != totalFmt)
            return E_FAIL;
    }
    if (mmioAscend(m_hmmio, &m_ck, 0))
        return E_FAIL;

    _MMCKINFO ckOut1{};
    ckOut1.ckid = mmioFOURCC('f', 'a', 'c', 't');
    ckOut1.cksize = 0;
    if (mmioCreateChunk(m_hmmio, &ckOut1, 0))
        return E_FAIL;
    if (mmioWrite(m_hmmio, reinterpret_cast<const char*>(&dwFactChunk), 4) != 4)
        return E_FAIL;
    if (mmioAscend(m_hmmio, &ckOut1, 0))
        return E_FAIL;

    return S_OK;
}

CWaveFile::CWaveFile()
{
    m_pwfx = nullptr;
    m_hmmio = nullptr;
    m_ck = {};
    m_ckRiff = {};
    m_dwSize = 0;
    m_mmioinfoOut = {};
    m_dwFlags = 0;
    m_bIsReadingFromMemory = FALSE;
    m_pbData = nullptr;
    m_pbDataCur = nullptr;
    m_ulDataSize = 0;
    m_pResourceBuffer = nullptr;
}

CWaveFile::~CWaveFile()
{
    Close();

    if (!m_bIsReadingFromMemory && m_pwfx)
    {
        delete[] reinterpret_cast<char*>(m_pwfx);
        m_pwfx = nullptr;
    }
    SAFE_DELETE_ARRAY(m_pResourceBuffer);
}

HRESULT CWaveFile::Open(LPTSTR strFileName, WAVEFORMATEX* pwfx, DWORD dwFlags)
{
    m_dwFlags = dwFlags;
    m_bIsReadingFromMemory = FALSE;

    if (dwFlags == WAVEFILE_READ)
    {
        if (!strFileName)
            return E_INVALIDARG;

        if (m_pwfx)
        {
            delete[] reinterpret_cast<char*>(m_pwfx);
            m_pwfx = nullptr;
        }
        SAFE_DELETE_ARRAY(m_pResourceBuffer);

        m_hmmio = mmioOpenA(strFileName, nullptr, MMIO_ALLOCBUF | MMIO_READ);
        if (!m_hmmio)
        {
            HRSRC hResInfo = FindResourceA(nullptr, strFileName, "WAVE");
            if (!hResInfo)
            {
                hResInfo = FindResourceA(nullptr, strFileName, "WAV");
                if (!hResInfo)
                    return E_FAIL;
            }

            HGLOBAL hResData = LoadResource(nullptr, hResInfo);
            if (!hResData)
                return E_FAIL;

            DWORD dwSize = SizeofResource(nullptr, hResInfo);
            if (!dwSize)
                return E_FAIL;

            const auto* pvRes = static_cast<const uint8_t*>(LockResource(hResData));
            if (!pvRes)
                return E_FAIL;

            // Validate untrusted RIFF/WAVE resource buffer in Safe Rust before passing to MMIO.
            TmWavHeaderC scanned{};
            if (tmclient_audio_wav_scan(pvRes, dwSize, &scanned, nullptr, 0) != 1)
                return E_FAIL;

            m_pResourceBuffer = new CHAR[dwSize];
            memcpy(m_pResourceBuffer, pvRes, dwSize);

            _MMIOINFO mmioInfo{};
            mmioInfo.fccIOProc = FOURCC_MEM;
            mmioInfo.cchBuffer = static_cast<LONG>(dwSize);
            mmioInfo.pchBuffer = m_pResourceBuffer;

            m_hmmio = mmioOpenA(nullptr, &mmioInfo, MMIO_ALLOCBUF | MMIO_READ);
            if (!m_hmmio)
                return E_FAIL;
        }

        HRESULT hr = ReadMMIO();
        if (FAILED(hr))
        {
            mmioClose(m_hmmio, 0);
            m_hmmio = nullptr;
            return hr;
        }

        HRESULT hra = ResetFile();
        if (FAILED(hra))
            return hra;

        m_dwSize = m_ck.cksize;
    }

    return S_OK;
}

HRESULT CWaveFile::OpenFromMemory(BYTE* pbData, ULONG ulDataSize, WAVEFORMATEX* pwfx, DWORD dwFlags)
{
    return E_NOTIMPL;
}

HRESULT CWaveFile::Close()
{
    if (m_dwFlags == WAVEFILE_READ)
    {
        if (m_hmmio)
        {
            mmioClose(m_hmmio, 0);
            m_hmmio = nullptr;
        }
        SAFE_DELETE_ARRAY(m_pResourceBuffer);
        return S_OK;
    }

    m_mmioinfoOut.dwFlags |= MMIO_DIRTY;
    if (!m_hmmio)
        return DDERR_NOTINITIALIZED;
    if (mmioSetInfo(m_hmmio, &m_mmioinfoOut, 0))
        return E_FAIL;
    if (mmioAscend(m_hmmio, &m_ck, 0))
        return E_FAIL;
    if (mmioAscend(m_hmmio, &m_ckRiff, 0))
        return E_FAIL;

    mmioSeek(m_hmmio, 0, SEEK_SET);
    if (mmioDescend(m_hmmio, &m_ckRiff, nullptr, 0))
        return E_FAIL;

    m_ck.ckid = mmioFOURCC('f', 'a', 'c', 't');
    if (!mmioDescend(m_hmmio, &m_ck, &m_ckRiff, MMIO_FINDCHUNK))
    {
        unsigned int dwSamples = 0;
        mmioWrite(m_hmmio, reinterpret_cast<const char*>(&dwSamples), 4);
        mmioAscend(m_hmmio, &m_ck, 0);
    }

    if (mmioAscend(m_hmmio, &m_ckRiff, 0))
        return E_FAIL;
    mmioClose(m_hmmio, 0);
    m_hmmio = nullptr;
    return S_OK;
}

HRESULT CWaveFile::Read(BYTE* pBuffer, DWORD dwSizeToRead, DWORD* pdwSizeRead)
{
    if (m_bIsReadingFromMemory)
    {
        if (!m_pbDataCur || !m_pbData || !pBuffer)
            return DDERR_NOTINITIALIZED;
        if (pdwSizeRead)
            *pdwSizeRead = 0;

        const size_t curOff = static_cast<size_t>(m_pbDataCur - m_pbData);
        const size_t rem = (curOff < m_ulDataSize) ? (m_ulDataSize - curOff) : 0u;
        const size_t toCopy = (dwSizeToRead < rem) ? dwSizeToRead : rem;
        if (toCopy > 0)
        {
            memcpy(pBuffer, m_pbDataCur, toCopy);
            m_pbDataCur += toCopy;
        }
        if (pdwSizeRead)
            *pdwSizeRead = static_cast<DWORD>(toCopy);
        return S_OK;
    }

    if (!m_hmmio)
        return DDERR_NOTINITIALIZED;
    if (!pBuffer || !pdwSizeRead)
        return E_INVALIDARG;

    *pdwSizeRead = 0;

    _MMIOINFO mmioinfoIn{};
    if (mmioGetInfo(m_hmmio, &mmioinfoIn, 0))
        return E_FAIL;

    UINT cbDataIn = dwSizeToRead;
    if (cbDataIn > m_ck.cksize)
        cbDataIn = m_ck.cksize;

    m_ck.cksize -= cbDataIn;

    for (DWORD cT = 0; cT < cbDataIn; ++cT)
    {
        if (mmioinfoIn.pchNext == mmioinfoIn.pchEndRead)
        {
            if (mmioAdvance(m_hmmio, &mmioinfoIn, MMIO_READ))
                return E_FAIL;
            if (mmioinfoIn.pchNext == mmioinfoIn.pchEndRead)
                return E_FAIL;
        }
        pBuffer[cT] = static_cast<BYTE>(*mmioinfoIn.pchNext);
        ++mmioinfoIn.pchNext;
    }

    if (mmioSetInfo(m_hmmio, &mmioinfoIn, 0))
        return E_FAIL;

    *pdwSizeRead = cbDataIn;
    return S_OK;
}

HRESULT CWaveFile::Write(UINT nSizeToWrite, BYTE* pbSrcData, UINT* pnSizeWrote)
{
    if (m_bIsReadingFromMemory)
        return E_NOTIMPL;
    if (!m_hmmio)
        return DDERR_NOTINITIALIZED;
    if (!pnSizeWrote || !pbSrcData)
        return E_INVALIDARG;

    *pnSizeWrote = 0;

    for (DWORD cT = 0; cT < nSizeToWrite; ++cT)
    {
        if (m_mmioinfoOut.pchNext == m_mmioinfoOut.pchEndWrite)
        {
            m_mmioinfoOut.dwFlags |= MMIO_DIRTY;
            if (mmioAdvance(m_hmmio, &m_mmioinfoOut, MMIO_WRITE))
                return E_FAIL;
        }
        *m_mmioinfoOut.pchNext++ = static_cast<CHAR>(pbSrcData[cT]);
        ++(*pnSizeWrote);
    }

    return S_OK;
}

DWORD CWaveFile::GetSize()
{
    return m_dwSize;
}

HRESULT CWaveFile::ResetFile()
{
    if (m_bIsReadingFromMemory)
    {
        m_pbDataCur = m_pbData;
        return S_OK;
    }

    if (!m_hmmio)
        return DDERR_NOTINITIALIZED;

    if (m_dwFlags == WAVEFILE_READ)
    {
        if (mmioSeek(m_hmmio, m_ckRiff.dwDataOffset + 4, SEEK_SET) == -1)
            return E_FAIL;

        m_ck.ckid = mmioFOURCC('d', 'a', 't', 'a');
        if (mmioDescend(m_hmmio, &m_ck, &m_ckRiff, MMIO_FINDCHUNK))
            return E_FAIL;
    }
    else
    {
        m_ck.ckid = mmioFOURCC('d', 'a', 't', 'a');
        m_ck.cksize = 0;
        if (mmioCreateChunk(m_hmmio, &m_ck, 0))
            return E_FAIL;
        if (mmioGetInfo(m_hmmio, &m_mmioinfoOut, 0))
            return E_FAIL;
    }

    return S_OK;
}
