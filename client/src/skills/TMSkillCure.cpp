#include "core/pch.h"
#include "skills/TMSkillCure.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectParticle.h"
#include "effects/TMEffectBillBoard.h"
#include "entities/TMShade.h"
#include "core/TMUtil.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillCure::TMSkillCure(TMVector3 vecPosition, int nType)
    : TMEffect()
{
    m_nType = nType;
    m_vecPosition = vecPosition;
    m_dwStartTime = g_pTimerManager->GetServerTime();
    m_dwLifeTime = 3000;

    int32_t particleCount = 16;
    int32_t billCount = 5;
    tmclient_vfx13_resolve_cure_counts(g_pDevice->m_fFPS, &particleCount, &billCount);

    if (!g_bHideEffect)
    {
        auto pParticle = new TMEffectParticle(vecPosition, 0, particleCount, 0.1f, 0, 1, 56, 1.0f, 1, {}, 1000);
        if (pParticle)
            g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);

        const float fSize = 0.3f;
        for (int i = 0; i < billCount; ++i)
        {
            auto pEffect = new TMEffectBillBoard(
                56,
                300 * i + 2000,
                ((float)(i % 2) * fSize) + 0.3f,
                ((float)(i % 2) * fSize) + 0.3f,
                ((float)(i % 2) * fSize) + 0.3f,
                0.0f,
                1,
                80);

            if (pEffect)
            {
                pEffect->m_fParticleH = 0.69f;
                pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pEffect->m_nParticleType = 3;

                const float fScale = ((float)(rand() % 5 - 3) * 0.3f) + vecPosition.z;
                const float iZ = ((float)(rand() % 5 - 3) * 0.1f) + vecPosition.y;

                pEffect->m_vecStartPos = { ((float)(rand() % 5 - 3) * 0.3f) + vecPosition.x, iZ, fScale };
                pEffect->m_vecPosition = pEffect->m_vecStartPos;
                pEffect->SetColor(0xFFFFFFFF);
                g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
            }
        }
    }

    auto pLightMap = new TMShade(4, 7, 1.0f);
    if (pLightMap)
    {
        pLightMap->SetColor(0x55555555);
        pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });
        pLightMap->m_dwLifeTime = 3000;
        g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
    }

    GetSoundAndPlay(4, 0, 0);
}

TMSkillCure::~TMSkillCure()
{
}

int TMSkillCure::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    IsVisible();

    if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
        g_pObjectManager->DeleteObject(this);

    return 1;
}
