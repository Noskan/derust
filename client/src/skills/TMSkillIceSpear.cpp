#include "core/pch.h"
#include "skills/TMSkillIceSpear.h"
#include "entities/TMShade.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "scene/TMFieldScene.h"
#include "skills/TMSkillFreezeBlade.h"
#include "render/TMMesh.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillIceSpear::TMSkillIceSpear(TMVector3 vecStart, TMVector3 vecTarget, int nLevel, TMObject* pOwner) :
	TMEffect()
{
    m_fAngle = 0.0f;
    m_fProgress = 0.0f;
    m_vecPosition = m_vecStartPos = vecStart;
    m_vecTargetPos = vecTarget;
    m_nLevel = nLevel;
    m_dwStartTime = g_pTimerManager->GetServerTime();

    GetSoundAndPlay(154, 0, 0);

    const float startArr[3]{ vecStart.x, vecStart.y, vecStart.z };
    const float targetArr[3]{ vecTarget.x, vecTarget.y, vecTarget.z };
    m_dwLifeTime = tmclient_vfx13_calc_distance_lifetime(startArr, targetArr, 100u, 5000u);

    m_pLightMap = new TMShade(4, 7, 1.0f);
    if (m_pLightMap)
    {
        m_pLightMap->SetColor(0x33333344);
        m_pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
    }

    m_pOwner = pOwner;
    GetSoundAndPlay(160, 0, 0);
}

TMSkillIceSpear::~TMSkillIceSpear()
{
    SAFE_DELETE(m_pLightMap);

    if (!g_bHideEffect)
    {
        auto pBlade = new TMSkillFreezeBlade({ m_vecPosition.x, m_vecPosition.y - 1.0f, m_vecPosition.z }, 1, 0, 0);
        if (pBlade)
            g_pCurrentScene->m_pEffectContainer->AddChild(pBlade);
    }
}

int TMSkillIceSpear::Render()
{
    if (m_fProgress < 0.05f)
        return 1;

    auto pMesh = g_pMeshManager->GetCommonMesh(708, 1, 180000);
    if (!pMesh)
        return 1;

    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
    g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

    pMesh->Render(m_vecPosition.x, m_vecPosition.y, m_vecPosition.z, m_fAngle, 0, D3DXToRadian(90), 0, 0);

    if (m_pLightMap)
        m_pLightMap->RenderUnder();

    g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
    return 1;
}

int TMSkillIceSpear::IsVisible()
{
    auto pMesh = g_pMeshManager->GetCommonMesh(708, 1, 180000);
    if (pMesh)
        m_fRadius = pMesh->m_fRadius;
    else
        m_fRadius = 1.0f;

    return TMEffect::IsVisible();
}

int TMSkillIceSpear::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();

    auto pMesh = g_pMeshManager->GetCommonMesh(708, 1, 180000);
    if (!IsVisible())
        return 0;

    if (pMesh && pMesh->m_pVB)
    {
        D3DVERTEXBUFFER_DESC vDesc{};
        pMesh->m_pVB->GetDesc(&vDesc);

        RDLVERTEX* pVertex = nullptr;
        if (SUCCEEDED(pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0)) && pVertex != nullptr)
        {
            const int nCount = static_cast<int>(vDesc.Size / sizeof(RDLVERTEX));
            for (int i = 0; i < nCount; ++i)
                pVertex[i].diffuse = 0xFFFFFFFFu;
            pMesh->m_pVB->Unlock();
        }
        pMesh->m_nTextureIndex[0] = 19;
    }

    TmVfx13IceSpearInput isIn{};
    isIn.server_time = dwServerTime;
    isIn.start_time = m_dwStartTime;
    isIn.life_time = m_dwLifeTime;
    isIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
    isIn.start_pos[0] = m_vecStartPos.x;
    isIn.start_pos[1] = m_vecStartPos.y;
    isIn.start_pos[2] = m_vecStartPos.z;
    isIn.target_pos[0] = m_vecTargetPos.x;
    isIn.target_pos[1] = m_vecTargetPos.y;
    isIn.target_pos[2] = m_vecTargetPos.z;
    if (m_pOwner != nullptr)
    {
        isIn.owner_xhy[0] = m_pOwner->m_vecPosition.x;
        isIn.owner_xhy[1] = m_pOwner->m_fHeight;
        isIn.owner_xhy[2] = m_pOwner->m_vecPosition.y;
    }

    TmVfx13IceSpearOutput isOut{};
    tmclient_vfx13_step_ice_spear(&isIn, &isOut);

    m_fProgress = isOut.progress;
    if (isOut.detach_owner != 0)
        m_pOwner = nullptr;
    m_vecTargetPos = TMVector3{ isOut.target_pos[0], isOut.target_pos[1], isOut.target_pos[2] };
    m_fAngle = isOut.angle;

    if (isOut.expired == 0)
    {
        m_vecPosition = TMVector3{ isOut.pos[0], isOut.pos[1], isOut.pos[2] };
        if (m_pLightMap)
            m_pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });
    }
    else
        g_pObjectManager->DeleteObject(this);

    return 1;
}
