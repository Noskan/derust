#include "core/pch.h"
#include "scene/TMObject.h"
#include "effects/TMEffectCharge.h"
#include "core/TMGlobal.h"
#include "render/TMMesh.h"
#include "entities/TMHuman.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectCharge::TMEffectCharge(TMObject* pParent, int nType, unsigned int dwColor) :
	TMEffect()
{
    m_dwLifeTime = 1000;
    m_fProgress = 0.0f;
    m_fAngle = 0.0f;
    m_pOwner = pParent;

    if (m_pOwner)
        m_vecPosition = { m_pOwner->m_vecPosition.x, m_pOwner->m_fHeight, m_pOwner->m_vecPosition.y };
    else
        m_vecPosition = TMVector3(0.0f, 0.0f, 0.0f);

    m_nType = nType;
    m_dwStartTime = g_pTimerManager->GetServerTime();
    if (m_nType == 2)
        m_dwStartTime += 300u * static_cast<unsigned int>(rand());

    m_dwRand = static_cast<unsigned int>(rand());
    SetColor(dwColor);
}

TMEffectCharge::~TMEffectCharge()
{
}

int TMEffectCharge::Render()
{
    if (g_bHideEffect == 1)
        return 1;
    if (m_fProgress < 0.05f)
        return 1;
    if (m_bVisible == 1)
    {
        auto pMesh1 = g_pMeshManager->GetCommonMesh(704, 1, 180000);
        auto pMesh2 = g_pMeshManager->GetCommonMesh(705, 1, 180000);

        g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);

        TmVfx13ChargeInput chgIn{};
        chgIn.n_type = m_nType;
        chgIn.owner_is_human = (m_pOwner && m_pOwner->m_dwObjType == 3) ? 1 : 0;
        TmVfx13ChargeOutput chgOut{};
        tmclient_vfx13_step_charge(&chgIn, &chgOut);

        if (pMesh1)
        {
            pMesh1->m_fScaleH = chgOut.scale_h;
            pMesh1->m_nTextureIndex[0] = chgOut.tex_index;
            pMesh1->Render(m_vecPosition.x, m_vecPosition.y, m_vecPosition.z, -m_fAngle, 0, D3DXToRadian(90), 0, 0);
        }
        if (pMesh2)
        {
            pMesh2->m_fScaleH = chgOut.scale_h;
            pMesh2->m_nTextureIndex[0] = chgOut.tex_index;
            pMesh2->Render(m_vecPosition.x, m_vecPosition.y, m_vecPosition.z, -m_fAngle, 0, D3DXToRadian(90), 0, 0);
        }

        g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
    }

    return 1;
}

int TMEffectCharge::IsVisible()
{
    auto pMesh = g_pMeshManager->GetCommonMesh(704, 1, 180000);
    if (pMesh)
        m_fRadius = pMesh->m_fRadius;
    else
        m_fRadius = 1.0f;

    return TMEffect::IsVisible();
}

void TMEffectCharge::SetColor(unsigned int dwColor)
{
    m_dwA = (dwColor & 0xFF000000u) >> 24;
    m_dwR = (0xFF0000u & dwColor) >> 16;
    m_dwG = (dwColor & 0xFF00u) >> 8;
    m_dwB = static_cast<unsigned char>(dwColor);
}

int TMEffectCharge::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    IsVisible();

    TmVfx13ChargeInput chgIn{};
    chgIn.server_time = dwServerTime;
    chgIn.start_time = m_dwStartTime;
    chgIn.life_time = m_dwLifeTime;
    chgIn.rand_seed = m_dwRand;
    chgIn.n_type = m_nType;
    chgIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
    chgIn.cur_pos[0] = m_vecPosition.x;
    chgIn.cur_pos[1] = m_vecPosition.y;
    chgIn.cur_pos[2] = m_vecPosition.z;
    if (m_pOwner != nullptr)
    {
        chgIn.owner_is_human = (m_pOwner->m_dwObjType == 3) ? 1 : 0;
        if (chgIn.owner_is_human != 0 && static_cast<TMHuman*>(m_pOwner)->m_cMount == 1)
        {
            const auto* pHuman = static_cast<TMHuman*>(m_pOwner);
            chgIn.owner_mounted = 1;
            chgIn.owner_pos[0] = pHuman->m_vecSkinPos.x;
            chgIn.owner_pos[1] = pHuman->m_vecSkinPos.y;
            chgIn.owner_pos[2] = pHuman->m_vecSkinPos.z;
        }
        else
        {
            chgIn.owner_pos[0] = m_pOwner->m_vecPosition.x;
            chgIn.owner_pos[1] = m_pOwner->m_fHeight;
            chgIn.owner_pos[2] = m_pOwner->m_vecPosition.y;
        }
    }
    chgIn.rgba[0] = m_dwA;
    chgIn.rgba[1] = m_dwR;
    chgIn.rgba[2] = m_dwG;
    chgIn.rgba[3] = m_dwB;

    TmVfx13ChargeOutput chgOut{};
    tmclient_vfx13_step_charge(&chgIn, &chgOut);

    m_dwStartTime = chgOut.start_time;
    m_fProgress = chgOut.progress;

    if (chgOut.update_vb != 0)
    {
        m_vecPosition = TMVector3{ chgOut.pos[0], chgOut.pos[1], chgOut.pos[2] };
        m_fAngle = chgOut.angle;

        auto fillMeshDiffuse = [](TMMesh* pMesh, uint32_t diffuse) -> bool {
            if (pMesh == nullptr || pMesh->m_pVB == nullptr)
                return false;
            D3DVERTEXBUFFER_DESC vDesc{};
            pMesh->m_pVB->GetDesc(&vDesc);
            RDLVERTEX* pVertex = nullptr;
            if (SUCCEEDED(pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0)) && pVertex != nullptr)
            {
                const int nCount = static_cast<int>(vDesc.Size / sizeof(RDLVERTEX));
                for (int i = 0; i < nCount; ++i)
                    pVertex[i].diffuse = diffuse;
                pMesh->m_pVB->Unlock();
            }
            return true;
        };

        auto pMesh704 = g_pMeshManager->GetCommonMesh(704, 1, 180000);
        if (!fillMeshDiffuse(pMesh704, chgOut.diffuse))
            return 0;

        auto pMesh705 = g_pMeshManager->GetCommonMesh(705, 1, 180000);
        if (!fillMeshDiffuse(pMesh705, chgOut.diffuse))
            return 0;
        pMesh705->m_nTextureIndex[0] = chgOut.tex_index;
    }
    else if (chgOut.expired != 0)
    {
        g_pObjectManager->DeleteObject(this);
    }

    return 1;
}
