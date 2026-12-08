#include "core/pch.h"
#include "skills/TMSkillHeavenDust.h"
#include "effects/TMEffectBillBoard.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillHeavensDust::TMSkillHeavensDust(TMVector3 vecPosition, int nType)
{
    m_nType = nType;
    m_vecPosition = vecPosition;
    m_dwStartTime = g_pTimerManager->GetServerTime();
    m_dwLifeTime = 1000;

    const int nCount = tmclient_vfx13_resolve_fps_particle_count(g_pDevice->m_fFPS, 10, 8, 5, 2);

    for (int i = 0; i < nCount; ++i)
    {
        const int nRand = rand() % 5;
        const float s = (static_cast<float>(nRand) * 0.5f) + 0.80000001f;

        auto pBill = new TMEffectBillBoard(0, 400 * i + 1500, s, s, s, 0.001f, 1, 80);
        if (pBill != nullptr)
        {
            pBill->m_vecPosition = { ((float)(rand() % 10 - 5) * 0.2f) + m_vecPosition.x, m_vecPosition.y, ((float)(rand() % 10 - 5) * 0.2f) + m_vecPosition.z };
            pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pBill->m_bStickGround = 1;
            pBill->SetColor(0xFFAAEEFF);
            g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
        }
    }

    if (g_pSoundManager != nullptr)
    {
        auto pSoundData = g_pSoundManager->GetSoundData(153);
        if (pSoundData)
            pSoundData->Play(0, 0);
    }
}

TMSkillHeavensDust::~TMSkillHeavensDust()
{
}

int TMSkillHeavensDust::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    IsVisible();

    if (tmclient_vfx13_is_lifetime_expired(dwServerTime, m_dwStartTime, m_dwLifeTime) != 0)
        g_pObjectManager->DeleteObject(this);

    return 1;
}
