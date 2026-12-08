#include "core/pch.h"
#include "world/TMRain.h"
#include "world/tmclient_world_env_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMUtil.h"
#include "render/TMCamera.h"
#include "entities/TMHuman.h"
#include "effects/TMEffectBillBoard2.h"

static_assert(sizeof(TMVector3) == sizeof(float) * 3, "TMVector3 must pack 3 contiguous floats");

TMRain::TMRain() :
    TMEffect(),
    m_vecRainPosition{}
{
    m_dwOldServerTime = 0;
    m_vertex[0].position = { -0.008f, -0.2f, 0.0f };
    m_vertex[1].position = { 0.008f, -0.2f, 0.0f };
    m_vertex[2].position = { 0.008f, 0.2f, 0.0f };
    m_vertex[3].position = { -0.008f, 0.2f, 0.0f };
    m_vertex[0].tu = 0.002f;
    m_vertex[0].tv = 0.002f;
    m_vertex[1].tu = 0.98f;
    m_vertex[1].tv = 0.002f;
    m_vertex[2].tu = 0.98f;
    m_vertex[2].tv = 0.98f;
    m_vertex[3].tu = 0.002f;
    m_vertex[3].tv = 0.98f;
    m_vertex[0].diffuse = 0x33333333;
    m_vertex[1].diffuse = 0x33333333;
    m_vertex[2].diffuse = 0x33333333;
    m_vertex[3].diffuse = 0x33333333;

    uint32_t rands[200];
    for (int i = 0; i < 200; ++i)
        rands[i] = static_cast<uint32_t>(rand());

    tmclient_world_rain_init(&m_vecRainPosition[0].x, m_fSpeed, rands);
}

TMRain::~TMRain()
{
}

int TMRain::Render()
{
    if (g_bHideBackground == 1)
        return 0;
    if (g_bHideEffect == 1)
        return 1;
    if (!m_bVisible)
    {
        if (g_pSoundManager && g_pSoundManager->GetSoundData(101))
        {
            auto pSoundData = g_pSoundManager->GetSoundData(101);
            if (pSoundData->IsSoundPlaying())
                pSoundData->Stop();
        }

        return 1;
    }

    GetSoundAndPlayIfNot(101, 0, 0);

    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
    g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

    TMVector2 vecCam{ 0.0f, 0.0f };
    auto* pObj = g_pObjectManager->m_pCamera->GetFocusedObject();
    if (pObj)
    {
        vecCam.x = pObj->m_vecPosition.x;
        vecCam.y = pObj->m_vecPosition.y;
    }
    else
    {
        vecCam.x = g_pObjectManager->m_pCamera->m_vecCamPos.x + 2.5f;
        vecCam.y = g_pObjectManager->m_pCamera->m_vecCamPos.y + 2.5f;
    }

    TMVector3 vecPosXAxis{ g_pDevice->m_matView._11, g_pDevice->m_matView._21, g_pDevice->m_matView._31 };
    TMVector3 vecPosYAxis{ g_pDevice->m_matView._12, g_pDevice->m_matView._22, g_pDevice->m_matView._32 };
    TMVector3 vecNegXAxis{ -vecPosXAxis.x, -vecPosXAxis.y, -vecPosXAxis.z };
    TMVector3 vecNegYAxis{ -vecPosYAxis.x, -vecPosYAxis.y, -vecPosYAxis.z };

    float fSize = 0.008f;
    m_vertex[0].position.x = (vecNegXAxis.x + vecPosYAxis.x) * fSize;
    m_vertex[0].position.z = (vecNegXAxis.z + vecPosYAxis.z) * fSize;
    m_vertex[1].position.x = (vecPosXAxis.x + vecPosYAxis.x) * fSize;
    m_vertex[1].position.z = (vecPosXAxis.z + vecPosYAxis.z) * fSize;
    m_vertex[2].position.x = (vecPosXAxis.x + vecNegYAxis.x) * fSize;
    m_vertex[2].position.z = (vecPosXAxis.z + vecNegYAxis.z) * fSize;
    m_vertex[3].position.x = (vecNegXAxis.x + vecNegYAxis.x) * fSize;
    m_vertex[3].position.z = (vecNegXAxis.z + vecNegYAxis.z) * fSize;

    uint8_t vis[50]{};
    tmclient_world_rain_eval_visibility(
        &m_vecRainPosition[0].x,
        vecCam.x,
        vecCam.y,
        reinterpret_cast<const uint8_t*>(&g_pAttribute[0][0]),
        vis);

    g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(9, 5000));
    for (int i = 0; i < 50; ++i)
    {
        if (vis[i] != 0)
        {
            D3DXMatrixTranslation(
                &m_matEffect,
                m_vecRainPosition[i].x + vecCam.x,
                m_vecRainPosition[i].y,
                m_vecRainPosition[i].z + vecCam.y);
            g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &m_matEffect);
            g_pDevice->m_pd3dDevice->SetFVF(322);
            g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vertex, 24u);
        }
    }

    g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
    return 1;
}

int TMRain::FrameMove(unsigned int dwServerTime)
{
    if (!m_bVisible)
        return 1;

    TMVector2 vecCam{};
    auto* pObj = g_pObjectManager->m_pCamera->GetFocusedObject();
    if (pObj)
    {
        vecCam.x = pObj->m_vecPosition.x;
        vecCam.y = pObj->m_vecPosition.y;
    }
    else
    {
        vecCam.x = g_pObjectManager->m_pCamera->m_vecCamPos.x + 2.5f;
        vecCam.y = g_pObjectManager->m_pCamera->m_vecCamPos.y + 2.5f;
    }

    const float fCamHeight = pObj ? pObj->m_fHeight : 0.0f;

    uint32_t rands[150];
    for (int i = 0; i < 150; ++i)
        rands[i] = static_cast<uint32_t>(rand());

    const TmRainStepParamsC params{
        dwServerTime,
        m_dwOldServerTime,
        vecCam.x,
        vecCam.y,
        fCamHeight,
        pObj != nullptr ? 1 : 0,
    };

    TmRainSplashC splashes[50]{};
    const int32_t splashCount = tmclient_world_rain_step(
        &m_vecRainPosition[0].x,
        m_fSpeed,
        &params,
        reinterpret_cast<const uint8_t*>(&g_pAttribute[0][0]),
        rands,
        150u,
        splashes,
        50u);

    for (int32_t s = 0; s < splashCount; ++s)
    {
        auto* pEffect = new TMEffectBillBoard2(10, 700, 0.0099999998f, 0.0099999998f, 0.0099999998f, 0.00039999999f, 0);
        pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
        pEffect->m_vecPosition.x = splashes[s].world_x;
        pEffect->m_vecPosition.z = splashes[s].world_z;

        TMVector2 vec{ pEffect->m_vecPosition.x, pEffect->m_vecPosition.z };
        const int32_t mask = g_pCurrentScene->GroundGetMask(vec);
        float waterHeight = 0.0f;
        const int32_t inWater = g_pCurrentScene->GroundIsInWater(vec, -100.0f, &waterHeight);
        pEffect->m_vecPosition.y = tmclient_world_rain_splash_y(mask, inWater, waterHeight);
        g_pCurrentScene->m_pEffectContainer->AddChild(pEffect);
    }

    m_dwOldServerTime = dwServerTime;
    return 1;
}
