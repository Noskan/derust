#include "core/pch.h"
#include "skills/TMSkillExplosion2.h"
#include "core/TMGlobal.h"
#include "entities/TMShade.h"
#include "core/TMUtil.h"
#include "scene/TMFieldScene.h"
#include "render/TMCamera.h"
#include "common/Basedef.h"
#include "skills/TMSkillFire.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

float TMSkillExplosion2::m_fDirX[8] = { 1.0f,  1.0f,  0.0f, -1.0f, -1.0f, -1.0f,  0.0f,  1.0f };
float TMSkillExplosion2::m_fDirY[11] = { 0.0f,  1.0f,  1.0f,  1.0f,  0.0f, -1.0f, -1.0f, -1.0f,  0.0f,  0.0f,  0.0f };

TMSkillExplosion2::TMSkillExplosion2(TMVector3 vecPosition, int nType, float fRange, unsigned int dwTerm, unsigned int dwColor) :
    TMEffect()
{
    m_nType = nType;
    m_vecPosition = vecPosition;
    m_dwStartTime = g_pTimerManager->GetServerTime();
    m_dwLastTime = 0;
    m_fRange = fRange;
    m_dwLifeTime = 800;
    m_dwTerm = dwTerm;
    m_dwColor = dwColor;

    auto pLightMap = new TMShade(4, 7, 1.0f);
    if (pLightMap)
    {
        pLightMap->SetColor(m_nType ? 0x00001122u : 0x77775511u);
        pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });
        pLightMap->m_dwLifeTime = m_dwLifeTime + 1000;
        g_pCurrentScene->m_pEffectContainer->AddChild(pLightMap);
    }

    GetSoundAndPlay(155, 0, 0);
}

TMSkillExplosion2::~TMSkillExplosion2()
{
}

int TMSkillExplosion2::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    if (!IsVisible())
        return 0;

    if (!g_pCurrentScene)
        return 0;
    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);

    TmVfx13Explosion2RingInput ringIn{};
    ringIn.server_time = dwServerTime;
    ringIn.start_time = m_dwStartTime;
    ringIn.life_time = m_dwLifeTime;
    ringIn.last_time = m_dwLastTime;
    ringIn.term = m_dwTerm;
    ringIn.range = m_fRange;
    ringIn.center_xz[0] = m_vecPosition.x;
    ringIn.center_xz[1] = m_vecPosition.z;

    TmVfx13Explosion2Output ringOut{};
    tmclient_vfx13_step_explosion2_ring(&ringIn, &ringOut);

    if (ringOut.expired != 0)
    {
        g_pObjectManager->DeleteObject(this);
        return 1;
    }

    if (ringOut.emit_ring != 0)
    {
        TmVfx13Explosion2FireSpec fireSpec{};
        tmclient_vfx13_resolve_explosion2_fire_spec(m_nType, m_dwColor, &fireSpec);

        for (int i = 0; i < 8; ++i)
        {
            TMVector3 vec{ ringOut.ring_xz[i][0], 0.0f, ringOut.ring_xz[i][1] };
            vec.y = static_cast<float>(pScene->GroundGetMask(TMVector2{ vec.x, vec.z })) * 0.1f;

            bool bVisible = false;
            auto pCamera = g_pObjectManager->m_pCamera;
            if (pCamera != nullptr)
            {
                if (!pCamera->m_nMethod)
                {
                    if (m_vecPosition.x > pCamera->m_fX1 && pCamera->m_fX2 > m_vecPosition.x &&
                        m_vecPosition.z > pCamera->m_fY1 && pCamera->m_fY2 > m_vecPosition.z)
                        bVisible = BASE_IsInView(vec, 1.0f);
                }
                else
                {
                    if (18.0f > (fabsf(pCamera->m_fCX - m_vecPosition.x) + fabsf(pCamera->m_fCY - m_vecPosition.z)))
                        bVisible = BASE_IsInView(vec, 1.0f);
                }
            }

            if (bVisible && fireSpec.valid != 0)
            {
                auto pFire = new TMSkillFire(vec, fireSpec.fire_type, nullptr, fireSpec.color1, fireSpec.color2);
                if (pFire != nullptr)
                    g_pCurrentScene->m_pEffectContainer->AddChild(pFire);
            }
        }
        m_dwLastTime = dwServerTime;
    }

    return 1;
}
