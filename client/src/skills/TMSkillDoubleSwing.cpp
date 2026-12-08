#include "core/pch.h"
#include "scene/TMScene.h"
#include "effects/TMEffectBillBoard.h"
#include "skills/TMSkillDoubleSwing.h"
#include "core/TMUtil.h"
#include "entities/TMShade.h"
#include "core/TMGlobal.h"
#include "render/TMMesh.h"
#include "scene/TMObject.h"
#include "skills/TMSkillFire.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMSkillDoubleSwing::TMSkillDoubleSwing(TMVector3 vecStart, TMVector3 vecTarget, int nLevel, TMObject* pOwner)
    : TMEffect()
{
    m_fAngle = 0.0f;
    m_fAngle2 = 0.0f;
    m_fProgress = 0.0f;
    m_dwOldTime = 0;

    m_vecPosition = m_vecStartPos = vecStart;
    m_vecTargetPos = vecTarget;
    m_nLevel = nLevel;
    m_dwStartTime = g_pTimerManager->GetServerTime();
    GetSoundAndPlay(160, 0, 0);

    const float startArr[3]{ vecStart.x, vecStart.y, vecStart.z };
    const float targetArr[3]{ vecTarget.x, vecTarget.y, vecTarget.z };
    TmVfx13DoubleSwingConfig cfg{};
    tmclient_vfx13_init_double_swing(startArr, targetArr, m_nLevel, &cfg);

    m_dwLifeTime = cfg.life_time;
    m_nMeshIndex = cfg.mesh_index;
    m_pOwner = pOwner;

    m_pLightMap = nullptr;
    if (cfg.has_lightmap != 0)
    {
        m_pLightMap = new TMShade(cfg.shade_size, 7, 1.0f);
        if (m_pLightMap != nullptr)
        {
            m_pLightMap->SetColor(cfg.shade_color);
            m_pLightMap->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            g_pCurrentScene->m_pEffectContainer->AddChild(m_pLightMap);
        }
    }

    m_pCenterLight = nullptr;
    m_pCenterLight2 = nullptr;
    m_pCenterFlare = nullptr;
    if (cfg.spawn_center_flares != 0)
    {
        m_pCenterLight = new TMEffectBillBoard(56, 0, 1.0f, 1.0f, 1.0f, 0.0f, 1, 80);
        if (m_pCenterLight)
        {
            m_pCenterLight->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            m_pCenterLight->m_nFade = 0;
            m_pCenterLight->m_vecPosition = m_vecTargetPos;
            m_pCenterLight->m_vecPosition.y -= 0.5f;
            m_pCenterLight->SetColor((m_nLevel == 2) ? 0xFF55EEFFu : 0xFFFF55EEu);
            g_pCurrentScene->m_pEffectContainer->AddChild(m_pCenterLight);
        }

        m_pCenterLight2 = new TMEffectBillBoard(2, 0, 0.5f, 0.5f, 0.5f, 0.0f, 1, 80);
        if (m_pCenterLight2)
        {
            m_pCenterLight2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            m_pCenterLight2->m_nFade = 0;
            m_pCenterLight2->m_vecPosition = m_vecTargetPos;
            m_pCenterLight2->m_vecPosition.y -= 0.5f;
            g_pCurrentScene->m_pEffectContainer->AddChild(m_pCenterLight2);
        }

        m_pCenterFlare = new TMEffectBillBoard(60, 0, 2.5f, 2.0f, 2.5f, 0.0f, 1, 80);
        if (m_pCenterFlare)
        {
            m_pCenterFlare->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            m_pCenterFlare->m_nFade = 0;
            m_pCenterFlare->m_vecPosition = m_vecTargetPos;
            m_pCenterFlare->m_vecPosition.y -= 0.5f;
            m_pCenterFlare->SetColor((m_nLevel == 2) ? 0x33003344u : 0x33440033u);
            g_pCurrentScene->m_pEffectContainer->AddChild(m_pCenterFlare);
        }
    }
}

TMSkillDoubleSwing::~TMSkillDoubleSwing()
{
    if (m_nLevel == 4)
    {
        auto pFire = new TMSkillFire(m_vecTargetPos, 0, nullptr, 0xFFFFFFFF, 0x22331100);
        if (pFire)
            g_pCurrentScene->m_pEffectContainer->AddChild(pFire);
    }

    if (m_pCenterLight)
        g_pObjectManager->DeleteObject(m_pCenterLight);
    if (m_pCenterLight2)
        g_pObjectManager->DeleteObject(m_pCenterLight2);
    if (m_pCenterFlare)
        g_pObjectManager->DeleteObject(m_pCenterFlare);
    if (m_pLightMap)
        g_pObjectManager->DeleteObject(m_pLightMap);
}

int TMSkillDoubleSwing::Render()
{
    if (m_fProgress < 0.050000001f)
        return 1;

    auto pMesh = g_pMeshManager->GetCommonMesh(m_nMeshIndex, 1, 180000);
    if (!pMesh)
        return 0;

    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
    g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

    if (m_nLevel == 0 || m_nLevel == 1 || m_nLevel == 4)
    {
        const float z3[3]{ 0.0f, 0.0f, 0.0f };
        TmVfx13DoubleSwingConfig cfg{};
        tmclient_vfx13_init_double_swing(z3, z3, m_nLevel, &cfg);
        pMesh->m_fScaleH = cfg.mesh_scale_h;
        pMesh->m_fScaleV = cfg.mesh_scale_v;
    }

    if (m_nLevel != 3)
        pMesh->Render(m_vecPosition.x, m_vecPosition.y, m_vecPosition.z, m_fAngle, m_fAngle2, D3DXToRadian(90), 0, 0);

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

int TMSkillDoubleSwing::IsVisible()
{
    auto pMesh = g_pMeshManager->GetCommonMesh(m_nMeshIndex, 1, 180000);
    if (pMesh)
        m_fRadius = pMesh->m_fRadius;
    else
        m_fRadius = 1.0f;

    return TMEffect::IsVisible();
}

int TMSkillDoubleSwing::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();

    auto pMesh = g_pMeshManager->GetCommonMesh(m_nMeshIndex, 1, 180000);
    if (!pMesh || !pMesh->m_pVB)
        return 0;
    if (!IsVisible())
        return 0;

    const float z3[3]{ 0.0f, 0.0f, 0.0f };
    TmVfx13DoubleSwingConfig cfg{};
    tmclient_vfx13_init_double_swing(z3, z3, m_nLevel, &cfg);

    D3DVERTEXBUFFER_DESC vDesc{};
    pMesh->m_pVB->GetDesc(&vDesc);
    RDLVERTEX* pVertex = nullptr;
    if (SUCCEEDED(pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0)) && pVertex != nullptr)
    {
        const int nCount = static_cast<int>(vDesc.Size / sizeof(RDLVERTEX));
        for (int i = 0; i < nCount; ++i)
            pVertex[i].diffuse = cfg.vertex_color;
        pMesh->m_pVB->Unlock();
    }
    pMesh->m_nTextureIndex[0] = 91;
    IsVisible();

    TmVfx13DoubleSwingInput dsIn{};
    dsIn.server_time = dwServerTime;
    dsIn.start_time = m_dwStartTime;
    dsIn.life_time = m_dwLifeTime;
    dsIn.old_time = m_dwOldTime;
    dsIn.level = m_nLevel;
    dsIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
    dsIn.start_pos[0] = m_vecStartPos.x;
    dsIn.start_pos[1] = m_vecStartPos.y;
    dsIn.start_pos[2] = m_vecStartPos.z;
    dsIn.target_pos[0] = m_vecTargetPos.x;
    dsIn.target_pos[1] = m_vecTargetPos.y;
    dsIn.target_pos[2] = m_vecTargetPos.z;
    if (m_pOwner != nullptr)
    {
        dsIn.owner_xhy[0] = m_pOwner->m_vecPosition.x;
        dsIn.owner_xhy[1] = m_pOwner->m_fHeight;
        dsIn.owner_xhy[2] = m_pOwner->m_vecPosition.y;
    }

    TmVfx13DoubleSwingOutput dsOut{};
    tmclient_vfx13_step_double_swing(&dsIn, &dsOut);

    m_fProgress = dsOut.progress;
    if (dsOut.detach_owner != 0)
        m_pOwner = nullptr;
    m_vecTargetPos = TMVector3{ dsOut.target_pos[0], dsOut.target_pos[1], dsOut.target_pos[2] };
    m_fAngle = dsOut.angle;
    if (m_nLevel == 2)
        m_fAngle2 = dsOut.angle2;

    if (dsOut.expired != 0)
    {
        g_pObjectManager->DeleteObject(this);
        return 1;
    }

    m_vecPosition = TMVector3{ dsOut.pos[0], dsOut.pos[1], dsOut.pos[2] };

    if (m_nLevel == 2 || m_nLevel == 3)
    {
        if (m_pCenterLight)
            m_pCenterLight->m_vecPosition = m_vecPosition;
        if (m_pCenterLight2)
            m_pCenterLight2->m_vecPosition = m_vecPosition;
        if (m_pCenterFlare)
            m_pCenterFlare->m_vecPosition = m_vecPosition;
    }

    if (m_pLightMap)
        m_pLightMap->SetPosition({ m_vecPosition.x, m_vecPosition.z });

    if (dsOut.spawn_trail != 0)
    {
        const int nRand = rand() % 5;
        auto pBill = new TMEffectBillBoard(
            0,
            1000,
            (static_cast<float>(nRand) * 0.2f) + 0.3f,
            (static_cast<float>(nRand) * 0.2f) + 0.3f,
            (static_cast<float>(nRand) * 0.2f) + 0.3f,
            0.001f,
            1,
            80);
        if (pBill)
        {
            pBill->m_vecPosition = { m_vecPosition.x, m_vecPosition.y - 0.5f, m_vecPosition.z };
            pBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pBill->m_bStickGround = 1;
            if (m_nLevel == 0)
                pBill->SetColor(0xFFAAFFEE);
            else if (m_nLevel == 1)
                pBill->SetColor(0xFFFF9999);
            g_pCurrentScene->m_pEffectContainer->AddChild(pBill);
        }
        m_dwOldTime = dwServerTime;
    }

    return 1;
}
