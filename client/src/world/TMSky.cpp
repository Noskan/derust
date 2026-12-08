#include "core/pch.h"
#include "render/TMMesh.h"
#include "world/TMSky.h"
#include "world/tmclient_world_env_ffi.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "render/MeshManager.h"
#include "world/TMSun.h"
#include "scene/TMObject.h"
#include "scene/TMObjectContainer.h"
#include "render/TMLight.h"

D3DCOLORVALUE TMSky::m_LightVal[4] =
{
    { 0.69999999f, 0.69999999f, 0.69999999f, 0.1f },
    { 0.30000001f, 0.30000001f, 0.30000001f, 1.0f },
    { 0.5f, 0.40000001f, 0.2f, 1.0f },
    { 0.25999999f, 0.34f, 0.34f, 1.0f }
};

float TMSky::FogList[16][2] =
{
    { 14.0f, 34.0f },
    { 25.0f, 34.0f },
    { 55.0f, 70.0f },
    { 25.0f, 34.0f },
    { 14.0f, 23.0f },
    { 14.0f, 22.0f },
    { 16.0f, 34.0f },
    { 16.0f, 34.0f },
    { 39.0f, 70.0f },
    { 19.0f, 30.0f },
    { 19.0f, 30.0f },
    { 19.0f, 70.0f },
    { 29.0f, 40.0f },
    { 0.0f, 0.0f },
    { 0.0f, 0.0f },
    { 0.0f, 0.0f }
};

TMSky::TMSky()
{
    n_pMeshMilkyway = nullptr;
    m_dwObjType = 1;
    m_fHeight = -5.0f;
    m_nTextureIndex = 0;
    m_fScale = 0.5f;
    m_fAngle = D3DXToRadian(180);
    m_dwStartTime = 0;
    m_nState = 0;
    m_dwChangeTime = 2000;

    if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_DEMO)
    {
        g_pDevice->m_fFogStart = 19.0f;
        g_pDevice->m_fFogEnd = 30.0f;
        m_fAngle = D3DXToRadian(90);
    }

    m_dwR[0] = 28;
    m_dwG[0] = 120;
    m_dwB[0] = 189;
    m_dwR[1] = 51;
    m_dwG[1] = 54;
    m_dwB[1] = 42;
    m_dwR[2] = 98;
    m_dwG[2] = 47;
    m_dwB[2] = 4;
    m_dwR[3] = 19;
    m_dwG[3] = 46;
    m_dwB[3] = 51;

    unsigned int dwColortemp[5]{ 0xFFFFFFFF, 0xFF8888AA, 0xFFFF9955, 0xFFFFFFAA, 0xFFAAFFAA };
    for (int i = 0; i < 20; ++i)
    {
        m_ebStars[i].m_nTextureIndex = 56;
        m_ebStars[i].m_dwLifeTime = 0;
        m_ebStars[i].m_vecScale.x = 0.1f;
        m_ebStars[i].m_vecScale.y = 0.1f;
        m_ebStars[i].m_vecScale.z = 0.1f;
        m_ebStars[i].m_vecPosition.x = static_cast<float>(rand() % 12000 - 6000) * 0.003f;
        m_ebStars[i].m_vecPosition.z = static_cast<float>(rand() % 12000 - 6000) * 0.003f;
        m_ebStars[i].m_vecPosition.y =
            tmclient_world_sky_star_dome_y(m_ebStars[i].m_vecPosition.x, m_ebStars[i].m_vecPosition.z);

        m_ebStars[i].SetColor(dwColortemp[i % 5]);
        m_ebStars[i].m_fBaseAlpha = 0.03f;
        m_ebStars[i].m_nFade = (i % 2) ? 0 : 2;
        m_ebStars[i].m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
    }

    m_ebMoon[0].m_nTextureIndex = 214;
    m_ebMoon[1].m_nTextureIndex = 2;
    m_ebMoon[0].m_vecPosition = TMVector3(-1.0f, 0.5f, 0.3f) * 15.0f;
    m_ebMoon[1].m_vecPosition = TMVector3(-1.0f, 0.5f, 0.3f) * 15.0f;
    m_ebMoon[0].m_dwLifeTime = 0;
    m_ebMoon[1].m_dwLifeTime = 0;
    m_ebMoon[0].m_vecScale.x = 5.0f;
    m_ebMoon[0].m_vecScale.y = 5.0f;
    m_ebMoon[0].m_vecScale.z = 5.0f;
    m_ebMoon[1].m_vecScale.x = 12.0f;
    m_ebMoon[1].m_vecScale.y = 12.0f;
    m_ebMoon[1].m_vecScale.z = 12.0f;
    m_ebMoon[0].SetColor(0xFFFFFFFF);
    m_ebMoon[1].SetColor(0x00554433);
    m_ebMoon[0].m_nFade = 0;
    m_ebMoon[1].m_nFade = 0;
    m_ebMoon[0].m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
    m_ebMoon[1].m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
}

TMSky::~TMSky()
{
}

int TMSky::Render()
{
    if (g_bHideBackground)
        return 0;

    if ((RenderDevice::m_bDungeon == 0 || RenderDevice::m_bDungeon == 3 || RenderDevice::m_bDungeon == 4) &&
        g_pCurrentScene->m_eSceneType != ESCENE_TYPE::ESCENE_SELCHAR)
    {
        TMCamera* pCam = g_pObjectManager->m_pCamera;
        D3DMATERIAL9 materials{};
        D3DCOLORVALUE color{};

        color.r = 0.69f;
        color.g = 0.69f;
        color.b = 0.69f;
        materials.Emissive.r = 0.3f;
        materials.Emissive.g = 0.3f;
        materials.Emissive.b = 0.3f;
        materials.Diffuse.r = color.r;
        materials.Diffuse.g = color.g;
        materials.Diffuse.b = color.b;
        materials.Diffuse.a = color.a;
        materials.Specular = materials.Diffuse;
        materials.Power = 0.0f;

        g_pDevice->m_pd3dDevice->SetMaterial(&materials);

        TMVector3 vecCam = pCam->m_cameraPos;
        D3DXMATRIX mat;
        D3DXMATRIX matPosition;
        D3DXMATRIX matScale;

        D3DXMatrixTranslation(&matPosition, vecCam.x, m_fHeight + 1.0f, vecCam.z);
        D3DXMatrixRotationYawPitchRoll(&mat, m_fAngle, -D3DXToRadian(90), 0);
        D3DXMatrixScaling(&matScale, m_fScale, m_fScale * 0.5f, m_fScale);
        D3DXMatrixMultiply(&mat, &g_pDevice->m_matWorld, &mat);
        D3DXMatrixMultiply(&mat, &mat, &matScale);
        D3DXMatrixMultiply(&mat, &mat, &matPosition);

        g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &mat);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
        g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);

        if (g_pDevice->m_bVoodoo == 1)
        {
            g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
        }
        else
        {
            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 8u);
            g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 0);
            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, (m_nState / 10) ? 0xCu : 1u);
            g_pDevice->SetTexture(1u, g_pTextureManager->GetEffectTexture(m_nTextureIndex, 5000));
        }

        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
        TMMesh* pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType, 1, 3_min);
        if (pMesh == nullptr)
            return 0;

        pMesh->Render(0, 0);

        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
        g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
        g_pDevice->SetRenderState(D3DRS_FOGENABLE, g_pDevice->m_bFog);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);

        if (m_nTextureIndex != 68 && pMesh->m_nTextureIndex[0] != 68)
        {
            if ((m_nState == 3 || m_nState == 13 || m_nState == 10) && m_nTextureIndex == 67)
            {
                for (int i = 0; i < 20; ++i)
                {
                    m_ebStars[i].Render();
                    m_ebMoon[0].Render();
                    m_ebMoon[1].Render();
                }
            }
            return 1;
        }
    }
    else
    {
        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
        g_pDevice->SetRenderState(D3DRS_FOGVERTEXMODE, 3u);
        return 0;
    }

    return 1;
}

int TMSky::FrameMove(unsigned int dwServerTime)
{
    if (g_bHideBackground)
    {
        g_pDevice->m_dwClearColor = 0;
        return 0;
    }

    TMMesh* pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType, 1, 3_min);
    if (pMesh == nullptr || pMesh->m_pVB == nullptr)
    {
        if (g_pCurrentScene->m_pSun != nullptr)
        {
            g_pCurrentScene->m_pSun->m_bHide = (m_nState && m_nState < 10) ? 1 : 0;
            if (m_nTextureIndex == 68 || (pMesh != nullptr && pMesh->m_nTextureIndex[0] == 68))
                g_pCurrentScene->m_pSun->m_bHide = 1;
        }
        return 0;
    }

    TMCamera* pCam = g_pObjectManager->m_pCamera;
    TMVector2 focusPos{ 0.0f, 0.0f };
    if (pCam != nullptr && pCam->m_pFocusedObject != nullptr)
        focusPos = pCam->m_pFocusedObject->m_vecPosition;

    const TmSkyFrameInputC inp{
        m_nState,
        m_nTextureIndex,
        pMesh->m_nTextureIndex[0],
        pMesh->m_nTextureIndex[1],
        m_fScale,
        m_dwStartTime,
        m_dwChangeTime,
        g_pTimerManager->GetServerTime(),
        RenderDevice::m_bDungeon,
        static_cast<int32_t>(g_pCurrentScene->m_eSceneType),
        { focusPos.x, focusPos.y },
        { 0.0f, 0.0f },
        pCam != nullptr ? pCam->m_fVerticalAngle : 0.0f,
        pCam != nullptr ? pCam->m_fSightLength : 0.0f,
        (pCam != nullptr && pCam->m_bInWater) ? 1 : 0,
        g_pDevice->m_bVoodoo == 1 ? 1 : 0,
        g_pDevice->m_dwClearColor,
        g_pDevice->m_bFog,
        { g_pDevice->m_colorLight.r, g_pDevice->m_colorLight.g, g_pDevice->m_colorLight.b, g_pDevice->m_colorLight.a },
        { g_pDevice->m_colorBackLight.r, g_pDevice->m_colorBackLight.g, g_pDevice->m_colorBackLight.b },
        g_pCurrentScene->m_pSun != nullptr ? g_pCurrentScene->m_pSun->m_fDefSize : 1.0f,
    };

    TmSkyFrameOutputC out{};
    tmclient_world_sky_evaluate_frame(&inp, &out);

    m_nState = out.state;
    m_nTextureIndex = out.tex_index;
    pMesh->m_nTextureIndex[0] = out.mesh_tex0;
    m_dwStartTime = out.start_time;
    m_fScale = out.scale;
    g_ClipFar = out.clip_far;
    g_pDevice->m_dwClearColor = out.clear_color;
    g_pDevice->m_fFogStart = out.fog_start;
    g_pDevice->m_fFogEnd = out.fog_end;
    g_pDevice->m_bFog = out.fog_enabled;
    g_pDevice->m_colorLight.r = out.light_rgba[0];
    g_pDevice->m_colorLight.g = out.light_rgba[1];
    g_pDevice->m_colorLight.b = out.light_rgba[2];
    g_pDevice->m_colorLight.a = out.light_rgba[3];
    g_pDevice->m_colorBackLight.r = out.back_light_rgb[0];
    g_pDevice->m_colorBackLight.g = out.back_light_rgb[1];
    g_pDevice->m_colorBackLight.b = out.back_light_rgb[2];

    if (g_pCurrentScene->m_pSun != nullptr)
    {
        g_pCurrentScene->m_pSun->m_bHide = out.sun_hide;
        g_pCurrentScene->m_pSun->m_fDefSize = out.sun_def_size;
    }
    if (out.has_moon0_color)
        m_ebMoon[0].SetColor(out.moon0_color);

    for (int i = 0; i < 2; ++i)
    {
        TMObjectContainer* pContainer = g_pCurrentScene->m_pObjectContainerList[i];
        if (pContainer != nullptr)
        {
            const int nLightIndex = pContainer->m_nLightIndex;
            for (int j = 0; j < nLightIndex; ++j)
                pContainer->m_pLightContainer[j]->m_bEnable = out.point_lights_enabled;
        }
    }

    D3DVERTEXBUFFER_DESC vDesc{};
    RDLVERTEX* pVertex = nullptr;
    pMesh->m_pVB->GetDesc(&vDesc);
    pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0);
    const int nCount = static_cast<int>(vDesc.Size / 24u);
    for (int m = 0; m < nCount; ++m)
        pVertex[m].diffuse = out.vertex_diffuse;
    pMesh->m_pVB->Unlock();

    if (out.step_night_billboards && pCam != nullptr)
    {
        const TMVector3 vecCam = pCam->GetCameraPos();
        for (int m = 0; m < 20; ++m)
        {
            TMVector3 vecTemp = m_ebStars[m].m_vecPosition;
            m_ebStars[m].m_vecPosition = vecTemp + vecCam;
            m_ebStars[m].FrameMove(dwServerTime);
            m_ebStars[m].m_vecPosition = vecTemp;
        }
        for (int m = 0; m < 2; ++m)
        {
            TMVector3 vecTemp = m_ebMoon[m].m_vecPosition;
            m_ebMoon[m].m_vecPosition = vecTemp + vecCam;
            m_ebMoon[m].FrameMove(dwServerTime);
            m_ebMoon[m].m_vecPosition = vecTemp;
        }
    }

    return 1;
}

void TMSky::RestoreDeviceObjects()
{
}

void TMSky::SetWeatherState(int nState)
{
    TMMesh* pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType, 1, 3_min);
    if (pMesh != nullptr)
    {
        TmSkyWeatherTransitionC trans{};
        if (tmclient_world_sky_set_weather(
                m_nState,
                m_nTextureIndex,
                pMesh->m_nTextureIndex[0],
                g_pDevice->m_dwClearColor,
                nState,
                g_pTimerManager->GetServerTime(),
                &trans) == 1)
        {
            m_nState = trans.state;
            m_nTextureIndex = trans.tex_index;
            pMesh->m_nTextureIndex[0] = trans.mesh_tex0;
            m_dwStartTime = trans.start_time;
            g_pDevice->m_dwClearColor = trans.clear_color;
        }
    }
}
