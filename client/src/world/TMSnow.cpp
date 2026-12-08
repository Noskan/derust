#include "core/pch.h"
#include "world/TMSnow.h"
#include "world/tmclient_world_env_ffi.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "core/TMUtil.h"
#include "scene/TMObject.h"

static_assert(sizeof(TMVector3) == sizeof(float) * 3, "TMVector3 must pack 3 contiguous floats");

TMSnow::TMSnow(float fScale) :
    TMEffect(),
    m_vecSnowPosition{}
{
    m_fScale = fScale * 0.05f;
    m_dwOldServerTime = 0;
    m_vertex[0].position = { -0.05f * fScale, -0.05f * fScale, 0.0f };
    m_vertex[1].position = { 0.05f * fScale, -0.05f * fScale, 0.0f };
    m_vertex[2].position = { 0.05f * fScale, 0.05f * fScale, 0.0f };
    m_vertex[3].position = { -0.05f * fScale, 0.05f * fScale, 0.0f };

    m_vertex[0].tu = 0.02f;
    m_vertex[0].tv = 0.02f;
    m_vertex[1].tu = 0.98f;
    m_vertex[1].tv = 0.02f;
    m_vertex[2].tu = 0.98f;
    m_vertex[2].tv = 0.98f;
    m_vertex[3].tu = 0.02f;
    m_vertex[3].tv = 0.98f;
    m_vertex[0].diffuse = 0xAAAAAAAA;
    m_vertex[1].diffuse = 0xAAAAAAAA;
    m_vertex[2].diffuse = 0xAAAAAAAA;
    m_vertex[3].diffuse = 0xAAAAAAAA;

    uint32_t rands[800];
    for (int i = 0; i < 800; ++i)
        rands[i] = static_cast<uint32_t>(rand());

    tmclient_world_snow_init(&m_vecSnowPosition[0].x, m_fSpeed, rands);
}

TMSnow::~TMSnow()
{
}

int TMSnow::Render()
{
    if (g_bHideEffect == 1)
        return 1;
    if (m_fScale <= 0.07f && !m_bVisible)
        return 1;

    if (!m_bVisible)
    {
        if (g_pSoundManager && g_pSoundManager->GetSoundData(113))
        {
            auto pSoundData = g_pSoundManager->GetSoundData(113);
            if (pSoundData->IsSoundPlaying())
                pSoundData->Stop();
        }

        return 1;
    }

    GetSoundAndPlayIfNot(113, 0, 0);

    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);

    auto* pObj = g_pObjectManager->m_pCamera->GetFocusedObject();
    g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(2, 5000));

    TMVector3 vecPosXAxis{ g_pDevice->m_matView._11, g_pDevice->m_matView._21, g_pDevice->m_matView._31 };
    TMVector3 vecPosYAxis{ g_pDevice->m_matView._12, g_pDevice->m_matView._22, g_pDevice->m_matView._32 };
    TMVector3 vecNegXAxis{ -vecPosXAxis.x, -vecPosXAxis.y, -vecPosXAxis.z };
    TMVector3 vecNegYAxis{ -vecPosYAxis.x, -vecPosYAxis.y, -vecPosYAxis.z };

    m_vertex[0].position = (vecNegXAxis + vecPosYAxis) * m_fScale;
    m_vertex[1].position = (vecPosXAxis + vecPosYAxis) * m_fScale;
    m_vertex[2].position = (vecPosXAxis + vecNegYAxis) * m_fScale;
    m_vertex[3].position = (vecNegXAxis + vecNegYAxis) * m_fScale;

    float fCamHeight = 0.0f;
    if (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_SELECT_SERVER)
        fCamHeight = g_pObjectManager->m_pCamera->m_cameraPos.y - 2.0f;
    else if (pObj)
        fCamHeight = pObj->m_fHeight;

    uint8_t vis[200]{};
    uint32_t diffuses[200]{};
    tmclient_world_snow_prepare_render(
        &m_vecSnowPosition[0].x,
        fCamHeight,
        reinterpret_cast<const uint8_t*>(&g_pAttribute[0][0]),
        vis,
        diffuses);

    for (int i = 0; i < 200; ++i)
    {
        if (vis[i] != 0)
        {
            m_vertex[0].diffuse = diffuses[i];
            m_vertex[1].diffuse = diffuses[i];
            m_vertex[2].diffuse = diffuses[i];
            m_vertex[3].diffuse = diffuses[i];

            D3DXMATRIX matTrans{};
            D3DXMatrixTranslation(&matTrans, m_vecSnowPosition[i].x, m_vecSnowPosition[i].y, m_vecSnowPosition[i].z);
            g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &matTrans);
            g_pDevice->m_pd3dDevice->SetFVF(322);
            g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2, m_vertex, 24);
        }
    }

    g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
    return 1;
}

int TMSnow::FrameMove(unsigned int dwServerTime)
{
    if (!this->m_bVisible)
        return 1;

    TMVector2 vecCam{};
    auto* pObj = g_pObjectManager->m_pCamera->GetFocusedObject();
    const bool isSelectServer = g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_SELECT_SERVER;
    if (isSelectServer)
    {
        vecCam.x = g_pObjectManager->m_pCamera->m_cameraPos.x - 0.5f;
        vecCam.y = g_pObjectManager->m_pCamera->m_cameraPos.z + 4.5f;
    }
    else if (pObj)
    {
        vecCam.x = pObj->m_vecPosition.x;
        vecCam.y = pObj->m_vecPosition.y;
    }
    else
    {
        vecCam.x = g_pObjectManager->m_pCamera->m_vecCamPos.x + 2.5f;
        vecCam.y = g_pObjectManager->m_pCamera->m_vecCamPos.y + 2.5f;
    }

    float fCamHeight = 0.0f;
    if (isSelectServer)
        fCamHeight = g_pObjectManager->m_pCamera->m_cameraPos.y - 2.0f;
    else if (pObj)
        fCamHeight = pObj->m_fHeight;

    uint32_t rands[600];
    for (int i = 0; i < 600; ++i)
        rands[i] = static_cast<uint32_t>(rand());

    const TmSnowStepParamsC params{
        dwServerTime,
        m_dwOldServerTime,
        vecCam.x,
        vecCam.y,
        fCamHeight,
        (pObj != nullptr || isSelectServer) ? 1 : 0,
    };
    tmclient_world_snow_step(&m_vecSnowPosition[0].x, m_fSpeed, &params, rands, 600u);

    m_dwOldServerTime = dwServerTime;
    return 1;
}
