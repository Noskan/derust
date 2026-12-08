#include "core/pch.h"
#include "entities/TMHuman.h"
#include "scene/TMObject.h"
#include "effects/TMEffectStart.h"
#include "core/TMGlobal.h"
#include "effects/TMEffectBillBoard2.h"
#include "render/TMMesh.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectStart::TMEffectStart(TMVector3 vecPosition, int nType, TMHuman* pOwner) :
	TMEffect()
{
    m_dwLifeTime = 3000;
    m_fAngle = 0.0f;
    m_fProgress = 0.0f;
    m_vecPosition = vecPosition;
    m_nType = nType;

    if (m_nType == 4)
        m_dwLifeTime = 0;

    m_dwStartTime = g_pTimerManager->GetServerTime();
    m_pOwner = pOwner;

    if (!m_nType)
    {
        auto pBill2 = new TMEffectBillBoard2(1, 2000, 0.5f, 0.5f, 0.5f, 0.0020000001f, 0);
        if (pBill2)
        {
            pBill2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pBill2->m_vecPosition = vecPosition;
            pBill2->m_vecPosition.y += 0.05f;
            g_pCurrentScene->m_pEffectContainer->AddChild(pBill2);
        }
    }
}

TMEffectStart::~TMEffectStart()
{
}

int TMEffectStart::Render()
{
    if (g_bHideEffect == 1)
        return 1;
    if (m_fProgress < 0.05f)
        return 1;

    if (m_bVisible == 1)
    {
        auto pMesh = g_pMeshManager->GetCommonMesh(703, 1, 180000);
        if (pMesh)
        {
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);
            g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_CULLMODE, 1);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);

            TmVfx13StartInput stIn{};
            stIn.n_type = m_nType;
            TmVfx13StartOutput stOut{};
            tmclient_vfx13_step_start(&stIn, &stOut);

            pMesh->m_nTextureIndex[0] = stOut.tex_index;
            pMesh->m_fScaleV = 1.0f;
            pMesh->Render(
                m_vecPosition.x,
                m_vecPosition.y,
                m_vecPosition.z,
                (stOut.use_angle != 0) ? m_fAngle : 0.0f,
                0,
                D3DXToRadian(90),
                0,
                0);

            g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
            g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
        }
    }
    return 1;
}

int TMEffectStart::IsVisible()
{
    auto pMesh = g_pMeshManager->GetCommonMesh(703, 1, 180000);
    if (pMesh)
        m_fRadius = pMesh->m_fRadius;
    else
        m_fRadius = 1.0f;

    return TMEffect::IsVisible();
}

int TMEffectStart::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    IsVisible();

    TmVfx13StartInput stIn{};
    stIn.server_time = dwServerTime;
    stIn.start_time = m_dwStartTime;
    stIn.life_time = m_dwLifeTime;
    stIn.n_type = m_nType;
    stIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
    stIn.owner_mounted = (m_pOwner != nullptr && m_pOwner->m_dwObjType == 3 &&
        static_cast<TMHuman*>(m_pOwner)->m_cMount == 1) ? 1 : 0;
    stIn.cur_pos[0] = m_vecPosition.x;
    stIn.cur_pos[1] = m_vecPosition.y;
    stIn.cur_pos[2] = m_vecPosition.z;
    if (m_pOwner != nullptr)
    {
        stIn.owner_pos[0] = m_pOwner->m_vecPosition.x;
        stIn.owner_pos[1] = m_pOwner->m_fHeight;
        stIn.owner_pos[2] = m_pOwner->m_vecPosition.y;
    }

    TmVfx13StartOutput stOut{};
    tmclient_vfx13_step_start(&stIn, &stOut);
    m_fProgress = stOut.progress;

    if (stOut.update_vb != 0)
    {
        auto pMesh = g_pMeshManager->GetCommonMesh(703, 1, 18000);
        if (pMesh != nullptr && pMesh->m_pVB != nullptr)
        {
            D3DVERTEXBUFFER_DESC vDesc{};
            pMesh->m_pVB->GetDesc(&vDesc);
            RDLVERTEX* pVertex = nullptr;
            if (SUCCEEDED(pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0)) && pVertex != nullptr)
            {
                const int nCount = static_cast<int>(vDesc.Size / sizeof(RDLVERTEX));
                for (int i = 0; i < nCount; ++i)
                    pVertex[i].diffuse = stOut.diffuse;
                pMesh->m_pVB->Unlock();
            }
            pMesh->m_fScaleH = stOut.scale_h;
            pMesh->m_fScaleV = stOut.scale_v;
        }

        m_fAngle = stOut.angle;
        m_vecPosition = TMVector3{ stOut.pos[0], stOut.pos[1], stOut.pos[2] };
        return 1;
    }

    if (stOut.expired != 0)
        g_pApp->m_pObjectManager->DeleteObject(this);

    return 1;
}
