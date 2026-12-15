#include "core/pch.h"
#include "world/TMSea.h"
#include "scene/TMScene.h"
#include "core/TMGlobal.h"
#include "entities/TMHuman.h"
#include "core/TMLog.h"
#include "world/TMGround.h"
#include "world/tmclient_world_audio_ffi.h"
#include "render/TMCamera.h"
#include "effects/TMEffectBillBoard.h"
#include "skills/TMSkillFire.h"
#include "core/TMUtil.h"
#if defined(__EMSCRIPTEN__)
#include "platform/vfs.h"
#endif

/// @file TMGround_Render.cpp
/// @brief Humble View Direct3D9 de terreno, picking 3D seguro (`0..63`) e minimapa delegados ao `tmclient-world`.

void TMGround::RestoreDeviceObjects()
{
    SetMiniMapData();
}

int TMGround::Render()
{
    if (g_bHideBackground)
        return 0;

    if (!m_bVisible)
        return 1;

    TMCamera* pCamera = g_pObjectManager->m_pCamera;
    if (pCamera->m_fVerticalAngle > 0.4f)
        return 1;

    if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR)
        return 1;

    float fX[4]{};
    float fY[4]{};

    D3DXVECTOR3 vTemp;
    D3DXVECTOR3 vPosTransformed;
    D3DXMATRIX matScale;
    D3DXMATRIX matPos;

    D3DXMatrixScaling(&matScale, 2.0f, 0.1f, 2.0f);
    D3DXMatrixTranslation(&matPos, m_vecOffset.x, 0, m_vecOffset.y);
    D3DXMatrixMultiply(&matScale, &g_pDevice->m_matWorld, &matScale);
    D3DXMatrixMultiply(&matScale, &matScale, &matPos);

    g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &matScale);

    if (m_bWire == 1)
        g_pDevice->SetRenderState(D3DRS_FILLMODE, 2);

    const TMVector3 vecCam = pCamera->m_cameraPos;

    g_pDevice->SetRenderState(D3DRS_RANGEFOGENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_FOGVERTEXMODE, 3);

    if (g_pDevice->m_bVoodoo == 1)
    {
        g_pDevice->SetRenderState(D3DRS_COLORVERTEX, 1);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6);
    }
    else
    {
        g_pDevice->SetRenderState(D3DRS_COLORVERTEX, 1);
        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);

        if (m_bDungeon && m_bDungeon != 3 && m_bDungeon != 4)
            g_pDevice->SetTextureStageState(1, D3DTSS_COLOROP, 1);
        else
            g_pDevice->SetTextureStageState(1, D3DTSS_COLOROP, 4);

        g_pDevice->SetTextureStageState(1, D3DTSS_TEXCOORDINDEX, 1);
    }

    g_pDevice->m_pd3dDevice->SetMaterial(&m_materials);

    TmTileVisWindowC visWin{};
    tmclient_world_ground_vis_window(
        vecCam.x,
        vecCam.z,
        m_vecOffset.x,
        m_vecOffset.y,
        pCamera->m_fVerticalAngle,
        pCamera->m_fHorizonAngle,
        pCamera->m_fSightLength,
        RenderDevice::m_bDungeon,
        static_cast<int32_t>(g_pCurrentScene->m_eSceneType),
        &visWin);

    for (int nY = visWin.min_y; nY < visWin.max_y; ++nY)
    {
        for (int nX = visWin.min_x; nX < visWin.max_x; ++nX)
        {
            int32_t ticks2[2]{};
            int32_t corners4[4]{};
            if (tmclient_world_ground_lod_ticks(nX, nY, visWin.cam_tile_x, visWin.cam_tile_y, ticks2, corners4) != 1)
                continue;

            const int nTickX = ticks2[0];
            const int nTickY = ticks2[1];
            const int c00 = corners4[0];
            const int c01 = corners4[1];
            const int c10 = corners4[2];
            const int c11 = corners4[3];

            const float (*pTileCoord)[2] = GetTileCoord(m_TileMapData[c00].byTileCoord);
            unsigned char bCoordBackIndex = m_TileMapData[c00].byBackTileCoord;
            if (bCoordBackIndex >= 32)
                bCoordBackIndex = 0;
            int nTexIndex = m_TileMapData[c00].sTileIndex + TILE_TEXTURE_BASE;

            if (g_pDevice->m_bVoodoo == 1)
            {
                for (int nVertexIndex = 0; nVertexIndex < 4; ++nVertexIndex)
                {
                    m_vertexVoodoo[nVertexIndex].tu = pTileCoord[nVertexIndex][0];
                    m_vertexVoodoo[nVertexIndex].tv = pTileCoord[nVertexIndex][1];
                    m_vertexVoodoo[nVertexIndex].diffuse = tmclient_world_ground_voodoo_color(
                        m_TileMapData[corners4[nVertexIndex]].dwColor,
                        g_pDevice->m_colorLight.r,
                        g_pDevice->m_colorLight.g,
                        g_pDevice->m_colorLight.b);
                }

                m_vertex[0].diffuse = m_TileMapData[c00].dwColor;
                m_vertex[1].diffuse = m_TileMapData[c01].dwColor;
                m_vertex[2].diffuse = m_TileMapData[c10].dwColor;
                m_vertex[3].diffuse = m_TileMapData[c11].dwColor;

                m_vertexVoodoo[0].position = TMVector3(static_cast<float>(nX), static_cast<float>(m_TileMapData[c00].cHeight), static_cast<float>(nY));
                m_vertexVoodoo[1].position = TMVector3(static_cast<float>(nX), static_cast<float>(m_TileMapData[c01].cHeight), static_cast<float>(nTickY + nY));
                m_vertexVoodoo[2].position = TMVector3(static_cast<float>(nTickX + nX), static_cast<float>(m_TileMapData[c10].cHeight), static_cast<float>(nY));
                m_vertexVoodoo[3].position = TMVector3(static_cast<float>(nTickX + nX), static_cast<float>(m_TileMapData[c11].cHeight), static_cast<float>(nTickY + nY));

                if (m_dwEffStart && m_dwServertime < (m_dwEffStart + 2000))
                {
                    for (int j = 0; j < 4; ++j)
                    {
                        m_vertexVoodoo[j].position.y += tmclient_world_ground_quake_y(
                            m_vertexVoodoo[j].position.x,
                            m_vertexVoodoo[j].position.z,
                            m_vecEffset.x,
                            m_vecEffset.y,
                            m_fEffHeight,
                            m_dwEffStart,
                            m_dwServertime);
                    }
                }

                g_pDevice->SetTexture(0, g_pTextureManager->GetEnvTexture(nTexIndex, 5000));
                g_pDevice->m_pd3dDevice->SetFVF(322);
                g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, m_vertexVoodoo, 24);
                continue;
            }

            const int nIndex = m_TileMapData[c00].sTileIndex + TILE_TEXTURE_BASE;
            for (int k = 0; k < 4; ++k)
            {
                m_vertex[k].tu1 = pTileCoord[k][0];
                m_vertex[k].tv1 = pTileCoord[k][1];

                if (!m_bDungeon || m_bDungeon == 3 || m_bDungeon == 4)
                {
                    m_vertex[k].tu2 = TMGround::BackTileCoordList[bCoordBackIndex][k][0];
                    m_vertex[k].tv2 = TMGround::BackTileCoordList[bCoordBackIndex][k][1];
                    continue;
                }

                if (m_vecOffsetIndex.x < 26 || m_vecOffsetIndex.x > 30 || m_vecOffsetIndex.y < 8 || m_vecOffsetIndex.y > 12)
                {
                    if (nIndex == 170 || nIndex == 171)
                    {
                        m_vertex[k].tu1 += static_cast<float>(m_dwServertime % 10000) / 10000.0f;

                        if (g_bHideEffect)
                            continue;

                        const int nRandV = rand();
                        TMVector3 vecPos(
                            (static_cast<float>(nX) * 2.0f) + m_vecOffset.x + 0.5f,
                            (static_cast<float>(m_TileMapData[c00].cHeight) * 0.1f) + 1.5f,
                            (static_cast<float>(nY) * 2.0f) + m_vecOffset.y + 0.5f);

                        if (nRandV % 200 < 2)
                        {
                            const int nRand = rand() % 10;
                            auto mpBill = new TMEffectBillBoard(
                                0,
                                1000,
                                (static_cast<float>(nRand) * 0.19f) + 0.02f,
                                (static_cast<float>(nRand) * 0.60000002f) + 0.02f,
                                (static_cast<float>(nRand) * 0.19f) + 0.02f,
                                0.000099999997f,
                                1,
                                80);
                            if (mpBill)
                            {
                                vecPos.x += static_cast<float>(rand() % 10 - 5) * 0.02f;
                                vecPos.z += static_cast<float>(rand() % 10 - 5) * 0.02f;
                                mpBill->m_vecPosition = vecPos;
                                mpBill->m_vecStartPos = vecPos;
                                mpBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                                mpBill->m_bStickGround = 0;
                                mpBill->m_nParticleType = 1;
                                mpBill->m_fParticleV = 0.69999999f;
                                mpBill->SetColor(0xFFFFAA00);
                                g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
                            }
                        }
                        if (m_dwServertime - m_dwLastEffectTime > 2000 && !(nX % 2) && !(nY % 3) && (nRandV % 100 < 1))
                        {
                            const int glowRand = rand() % 7;
                            auto pGlow = new TMEffectBillBoard(56, 20000, 0.2f, 0.2f, 0.2f, 0.0f, 1, 80);
                            if (pGlow)
                            {
                                pGlow->m_vecPosition = TMVector3(
                                    vecPos.x,
                                    (vecPos.y + 1.5f) + (static_cast<float>(glowRand) * 0.2f),
                                    vecPos.z);
                                pGlow->m_vecStartPos = pGlow->m_vecPosition;
                                pGlow->m_fCircleSpeed = (static_cast<float>(glowRand) * 0.1f) + 1.5f;
                                pGlow->m_fParticleH = (static_cast<float>(glowRand) * 0.30000001f) + 3.0f;
                                pGlow->m_fParticleV = (static_cast<float>(glowRand) * 0.050000001f) + 0.2f;
                                pGlow->m_nParticleType = glowRand % 3 + 6;
                                pGlow->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                                pGlow->SetColor(0xFFFFAA00);
                                g_pCurrentScene->m_pEffectContainer->AddChild(pGlow);
                            }

                            pGlow = new TMEffectBillBoard(60, 20000, 0.07f, 0.07f, 0.07f, 0.0f, 1, 80);
                            if (pGlow)
                            {
                                pGlow->m_vecPosition = TMVector3(
                                    vecPos.x,
                                    (vecPos.y + 1.5f) + (static_cast<float>(glowRand) * 0.2f),
                                    vecPos.z);
                                pGlow->m_vecStartPos = pGlow->m_vecPosition;
                                pGlow->m_fCircleSpeed = (static_cast<float>(glowRand) * 0.1f) + 1.5f;
                                pGlow->m_fParticleH = (static_cast<float>(glowRand) * 0.30000001f) + 3.0f;
                                pGlow->m_fParticleV = (static_cast<float>(glowRand) * 0.050000001f) + 0.2f;
                                pGlow->m_nParticleType = glowRand % 3 + 6;
                                pGlow->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                                pGlow->SetColor(0xFFFFFF00);
                                g_pCurrentScene->m_pEffectContainer->AddChild(static_cast<TreeNode*>(pGlow));
                            }

                            if (glowRand < 3)
                            {
                                auto pFire = new TMSkillFire(vecPos, 1, 0, 0xFFFFFFFF, 0x22331100);
                                if (pFire)
                                    g_pCurrentScene->m_pEffectContainer->AddChild(pFire);
                            }
                        }
                    }
                    else if (nIndex == 38 || nIndex == 39)
                    {
                        fX[0] = 0.0f;
                        fX[1] = 0.0f;
                        fX[2] = 1.0f;
                        fX[3] = 1.0f;
                        fY[0] = 0.0f;
                        fY[1] = 1.0f;
                        fY[2] = 0.0f;
                        fY[3] = 1.0f;

                        g_pDevice->SetTextureStageState(1, D3DTSS_COLOROP, 5);
                        g_pDevice->SetTexture(1, g_pTextureManager->GetEnvTexture(344, 5000));

                        const float fAngle = static_cast<float>(m_dwServertime % 10000) / 10000.0f;
                        m_vertex[k].tu2 = fX[k];
                        m_vertex[k].tv2 = fY[k] + fAngle;
                        nTexIndex = nIndex + 92;
                    }
                    else if (nIndex >= 62 && nIndex <= 65)
                    {
                        g_pDevice->SetTextureStageState(1, D3DTSS_COLOROP, 5);
                        g_pDevice->SetTexture(1, g_pTextureManager->GetEnvTexture(nIndex + 286, 5000));
                        m_vertex[k].tu2 = m_vertex[k].tu1;
                        m_vertex[k].tv2 = m_vertex[k].tv1;
                        nTexIndex = nIndex % 2 + 130;
                    }
                    else
                    {
                        g_pDevice->SetTextureStageState(1, D3DTSS_COLOROP, 1);
                    }
                }
            }

            if (nX < 63 || nY < 63)
            {
                m_vertex[0].diffuse = m_TileMapData[c00].dwColor;
                m_vertex[1].diffuse = m_TileMapData[c01].dwColor;
                m_vertex[2].diffuse = m_TileMapData[c10].dwColor;
                m_vertex[3].diffuse = m_TileMapData[c11].dwColor;

                m_vertex[0].normal = m_TileNormalVector[c00];
                m_vertex[1].normal = m_TileNormalVector[c01];
                m_vertex[2].normal = m_TileNormalVector[c10];
                m_vertex[3].normal = m_TileNormalVector[c11];

                m_vertex[0].position = TMVector3(static_cast<float>(nX), static_cast<float>(m_TileMapData[c00].cHeight), static_cast<float>(nY));
                m_vertex[1].position = TMVector3(static_cast<float>(nX), static_cast<float>(m_TileMapData[c01].cHeight), static_cast<float>(nTickY + nY));
                m_vertex[2].position = TMVector3(static_cast<float>(nTickX + nX), static_cast<float>(m_TileMapData[c10].cHeight), static_cast<float>(nY));
                m_vertex[3].position = TMVector3(static_cast<float>(nTickX + nX), static_cast<float>(m_TileMapData[c11].cHeight), static_cast<float>(nTickY + nY));
            }

            if (m_dwEffStart && m_dwServertime < (m_dwEffStart + 2000))
            {
                for (int j = 0; j < 4; ++j)
                {
                    m_vertex[j].position.y += tmclient_world_ground_quake_y(
                        m_vertex[j].position.x,
                        m_vertex[j].position.z,
                        m_vecEffset.x,
                        m_vecEffset.y,
                        m_fEffHeight,
                        m_dwEffStart,
                        m_dwServertime);
                }
            }

            g_pDevice->SetTexture(0, g_pTextureManager->GetEnvTexture(nTexIndex, 5000));

            if (!m_bDungeon || m_bDungeon == 3 || m_bDungeon == 4)
                g_pDevice->SetTexture(1, g_pTextureManager->GetEnvTexture(m_TileMapData[c00].sBackTileIndex + BACK_TILE_TEXTURE_BASE, 5000));

            g_pDevice->m_pd3dDevice->SetFVF(594);

            int bVisible = 0;
            for (int m = 0; m < 4; ++m)
            {
                D3DXVECTOR3 tempVec{
                    (m_vertex[m].position.x * 2.0f) + m_vecOffset.x,
                    m_vertex[m].position.y * 0.1f,
                    (m_vertex[m].position.z * 2.0f) + m_vecOffset.y,
                };

                D3DXVec3TransformCoord(&vTemp, &tempVec, &g_pDevice->m_matView);
                D3DXVec3TransformCoord(&vPosTransformed, &vTemp, &g_pDevice->m_matProj);

                if (vPosTransformed.z >= 0.0f && vPosTransformed.z < 1.0f)
                {
                    const float effW = static_cast<float>(g_pDevice->m_dwScreenWidth - g_pDevice->m_nWidthShift);
                    const float effH = static_cast<float>(g_pDevice->m_dwScreenHeight - g_pDevice->m_nHeightShift);
                    const int vPosInX = static_cast<int>(((vPosTransformed.x + 1.0f) * effW) / 2.0f);
                    const int vPosInY = static_cast<int>(((-vPosTransformed.y + 1.0f) * effH) / 2.0f);

                    if (static_cast<float>(vPosInX) > (-50.0f * RenderDevice::m_fWidthRatio) &&
                        (effW + (50.0f * RenderDevice::m_fWidthRatio)) > static_cast<float>(vPosInX) &&
                        static_cast<float>(vPosInY) > (-50.0f * RenderDevice::m_fHeightRatio) &&
                        (effH + (50.0f * RenderDevice::m_fHeightRatio)) > static_cast<float>(vPosInY))
                    {
                        bVisible = 1;
                        break;
                    }
                }
            }
            if (bVisible == 1)
                g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, m_vertex, 44u);
        }
    }

    if (m_dwServertime - m_dwLastEffectTime > 2000)
        m_dwLastEffectTime = m_dwServertime;

    if (g_pDevice->m_bVoodoo == 1)
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 1);

    g_pDevice->SetRenderState(D3DRS_COLORVERTEX, 0);
    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1);
    g_pDevice->SetTextureStageState(1, D3DTSS_COLOROP, 1);
    g_pDevice->SetTextureStageState(2, D3DTSS_COLOROP, 1);

    if (m_bWire == 1)
        g_pDevice->SetRenderState(D3DRS_FILLMODE, 3);

    return 1;
}

int TMGround::FrameMove(unsigned int dwServerTime)
{
    m_dwServertime = g_pTimerManager->GetServerTime();
    TMObject* pFocusedObject = g_pCurrentScene->m_pMyHuman;

    if (pFocusedObject && g_pCurrentScene->m_pGround == this)
    {
        if (m_wMiniMapBlittedMask != 0x1FFu)
            UpdateMiniMapTiles();

        auto pUISet = g_pTextureManager->GetUITextureSet(11);
        if (pUISet && pUISet->pTextureCoord)
        {
            TmMinimapRectC mmRect{};
            if (tmclient_world_ground_minimap_rect(
                    pFocusedObject->m_vecPosition.x,
                    pFocusedObject->m_vecPosition.y,
                    m_vecOffset.x,
                    m_vecOffset.y,
                    TextureManager::DYNAMIC_TEXTURE_WIDTH,
                    TextureManager::DYNAMIC_TEXTURE_HEIGHT,
                    m_fMiniMapScale,
                    &mmRect) == 1)
            {
                pUISet->pTextureCoord->nStartX = mmRect.start_x;
                pUISet->pTextureCoord->nStartY = mmRect.start_y;
                pUISet->pTextureCoord->nWidth = mmRect.width;
                pUISet->pTextureCoord->nHeight = mmRect.height;
            }
        }
    }

    return 1;
}

D3DXVECTOR3 TMGround::GetPickPos()
{
    static D3DXVECTOR3 vPickPos(0.0f, -10000.0f, 0.0f);

    D3DXVECTOR3 vPickRayDir{};
    D3DXVECTOR3 vPickRayOrig{};
    g_pDevice->GetPickRayVector(&vPickRayOrig, &vPickRayDir);
    D3DXVec3Normalize(&vPickRayDir, &vPickRayDir);

    TMCamera* pCamera = g_pObjectManager->m_pCamera;
    TMVector2 vecCam{};
    if (pCamera->m_pFocusedObject)
    {
        vecCam = pCamera->m_pFocusedObject->m_vecPosition;
    }
    else
    {
        vecCam.x = pCamera->m_cameraPos.x;
        vecCam.y = pCamera->m_cameraPos.z;
    }

    // Pass 1: Fast Y-slab-pruned 1m sub-tile mask ray intersection in Safe Rust.
    const TmGroundPickInputC maskOnlyInp{
        { vPickRayOrig.x, vPickRayOrig.y, vPickRayOrig.z },
        { vPickRayDir.x, vPickRayDir.y, vPickRayDir.z },
        { vecCam.x, vecCam.y },
        { m_vecOffset.x, m_vecOffset.y },
        pCamera->m_fVerticalAngle,
        pCamera->m_fSightLength,
        1, // auto_run = 1 skips Pass 2 inside FFI so Pass 2 below runs D3D9 screen culling
        { vPickPos.x, vPickPos.y, vPickPos.z },
    };
    float hit1m[3]{};
    if (tmclient_world_ground_pick_ray(
            &maskOnlyInp,
            nullptr,
            reinterpret_cast<const int8_t*>(&m_pMaskData[0][0]),
            hit1m) == 1)
    {
        vPickPos = D3DXVECTOR3(hit1m[0], hit1m[1], hit1m[2]);
        return vPickPos;
    }

    // Pass 2: Clamped 0..63 2m tile fallback (fixes 780-byte OOB at nMaxY == 64 & 2m/1m mask scale bug).
    if (pCamera->m_fVerticalAngle <= 0.2f && g_pCurrentScene->m_bAutoRun != 1)
    {
        const int nCamPosX = static_cast<int>(vecCam.x - m_vecOffset.x);
        const int nCamPosY = static_cast<int>(vecCam.y - m_vecOffset.y);
        int32_t bounds4[4]{};
        tmclient_world_ground_clamp_pick_window(nCamPosX, nCamPosY, bounds4);

        const float ro[3] = { vPickRayOrig.x, vPickRayOrig.y, vPickRayOrig.z };
        const float rd[3] = { vPickRayDir.x, vPickRayDir.y, vPickRayDir.z };
        D3DXVECTOR3 vTemp{};
        D3DXVECTOR3 vPosTransformed{};

        for (int j = bounds4[1]; j < bounds4[3]; ++j)
        {
            for (int k = bounds4[0]; k < bounds4[2]; ++k)
            {
                float quadVerts[12]{};
                float hit2m[3]{};
                const int triHit = tmclient_world_ground_pick_tile_2m(
                    k,
                    j,
                    m_vecOffset.x,
                    m_vecOffset.y,
                    reinterpret_cast<const uint8_t*>(m_TileMapData),
                    reinterpret_cast<const int8_t*>(&m_pMaskData[0][0]),
                    ro,
                    rd,
                    quadVerts,
                    hit2m);
                if (triHit == 0)
                    continue;

                const int vStart = (triHit == 1) ? 0 : 1;
                const int vEnd = (triHit == 1) ? 3 : 4;
                bool bVisible = false;
                for (int vi = vStart; vi < vEnd; ++vi)
                {
                    D3DXVECTOR3 vecPos(quadVerts[vi * 3], quadVerts[vi * 3 + 1], quadVerts[vi * 3 + 2]);
                    D3DXVec3TransformCoord(&vTemp, &vecPos, &g_pDevice->m_matView);
                    D3DXVec3TransformCoord(&vPosTransformed, &vTemp, &g_pDevice->m_matProj);
                    if (vPosTransformed.z >= 0.0f && vPosTransformed.z < 1.0f)
                    {
                        const float effW = static_cast<float>(g_pDevice->m_dwScreenWidth - g_pDevice->m_nWidthShift);
                        const float effH = static_cast<float>(g_pDevice->m_dwScreenHeight - g_pDevice->m_nHeightShift);
                        const int vPosInX = static_cast<int>(((vPosTransformed.x + 1.0f) * effW) / 2.0f);
                        const int vPosInY = static_cast<int>(((-vPosTransformed.y + 1.0f) * effH) / 2.0f);
                        if (static_cast<float>(vPosInX) > (-100.0f * RenderDevice::m_fWidthRatio) &&
                            (effW + (100.0f * RenderDevice::m_fWidthRatio)) > static_cast<float>(vPosInX) &&
                            static_cast<float>(vPosInY) > (-100.0f * RenderDevice::m_fHeightRatio) &&
                            (effH + (100.0f * RenderDevice::m_fHeightRatio)) > static_cast<float>(vPosInY))
                        {
                            bVisible = true;
                            break;
                        }
                    }
                }
                if (bVisible)
                {
                    vPickPos = D3DXVECTOR3(hit2m[0], hit2m[1], hit2m[2]);
                    return vPickPos;
                }
            }
        }
        return D3DXVECTOR3(0.0f, -10000.0f, 0.0f);
    }

    return vPickPos;
}

int TMGround::SetMiniMapData()
{
    m_wMiniMapBlittedMask = 0;
    m_wMiniMapClearedMask = 0;
    return UpdateMiniMapTiles();
}

int TMGround::UpdateMiniMapTiles()
{
    if (g_pTextureManager == nullptr)
        return 0;

    for (int nY = 0; nY < 3; ++nY)
    {
        for (int nX = 0; nX < 3; ++nX)
        {
            const unsigned short bit = static_cast<unsigned short>(1u << (nY * 3 + nX));
            if ((m_wMiniMapBlittedMask & bit) != 0)
                continue;

            int32_t mapXY[2]{};
            int32_t pxXY[2]{};
            tmclient_world_ground_minimap_slot(m_vecOffsetIndex.x, m_vecOffsetIndex.y, nX, nY, mapXY, pxXY);

            char szMapName[32] = { 0 };
            sprintf_s(szMapName, "UI\\m%02d%02d.wyt", mapXY[0], mapXY[1]);

            int nSrcIndex = g_pTextureManager->GetUITextureIndex(szMapName);
            if (nSrcIndex < 0)
                nSrcIndex = 13;

            if (g_pTextureManager->GenerateTexture(4, nSrcIndex, pxXY[0], pxXY[1], 0, 0, 128, 128))
            {
                m_wMiniMapBlittedMask |= bit;
            }
            else if (nSrcIndex != 13)
            {
#if defined(__EMSCRIPTEN__)
                if (tm_vfs::is_failed(szMapName))
                {
                    if (g_pTextureManager->GenerateTexture(4, 13, pxXY[0], pxXY[1], 0, 0, 128, 128))
                        m_wMiniMapBlittedMask |= bit;
                }
                else if ((m_wMiniMapClearedMask & bit) == 0)
                {
                    // Limpa o slot uma única vez enquanto o tile real baixa assincronamente.
                    if (g_pTextureManager->GenerateTexture(4, 13, pxXY[0], pxXY[1], 0, 0, 128, 128))
                        m_wMiniMapClearedMask |= bit;
                }
#else
                if (g_pTextureManager->GenerateTexture(4, 13, pxXY[0], pxXY[1], 0, 0, 128, 128))
                    m_wMiniMapBlittedMask |= bit;
#endif
            }
        }
    }

    return 1;
}
