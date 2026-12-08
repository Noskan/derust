#include "core/pch.h"
#include "entities/TMDust.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "effects/TMEffectDust.h"
#include "effects/TMEffectParticle.h"
#include "render/TMCamera.h"
#include "core/TMGlobal.h"

TMDust::TMDust(float fScale, int nType)
    : TMObject()
{
    m_dwLastTime = 0;
    m_nType = nType;
    m_fScaleH = fScale;
    m_fScaleV = fScale;
}

TMDust::~TMDust()
{
}

int TMDust::Render()
{
    return 1;
}

int TMDust::FrameMove(unsigned int dwServerTime)
{
    IsVisible();

    const unsigned int dwTerm = tmclient_entities_compute_dust_burst_offset(m_nType, 0, 0, nullptr, nullptr);
    if (g_pTimerManager)
        dwServerTime = g_pTimerManager->GetServerTime();

    if ((dwServerTime - m_dwLastTime) > dwTerm)
    {
        int nRand = rand() % 5;

        if ((nRand % 2) == 1)
        {
            if (m_nType < 2)
            {
                if (g_pSoundManager != nullptr)
                {
                    auto pSoundData = g_pSoundManager->GetSoundData(2);

                    if (pSoundData != nullptr && !pSoundData->IsSoundPlaying())
                        pSoundData->Play(0, 0);
                }

                for (int i = 0; i < nRand; ++i)
                {
                    float fDx = 0.0f;
                    float fDy = 0.0f;
                    tmclient_entities_compute_dust_burst_offset(m_nType, i, nRand, &fDx, &fDy);
                    TMVector3 vec{ m_vecPosition.x + fDx, m_fHeight, m_vecPosition.y + fDy };

                    auto pDust = new TMEffectDust(vec, m_fScaleV, m_nType);

                    if (pDust != nullptr && g_pCurrentScene && g_pCurrentScene->m_pEffectContainer)
                        g_pCurrentScene->m_pEffectContainer->AddChild(pDust);
                }
            }
            else if (m_nType == 2)
            {
                auto pParticle = new TMEffectParticle(
                    TMVector3{ m_vecPosition.x, m_fHeight, m_vecPosition.y },
                    0,
                    6,
                    0.00050000002f,
                    0xAAAAAAAA,
                    0,
                    120,
                    1.0f,
                    1,
                    TMVector3{},
                    1000);

                if (pParticle != nullptr && g_pCurrentScene && g_pCurrentScene->m_pEffectContainer)
                    g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);

                TMCamera* pCamera = g_pObjectManager ? g_pObjectManager->m_pCamera : nullptr;

                if (!pCamera || !pCamera->m_pFocusedObject)
                {
                    m_dwLastTime = dwServerTime;
                    return 1;
                }

                float fDis = pCamera->m_pFocusedObject->m_vecPosition.DistanceFrom(m_vecPosition);

                if (fDis < 4.0f && g_pSoundManager != nullptr)
                {
                    auto pSoundData = g_pSoundManager->GetSoundData(7);

                    if (pSoundData)
                        pSoundData->Play(0, 0);
                }
            }
        }
        m_dwLastTime = dwServerTime;
    }
    return 1;
}
