#include "core/pch.h"
#include "effects/TMEffectBillBoard2.h"
#include "world/TMGate.h"
#include "world/tmclient_world_audio_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "scene/TMFieldScene.h"
#include "render/TMMesh.h"
#include "render/TMCamera.h"

TMGate::TMGate()
    : TMItem()
{
    m_sType = 0;
    m_sAuth = 0;
    m_pEffectSpecial = nullptr;
    m_stItem = {};
}

TMGate::~TMGate()
{
    if (m_pEffectSpecial)
        g_pObjectManager->DeleteObject(m_pEffectSpecial);
}

void TMGate::InitGate(STRUCT_ITEM stItem)
{
    m_eState = EGATE_STATE::EGATE_CLOSED;
    m_dwLastSetTime = 0;
    m_fOpenAngle = 0.0f;
    m_fWidth = 1.2f;
    m_StdMinus = 0.0f;
    m_StdPlus = 2.0f;
    m_RotMinus = 0.0f;
    m_RotPlus = 2.0f;

    if (stItem.sIndex >= 0 && stItem.sIndex < MAX_ITEMLIST)
    {
        TmGateProfileC prof{};
        const int meshIndex = g_pItemList[stItem.sIndex].nIndexMesh;
        if (tmclient_world_gate_resolve_profile(stItem.sIndex, meshIndex, &prof) == 1)
        {
            m_sItemIndex = stItem.sIndex;
            m_stItem = stItem;
            m_nLeftIndex = prof.left_index;
            m_nRightIndex = prof.right_index;
            m_sType = static_cast<short>(prof.gate_type);
            m_fWidth = prof.width;
            m_StdMinus = prof.std_minus;
            m_StdPlus = prof.std_plus;
            m_RotMinus = prof.rot_minus;
            m_RotPlus = prof.rot_plus;

            if (prof.flame_argb != 0)
            {
                if (m_pEffectSpecial)
                {
                    g_pObjectManager->DeleteObject(m_pEffectSpecial);
                    m_pEffectSpecial = nullptr;
                }
                m_pEffectSpecial = new TMEffectBillBoard2(2, 0, 1.8f, 1.8f, 1.8f, 0.0f, 0);
                if (m_pEffectSpecial)
                {
                    m_pEffectSpecial->m_pOwner = this;
                    m_pEffectSpecial->m_bSlope = 0;
                    m_pEffectSpecial->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    m_pEffectSpecial->m_nFade = 2;
                    m_pEffectSpecial->m_fLocalHeight = 0.3f;
                    m_pEffectSpecial->SetColor(prof.flame_argb);
                    g_pCurrentScene->m_pEffectContainer->AddChild(m_pEffectSpecial);
                }
            }
        }
    }
}

int TMGate::Render()
{
    if (m_stItem.sIndex == 359)
        return 1;
    if (IsVisible() == 1)
    {
        g_pDevice->m_pd3dDevice->SetMaterial(&m_Materials);
        if (m_stItem.sIndex >= 3145 && m_stItem.sIndex <= 3149)
            return TMItem::Render();

        if (g_pDevice->m_bVoodoo != 1)
        {
            auto pMesh = g_pMeshManager->MeshManager::GetCommonMesh(m_nLeftIndex, 0, 180000);
            if (!pMesh)
                return 0;
            if (g_pTextureManager->m_stModelTextureList[pMesh->m_nTextureIndex[0]].cAlpha == 78)
            {
                g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 0);
                g_pDevice->SetTexture(1u, g_pTextureManager->GetEffectTexture(6, 5000));
                g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 4u);
            }
            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
        }
        else
        {
            g_pDevice->SetTexture(1u, nullptr);
            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
        }

        if (!m_sType)
        {
            TmGateProfileC prof{};
            float fDetail = 0.0f;
            if (tmclient_world_gate_resolve_profile(m_sItemIndex, m_nRightIndex, &prof) == 1)
                fDetail = prof.detail_offset;

            D3DXMATRIX mat;
            D3DXMATRIX matPosition;
            D3DXMATRIX mat2;
            D3DXMATRIX matPosition2;
            D3DXMatrixIdentity(&mat);
            D3DXMatrixIdentity(&mat2);
            D3DXMatrixTranslation(&matPosition, m_vecPosition.x, m_fHeight, m_vecPosition.y);
            D3DXMatrixRotationYawPitchRoll(&mat, m_fAngle, 0, 0);
            D3DXMatrixMultiply(&mat, &mat, &matPosition);
            D3DXMatrixTranslation(&matPosition2, m_fWidth + fDetail, 0, 0);
            D3DXMatrixRotationYawPitchRoll(&mat2, -m_fOpenAngle + D3DXToRadian(180), -D3DXToRadian(90), 0);
            D3DXMatrixMultiply(&mat2, &mat2, &matPosition2);
            D3DXMatrixMultiply(&mat, &mat2, &mat);
            g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &mat);

            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_nLeftIndex, 0, 180000);
            if (!pMesh1)
                return 0;
            pMesh1->Render(0, 0);

            D3DXMatrixIdentity(&mat);
            D3DXMatrixIdentity(&mat2);
            D3DXMatrixTranslation(&matPosition, m_vecPosition.x, m_fHeight, m_vecPosition.y);
            D3DXMatrixRotationYawPitchRoll(&mat, m_fAngle, 0, 0);
            D3DXMatrixMultiply(&mat, &mat, &matPosition);
            D3DXMatrixTranslation(&matPosition2, (-2.0f * m_fWidth) + fDetail, 0, 0);
            D3DXMatrixRotationYawPitchRoll(&mat2, m_fOpenAngle, -D3DXToRadian(90), 0);
            D3DXMatrixMultiply(&mat2, &mat2, &matPosition2);
            D3DXMatrixMultiply(&mat, &mat2, &mat);
            g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &mat);

            auto pMesh2 = g_pMeshManager->GetCommonMesh(m_nRightIndex, 0, 180000);
            if (!pMesh2)
                return 0;
            pMesh2->Render(0, 0);
        }
        else if (m_sType == 1)
        {
            float fDetail = 1.2f;
            float fDetail2 = 0.0f;
            float fHeight = m_fHeight - m_fOpenAngle;
            if (m_nRightIndex >= 989 && m_nRightIndex <= 992)
            {
                fDetail = 0.0f;
                fDetail2 = -1.2f;
                fHeight = (m_fHeight - m_fOpenAngle) - 0.89999998f;
                if (m_pEffectSpecial)
                    m_pEffectSpecial->m_fLocalHeight = -m_fOpenAngle + 0.2f;
            }
            else if (m_nRightIndex == 2784)
            {
                return 1;
            }

            D3DXMATRIX pOut;
            D3DXMATRIX matPosition;
            D3DXMATRIX mat2;
            D3DXMATRIX matPosition2;
            D3DXMatrixIdentity(&pOut);
            D3DXMatrixIdentity(&mat2);
            D3DXMatrixTranslation(&matPosition, m_vecPosition.x + fDetail2, fHeight, m_vecPosition.y + fDetail);
            D3DXMatrixRotationYawPitchRoll(&pOut, m_fAngle, 0, 0);
            D3DXMatrixMultiply(&pOut, &pOut, &matPosition);
            D3DXMatrixTranslation(&matPosition2, m_fWidth, 0, 0);
            D3DXMatrixRotationYawPitchRoll(&mat2, D3DXToRadian(180), -D3DXToRadian(90), 0);
            D3DXMatrixMultiply(&mat2, &mat2, &matPosition2);
            D3DXMatrixMultiply(&pOut, &mat2, &pOut);
            g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &pOut);

            auto pMesh = g_pMeshManager->GetCommonMesh(m_nLeftIndex, 0, 180000);
            if (!pMesh)
                return 0;
            pMesh->Render(0, 0);
        }
        else if (m_sType == 2)
        {
            D3DXMATRIX pOut;
            D3DXMATRIX matPosition;
            D3DXMATRIX mat2;
            D3DXMATRIX matPosition2;
            D3DXMatrixIdentity(&pOut);
            D3DXMatrixIdentity(&mat2);
            D3DXMatrixTranslation(&matPosition, m_vecPosition.x + 0.3f, m_fHeight + m_fOpenAngle, m_vecPosition.y + 1.2f);
            D3DXMatrixRotationYawPitchRoll(&pOut, m_fAngle, 0, 0);
            D3DXMatrixMultiply(&pOut, &pOut, &matPosition);
            D3DXMatrixTranslation(&matPosition2, m_fWidth, 0, 0);
            D3DXMatrixRotationYawPitchRoll(&mat2, D3DXToRadian(180), -D3DXToRadian(90), 0);
            D3DXMatrixMultiply(&mat2, &mat2, &matPosition2);
            D3DXMatrixMultiply(&pOut, &mat2, &pOut);
            g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &pOut);

            auto pMesh = g_pMeshManager->GetCommonMesh(m_nLeftIndex, 0, 180000);
            if (!pMesh)
                return 0;
            pMesh->Render(0, 0);
        }

        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
        g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
    }

    auto pFocused = g_pCurrentScene->m_pMyHuman;
    if (pFocused &&
        (static_cast<float>(pFocused->m_vecTargetPos.x - 33) > m_vecPosition.x || m_vecPosition.x > static_cast<float>(pFocused->m_vecTargetPos.x + 33) ||
         static_cast<float>(pFocused->m_vecTargetPos.y - 33) > m_vecPosition.y || m_vecPosition.y > static_cast<float>(pFocused->m_vecTargetPos.y + 33)) &&
        reinterpret_cast<TMGate*>(g_pCurrentScene->m_pMouseOverItem) == this)
    {
        g_pCurrentScene->m_pMouseOverItem = nullptr;
    }

    return 1;
}

int TMGate::FrameMove(unsigned int dwServerTime)
{
    if (m_stItem.sIndex >= 3145 && m_stItem.sIndex <= 3149)
        return TMItem::FrameMove(dwServerTime);

    if (m_dwID == 10054 && m_fHeight < -500.0f)
    {
        m_fHeight = 0.0f;
        m_sAuth = 0;
    }

    auto pFocused = g_pCurrentScene->m_pMyHuman;
    const int32_t ints4[4] = {
        static_cast<int32_t>(m_eState),
        static_cast<int32_t>(m_stItem.sIndex),
        static_cast<int32_t>(m_sAuth),
        pFocused ? 1 : 0,
    };
    const uint32_t times2[2] = { m_dwLastSetTime, dwServerTime };
    const float floats5[5] = {
        m_vecPosition.x,
        m_vecPosition.y,
        m_fAngle,
        pFocused ? static_cast<float>(pFocused->m_vecTargetPos.x) : 0.0f,
        pFocused ? static_cast<float>(pFocused->m_vecTargetPos.y) : 0.0f,
    };

    TmGateStepOutC step{};
    tmclient_world_gate_step(ints4, times2, floats5, &step);

    if (step.out_of_range)
    {
        if (reinterpret_cast<TMGate*>(g_pCurrentScene->m_pMouseOverItem) == this)
            g_pCurrentScene->m_pMouseOverItem = nullptr;
        if (m_stItem.sIndex == 359)
            g_pObjectManager->DeleteObject(this);
    }

    m_eState = static_cast<EGATE_STATE>(step.state);
    m_sAuth = static_cast<short>(step.auth);
    m_fOpenAngle = step.open_angle;

    if (step.needs_mask_stamp)
    {
        int nMaskIndex = BASE_GetItemAbility(&m_stItem, 34);
        BASE_UpdateItem2(
            nMaskIndex,
            2,
            2,
            static_cast<int>(m_vecPosition.x),
            static_cast<int>(m_vecPosition.y),
            reinterpret_cast<char*>(g_pCurrentScene->m_HeightMapData),
            step.orient_quadrant,
            126);
    }

    if (m_bVisible == 1)
    {
        LabelPosition();

        auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        auto color = pScene->GroundGetColor(m_vecPosition);

        m_Materials = {};
        if (IsMouseOver() == 1)
        {
            m_Materials.Emissive.r = 1.0f;
            m_Materials.Emissive.g = 1.0f;
            m_Materials.Emissive.b = 1.0f;
        }
        else
        {
            color.r = 0.7f;
            color.g = 0.7f;
            color.b = 0.7f;
            m_Materials.Emissive.r = 0.3f;
            m_Materials.Emissive.g = 0.3f;
            m_Materials.Emissive.b = 0.3f;
        }

        m_Materials.Diffuse = color;
        m_Materials.Specular = m_Materials.Diffuse;
        m_Materials.Power = 0.0f;
    }

    return 1;
}

void TMGate::SetState(EGATE_STATE eState)
{
    int32_t curState = static_cast<int32_t>(m_eState);
    uint32_t lastTime = m_dwLastSetTime;
    const int playSnd = tmclient_world_gate_transition(
        static_cast<int32_t>(eState),
        m_nRightIndex,
        g_pTimerManager->GetServerTime(),
        &curState,
        &lastTime);
    if (playSnd == 1 && g_pSoundManager)
        GetSoundAndPlay(57, 0, 0);
    m_eState = static_cast<EGATE_STATE>(curState);
    m_dwLastSetTime = lastTime;
}

int TMGate::IsMouseOver()
{
    if (m_stItem.sIndex >= 3145 && m_stItem.sIndex <= 3149)
        return TMItem::IsMouseOver();

    D3DXVECTOR3 vPickRayDir{};
    D3DXVECTOR3 vPickRayOrig{};
    g_pDevice->GetPickRayVector(&vPickRayOrig, &vPickRayDir);

    const TmGateProfileC prof{
        m_nLeftIndex,
        m_nRightIndex,
        static_cast<int32_t>(m_sType),
        m_fWidth,
        m_StdMinus,
        m_StdPlus,
        m_RotMinus,
        m_RotPlus,
        0.0f,
        0u,
    };
    const float gateXyz[3] = { m_vecPosition.x, m_fHeight, m_vecPosition.y };
    const float rayOrig[3] = { vPickRayOrig.x, vPickRayOrig.y, vPickRayOrig.z };
    const float rayDir[3] = { vPickRayDir.x, vPickRayDir.y, vPickRayDir.z };

    const bool bMouseOver = tmclient_world_gate_hit_ray(
        &prof,
        static_cast<int32_t>(m_eState),
        gateXyz,
        m_fAngle,
        rayOrig,
        rayDir) == 1;

    auto pOldOverItem = g_pCurrentScene->m_pMouseOverItem;
    auto pFocusedObject = g_pCurrentScene->m_pMyHuman;
    if (bMouseOver)
    {
        if (!pFocusedObject || m_nRightIndex == 2784)
            g_pCurrentScene->m_pMouseOverItem = this;

        if (pFocusedObject)
        {
            if (!pOldOverItem ||
                fabsf(pOldOverItem->m_vecPosition.y - pFocusedObject->m_vecPosition.y) >=
                    fabsf(m_vecPosition.y - pFocusedObject->m_vecPosition.y))
            {
                if (fabsf(m_vecPosition.x - pFocusedObject->m_vecPosition.x) <= 2.0f &&
                    fabsf(m_vecPosition.y - pFocusedObject->m_vecPosition.y) <= 2.0f)
                {
                    g_pCurrentScene->m_pMouseOverItem = this;
                }
            }
        }
    }

    m_bMouseOver = bMouseOver ? 1 : 0;
    return m_bMouseOver;
}
