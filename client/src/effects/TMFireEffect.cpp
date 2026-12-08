#include "core/pch.h"
#include "scene/TMObject.h"
#include "effects/TMFireEffect.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMFireEffect::TMFireEffect(TMVector3 vecStart, TMObject* pTarget, int nTextureIndex) : TreeNode(0)
{
    m_pOwner = nullptr;
    m_nEntity = 0;
    m_fLen = 0.0f;
    m_vecStartPos = vecStart;
    m_vecTargetPos = vecStart;
    m_vecDistance = TMVector3(0.0f, 0.0f, 1.0f);
    m_dwCreateTime = g_pTimerManager->GetServerTime();
    m_dwLifeTime = 1;
    m_nTextureIndex = nTextureIndex;
    if (pTarget)
    {
        m_vecTargetPos = { pTarget->m_vecPosition.x, pTarget->m_fHeight + 1.0f, pTarget->m_vecPosition.y };
        const float startArr[3]{ m_vecStartPos.x, m_vecStartPos.y, m_vecStartPos.z };
        const float targetArr[3]{ m_vecTargetPos.x, m_vecTargetPos.y, m_vecTargetPos.z };
        TmVfx13FireEffectConfig cfg{};
        tmclient_vfx13_init_fire_effect(startArr, targetArr, &cfg);

        m_vecDistance = TMVector3(cfg.dir[0], cfg.dir[1], cfg.dir[2]);
        m_fLen = cfg.length;
        m_dwLifeTime = cfg.life_time;

        GetSoundAndPlayIfNot(77, 0, 0);
    }
}

TMFireEffect::~TMFireEffect()
{
}

int TMFireEffect::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    TmVfx13FireEffectInput fireIn{};
    fireIn.server_time = dwServerTime;
    fireIn.create_time = m_dwCreateTime;
    fireIn.life_time = m_dwLifeTime;
    fireIn.cur_entity = m_nEntity;

    TmVfx13FireEffectOutput fireOut{};
    tmclient_vfx13_step_fire_effect(&fireIn, &fireOut);

    if (fireOut.expired != 0)
    {
        g_pObjectManager->DeleteObject(this);
        return 1;
    }

    if (!g_bHideEffect && fireOut.spawn_billboard != 0)
    {
        m_nEntity = fireOut.next_entity;
        auto pEffect = new TMEffectBillBoard(
            m_nTextureIndex + fireOut.tex_offset,
            1000,
            0.5f,
            0.5f,
            0.5f,
            fireOut.scale_vel,
            1,
            80);

        if (pEffect)
        {
            pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pEffect->m_vecStartPos = m_vecStartPos;
            pEffect->m_vecPosition = pEffect->m_vecStartPos;
            pEffect->m_nParticleType = 17;
            pEffect->m_vecDir = m_vecDistance;
            g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
        }
    }

    return 1;
}
