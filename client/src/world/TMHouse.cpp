#include "core/pch.h"
#include "world/TMHouse.h"
#include "world/tmclient_world_audio_ffi.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "render/TMMesh.h"
#include "effects/TMEffectBillBoard.h"
#include "world/TMGround.h"
#include "effects/TMEffectParticle.h"

unsigned int TMHouse::m_dwVisibleWaterFall;

TMHouse::TMHouse(char cHouseType)
    : TMObject()
{
    m_cOpenHouse = 0;
    m_cHouseType = cHouseType;
    m_fWindMillAngle = 0.0f;
    m_dwLastParticle = 0;
    m_fGroundHeight = 0.0f;
    m_bCheckKey = 0;
}

TMHouse::~TMHouse()
{
}

int TMHouse::InitObject()
{
    m_sWaterIndex = tmclient_world_house_water_index(m_dwObjType);
    return TMObject::InitObject();
}

void TMHouse::InitAngle(float fYaw, float fPitch, float fRoll)
{
    TMObject::InitAngle(fYaw, fPitch, fRoll);

    if (m_cHouseType == 5)
    {
        float p1[2]{};
        float p2[2]{};
        tmclient_world_house_wheel_offsets(m_fAngle, p1, p2);
        m_vecPos1.x = p1[0];
        m_vecPos1.y = p1[1];
        m_vecPos2.x = p2[0];
        m_vecPos2.y = p2[1];
    }
}

int TMHouse::Render()
{
    if (g_bHideBackground == 1)
        return 0;

    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 0);

    auto pCamera = g_pObjectManager->m_pCamera;
    if (m_cHouseType == 11)
    {
        if (!pCamera->m_pFocusedObject)
            return 1;

        const float pf4[4] = {
            m_vecPosition.x,
            m_vecPosition.y,
            pCamera->m_pFocusedObject->m_vecPosition.x,
            pCamera->m_pFocusedObject->m_vecPosition.y,
        };
        uint32_t destBlend = 6;
        const int fadeMode = tmclient_world_house_roof_fade(m_cHouseType, m_cOpenHouse, pf4, &destBlend);
        if (fadeMode == 2)
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);

        auto pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType, 0, 180000);
        if (!pMesh)
            return 0;

        pMesh->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 0, 0);

        if (fadeMode == 2)
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6);
    }
    else
    {
        TMObject::Render();
    }

    if (m_bVisible == 1)
    {
        if (m_cHouseType == 0)
        {
            if (!pCamera->m_pFocusedObject)
                return 1;

            const float pf4[4] = {
                m_vecPosition.x,
                m_vecPosition.y,
                pCamera->m_pFocusedObject->m_vecPosition.x,
                pCamera->m_pFocusedObject->m_vecPosition.y,
            };
            uint32_t destBlend = 6;
            const int fadeMode = tmclient_world_house_roof_fade(m_cHouseType, m_cOpenHouse, pf4, &destBlend);
            if (fadeMode != 0)
            {
                if (fadeMode == 2)
                {
                    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);
                    g_pDevice->SetRenderState(D3DRS_DESTBLEND, destBlend);
                }

                auto pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType + 1, 0, 180000);
                if (!pMesh)
                    return 0;

                pMesh->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 0, 0);

                if (fadeMode == 2)
                    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6);
            }
        }
        else if (m_cHouseType == 1)
        {
            auto pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType + 1, 0, 180000);
            if (!pMesh)
                return 0;

            pMesh->Render(m_vecPosition.x, m_fHeight + 5.2199998f, m_vecPosition.y, m_fAngle - 1.5707964f, m_fWindMillAngle, 1.5707964f, 0, 0);
        }
        else if (m_cHouseType == 2 || m_cHouseType == 3)
        {
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);
            D3DMATERIAL9 materials{};
            materials.Ambient.r = 0.5f;
            materials.Ambient.g = 0.5f;
            materials.Ambient.b = 0.5f;
            materials.Diffuse.r = 0.5f;
            materials.Diffuse.g = 0.5f;
            materials.Diffuse.b = 0.5f;
            materials.Specular.r = 0.5f;
            materials.Specular.g = 0.5f;
            materials.Specular.b = 0.5f;
            materials.Specular.a = materials.Diffuse.a;
            materials.Diffuse.a = 0.5f;

            g_pDevice->m_pd3dDevice->SetMaterial(&materials);

            auto pMesh = g_pMeshManager->GetCommonMesh(m_sWaterIndex, 0, 180000);
            if (!pMesh)
                return 0;

            if (RenderDevice::m_bDungeon && RenderDevice::m_bDungeon != 3 && RenderDevice::m_bDungeon != 4)
            {
                g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
                g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
                g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
                g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
                g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
                g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
                g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
                g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

                g_pDevice->SetTexture(1, g_pTextureManager->GetModelTexture(9, 10000));
                if (m_dwObjType == 292 || m_dwObjType == 490 || m_dwObjType == 1526 || m_dwObjType == 1665 || m_dwObjType == 2005)
                    pMesh->m_nTextureIndex[0] = 1;
                else
                    pMesh->m_nTextureIndex[0] = 8;

                pMesh->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 7, 0);
            }
            else
            {
                if (g_pDevice->m_bVoodoo == 1)
                {
                    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
                    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 7u);
                    g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                    g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
                }
                else
                {
                    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
                    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 7u);
                    g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                    g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 5u);
                    g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
                }

                g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
                g_pDevice->SetTexture(1, g_pTextureManager->GetModelTexture(2, 10000));
                pMesh->m_nTextureIndex[0] = 2;
                pMesh->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 4, 0);
            }

            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
            g_pDevice->SetTextureStageState(1u, D3DTSS_ALPHAOP, 2u);
            g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
        }
        else if (m_cHouseType == 4)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType + 1, 0, 180000);
            auto pMesh2 = g_pMeshManager->GetCommonMesh(m_dwObjType + 2, 0, 180000);
            if (!pMesh1 || !pMesh2)
                return 0;

            pMesh1->Render(m_vecPosition.x, m_fHeight + 0.44999999f, m_vecPosition.y, -m_fWindMillAngle, 0, 0, 0, 0);
            pMesh1->Render(m_vecPosition.x, m_fHeight + 2.7f, m_vecPosition.y, -m_fWindMillAngle, 0, 0, 0, 0);
            pMesh2->Render(m_vecPosition.x, m_fHeight + 2.0f, m_vecPosition.y, m_fWindMillAngle, 0, 0, 0, 0);
        }
        else if (m_cHouseType == 5)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType + 1, 0, 180000);
            auto pMesh2 = g_pMeshManager->GetCommonMesh(m_dwObjType + 2, 0, 180000);
            if (!pMesh1 || !pMesh2)
                return 0;

            pMesh1->Render(m_vecPosition.x + m_vecPos1.x, m_fHeight + 1.2f, m_vecPosition.y + m_vecPos1.y, m_fAngle - 1.5707964f, m_fWindMillAngle, 1.5707964f, 0, 0);
            pMesh1->Render(m_vecPosition.x + m_vecPos2.x, m_fHeight + 1.2f, m_vecPosition.y + m_vecPos2.y, m_fAngle - 1.5707964f, -m_fWindMillAngle, 1.5707964f, 0, 0);
            pMesh2->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 0, 0);
        }
        else if (m_cHouseType == 6)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType + 1, 0, 180000);
            if (!pMesh1)
                return 0;
            pMesh1->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 6, 0);
        }
        else if (m_cHouseType == 7)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType + 20, 0, 180000);
            if (!pMesh1)
                return 0;
            pMesh1->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 101, 0);
        }
        else if (m_cHouseType == 8)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType + 32, 0, 180000);
            if (!pMesh1)
                return 0;
            pMesh1->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 100, 0);
        }
        else if (m_cHouseType == 9)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType + 61, 0, 180000);
            if (!pMesh1)
                return 0;
            pMesh1->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 6, 0);
        }
        else if (m_cHouseType == 10)
        {
            auto pMesh1 = g_pMeshManager->GetCommonMesh(m_dwObjType, 0, 180000);
            if (!pMesh1)
                return 0;
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
            g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 4u);
            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
            pMesh1->m_bEffect = 1;
            int Index = pMesh1->m_nTextureIndex[0];
            pMesh1->m_nTextureIndex[0] = 234;
            pMesh1->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 100, 0);
            pMesh1->m_nTextureIndex[0] = Index;
            pMesh1->m_bEffect = 0;
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
            g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
        }
    }
    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);
    return 1;
}

int TMHouse::FrameMove(unsigned int dwServerTime)
{
    IsVisible();

    dwServerTime = g_pTimerManager->GetServerTime();
    m_fWindMillAngle = tmclient_world_house_windmill_angle(dwServerTime);

    auto pCamera = g_pObjectManager->m_pCamera;
    auto pObj = pCamera->GetFocusedObject();
    if (!pObj)
        return 1;

    m_cOpenHouse = pObj->IsInHouse() == 1;

    int32_t chunkX = 0;
    int32_t chunkY = 0;
    if (g_pCurrentScene && g_pCurrentScene->m_pGround)
    {
        chunkX = g_pCurrentScene->m_pGround->m_vecOffsetIndex.x;
        chunkY = g_pCurrentScene->m_pGround->m_vecOffsetIndex.y;
    }

    const int32_t meta5[5] = {
        static_cast<int32_t>(m_cHouseType),
        static_cast<int32_t>(m_dwObjType),
        m_bVisible,
        chunkX,
        chunkY,
    };
    const float floats7[7] = {
        m_vecPosition.x,
        m_vecPosition.y,
        m_fAngle,
        pObj->m_vecPosition.x,
        pObj->m_vecPosition.y,
        pCamera->m_vecCamPos.x,
        pCamera->m_vecCamPos.y,
    };
    TmHouseWaterfallOutC wf{};
    tmclient_world_house_waterfall_step(meta5, dwServerTime, floats7, &m_dwLastParticle, &wf);

    if (wf.update_waterfall_clock)
        TMHouse::m_dwVisibleWaterFall = dwServerTime;

    if (wf.play_sound_id == 6 && g_pSoundManager)
    {
        auto pSoundData = g_pSoundManager->GetSoundData(6);
        if (pSoundData && !pSoundData->IsSoundPlaying())
            pSoundData->Play(0, 1);
    }

    if (!wf.should_spawn || g_bHideEffect)
        return 1;

    if (m_cHouseType == 2)
    {
        static const float fAngle[6]{ -1.3463968f, 0.0f, 1.5707964f, 3.1415927f, 4.712389f, 5.1050882f };
        for (int i = wf.slot_min; i < wf.slot_max && i < 6; ++i)
        {
            int nRand = rand() % 5;
            auto mpBill = new TMEffectBillBoard(
                151,
                1500,
                (static_cast<float>(nRand) * 0.1f) + 0.1f,
                (static_cast<float>(nRand) * 0.15000001f) + 0.12f,
                (static_cast<float>(nRand) * 0.1f) + 0.1f,
                0.0005f,
                1,
                80);
            if (mpBill)
            {
                float fX = -cosf((m_fAngle + wf.detail) + fAngle[i]) * wf.radius_len;
                float fY = sinf((m_fAngle + wf.detail) + fAngle[i]) * wf.radius_len;
                mpBill->m_vecPosition = TMVector3(
                    (m_vecPosition.x + fX) - (static_cast<float>(nRand) * 0.05f),
                    m_fHeight + wf.y_offset,
                    (m_vecPosition.y + fY) - (static_cast<float>(nRand) * 0.05f));
                mpBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
                mpBill->m_bStickGround = 1;
                mpBill->SetColor(0xFFFFFFFF);
                g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
            }
        }
    }
    else if (m_cHouseType == 3)
    {
        int nRand = rand() % 5;
        for (int k = 0; k < wf.slot_max; ++k)
        {
            const float sz = ((static_cast<float>(nRand) * 0.15f) + wf.base_size) + (static_cast<float>(k) * 0.3f);
            auto pChild = new TMEffectBillBoard(151, 1500, sz, sz, sz, 0.0005f, 1, 80);
            if (pChild)
            {
                const float ang = (((wf.detail * 0.3f) + m_fAngle) - (static_cast<float>(k) * wf.unit_angle)) + 1.5707964f;
                const float fX = -cosf(ang) * wf.radius_len;
                const float fY = sinf(ang) * wf.radius_len;
                const float rStep = (m_dwObjType == 1526) ? 0.15f : 0.05f;
                const float yOff = (m_dwObjType == 1526) ? wf.y_offset : 0.3f;
                pChild->m_vecPosition = TMVector3(
                    (m_vecPosition.x + fX) - (static_cast<float>(nRand) * rStep),
                    m_fHeight + yOff,
                    (m_vecPosition.y + fY) - (static_cast<float>(nRand) * rStep));
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
                pChild->m_nFade = 3;
                pChild->m_bStickGround = 1;
                pChild->SetColor(0xFFFFFFFF);
                g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
            }
        }
    }
    else if (m_cHouseType == 4)
    {
        int nTexIndex = 0;
        EEFFECT_ALPHATYPE eAlpha = EEFFECT_ALPHATYPE::EF_BRIGHT;
        unsigned int dwCol = 0xFF00AAFF;
        if (RenderDevice::m_bDungeon == 2)
        {
            nTexIndex = 151;
            eAlpha = EEFFECT_ALPHATYPE::EF_DEFAULT;
            dwCol = 0xFFFFFFFFu;
        }
        for (int j = 0; j < wf.slot_max; ++j)
        {
            int nRand = rand() % 10 - 5;
            auto mpBill = new TMEffectBillBoard(
                nTexIndex,
                100 * nRand + 1500,
                (static_cast<float>(nRand) * 0.1f) + 0.3f,
                (static_cast<float>(nRand) * 0.6f) + 1.5f,
                (static_cast<float>(nRand) * 0.1f) + 0.3f,
                0.000099999997f,
                1,
                80);
            if (mpBill)
            {
                mpBill->m_vecPosition = TMVector3(
                    (static_cast<float>(nRand) * 0.05f) + m_vecPosition.x,
                    m_fHeight + 1.0f,
                    (static_cast<float>(nRand) * 0.05f) + m_vecPosition.y);
                mpBill->m_vecStartPos = mpBill->m_vecPosition;
                mpBill->m_efAlphaType = eAlpha;
                mpBill->m_bStickGround = 0;
                mpBill->m_nParticleType = 1;
                mpBill->m_fParticleV = 1.5f;
                mpBill->SetColor(dwCol);
                g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
            }
            auto pParticle = new TMEffectParticle(
                TMVector3(m_vecPosition.x, m_fHeight + 1.0f, m_vecPosition.y),
                0,
                3,
                0.05f,
                0xFF005588,
                0,
                56,
                1.0f,
                1,
                TMVector3(0.0f, 0.0f, 0.0f),
                1000);
            if (pParticle)
                g_pCurrentScene->m_pEffectContainer->AddChild(pParticle);
        }
        if (wf.play_sound_id == 39 && g_pSoundManager)
        {
            auto pSoundData = g_pSoundManager->GetSoundData(39);
            if (pSoundData && !pSoundData->IsSoundPlaying())
                pSoundData->Play(0, 0);
        }
    }

    return 1;
}

int TMHouse::IsVisible()
{
    auto pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType, 0, 180000);
    if (!pMesh)
    {
        m_bVisible = 0;
        return 0;
    }

    auto pCamera = g_pObjectManager->m_pCamera;
    D3DXVECTOR3 VecCam{ pCamera->m_cameraPos.x, pCamera->m_cameraPos.z, pCamera->m_cameraPos.y };
    D3DXVECTOR3 Vec = D3DXVECTOR3(m_vecPosition.x, m_vecPosition.y, m_fHeight) - VecCam;

    if (pMesh->m_fRadius >= D3DXVec3Length(&Vec))
    {
        m_bVisible = 1;
        return 1;
    }

    auto pV2 = D3DXVECTOR3(pCamera->m_vecCamDir.x, pCamera->m_vecCamDir.z, pCamera->m_vecCamDir.y);
    if (D3DXVec3Dot(&Vec, &pV2) <= 0.0f)
    {
        m_bVisible = 0;
        return 0;
    }

    m_bVisible = IsInView();
    return m_bVisible;
}
