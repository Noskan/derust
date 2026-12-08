#include "core/pch.h"
#include "effects/TMEffectBillBoard.h"
#include "render/TMSkinMesh.h"
#include "effects/TMEffectSWSwing.h"
#include "entities/TMHuman.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"
#include "render/TMMesh.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/TMEffectSpark2.h"
#include "effects/tmclient_vfx_ffi.h"
#include <cstring>

static_assert(sizeof(RDLVERTEX) == sizeof(TmVfxFvf322Vertex), "RDLVERTEX must match 24-byte FVF-322 layout");

TMEffectSWSwing::TMEffectSWSwing()
    : TMEffect()
{
    m_dwOldTime = 0;
    m_dwOldMixTime = 0;
    m_dwStartTime = 0;
    m_pParentSkin = 0;
    m_pEnchant = 0;
    m_nOldIndex = 0;
    m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
    m_fEffectLength = 0.0;
    m_fWeaponLength = 0.0;
    m_cArmorClass = 0;
    m_cFireEffect = 0;
    m_cMagicWeapon = 0;
    m_bEnchant = 0;
    m_cAssert = 0;
    m_cGoldPiece = 0;
    m_cSForce = 0;
    m_cMixEffect = 0;
    m_nHandEffect = 0;
    m_dwR = 255;
    m_dwG = 255;
    m_dwB = 255;

    (void)sSwingScale;
    tmclient_vfx_init_sw_swing_vertices(reinterpret_cast<TmVfxFvf322Vertex*>(m_vertex), 32u);
    for (int i = 0; i < 48; ++i)
    {
        D3DXMatrixIdentity(&m_matCombine[i]);
        D3DXMatrixIdentity(&m_matTemp[i]);
        D3DXMatrixIdentity(&m_matRot[i]);
    }
    m_nNumTicks = 15;
    m_nCurrIndex = 0;
    m_dwSwingID = 0;
    m_dwSWTextureIndex = 221;
    m_bHide = 0;
    memset(m_dwIndices, 0, sizeof(m_dwIndices));
}

TMEffectSWSwing::~TMEffectSWSwing()
{
}

int TMEffectSWSwing::Render()
{
    if (!m_dwStartTime && !m_cSForce)
        return 1;
    if (!m_pParentSkin)
        return 0;
    if (!m_pParentSkin->m_pOwner)
        return 0;
    if (!m_pParentSkin->m_pOwner->m_bVisible)
        return 0;

    if (m_pParentSkin)
    {
        if (IsVisible() == 1)
        {
            g_pDevice->m_pd3dDevice->SetTransform(
               D3DTS_WORLD,
                &g_pDevice->m_matWorld);
            if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
            {
                g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
                g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
            }

            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
            g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
            g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

            g_pDevice->m_pd3dDevice->SetFVF(322);

            g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_dwSWTextureIndex, 5_sec));

            if (m_bDraw)
            {
                g_pDevice->m_pd3dDevice->DrawPrimitiveUP(
                    D3DPT_TRIANGLESTRIP,
                    30u,
                    m_vertex,
                    24u);
            }
               
            if (m_cSForce && !g_bHideEffect)
            {
                D3DXMATRIX matEffect;
                D3DXMATRIX matScale;
                D3DXMATRIX matTrans;
                D3DXMATRIX matRot;
                unsigned int dwServerTime = g_pTimerManager->GetServerTime();
                float fTerm = tmclient_vfx_compute_sforce_term(static_cast<int8_t>(m_cSForce), dwServerTime, m_dwStartTime);

                int nMeshIndex[3];
                int nTexIndex[3];
                unsigned int dwColorR[3];
                unsigned int dwColorG[3];
                unsigned int dwColorB[3];
                float fScale[3];
                float fTime[3];

                nMeshIndex[0] = 10;
                nMeshIndex[1] = 19;
                nMeshIndex[2] = 20;
                nTexIndex[0] = 55;
                nTexIndex[1] = 201;
                nTexIndex[2] = 201;
                dwColorR[0] = 51;
                dwColorR[1] = 51;
                dwColorR[2] = 0;
                dwColorG[0] = 34;
                dwColorG[1] = 51;
                dwColorG[2] = 51;
                dwColorB[0] = 68;
                dwColorB[1] = 136;
                dwColorB[2] = 136;
                fScale[0] = 0.2f;
                fScale[1] = 0.3f;
                fScale[2] = 0.3f;
                fTime[0] = 1000.0f;
                fTime[1] = 100.0f;
                fTime[2] = -100.0f;

                for (int i = 0; i < 3; ++i)
                {
                    switch (m_cSForce)
                    {
                    case 2:
                        D3DXMatrixScaling(
                            &matScale,
                            fScale[i] * 0.4f,
                            fScale[i] * 0.4f,
                            m_fEffectLength * 1.4f);
                        break;
                    case 3:
                        D3DXMatrixScaling(&matScale, fScale[i], fScale[i], m_fEffectLength * 8.5f);
                        break;
                    case 4:
                        D3DXMatrixScaling(&matScale, fScale[i], fScale[i], m_fEffectLength * 1.5f);
                        break;
                    case 5:
                        D3DXMatrixScaling(&matScale, fScale[i], fScale[i], 0.5f);
                        break;
                    default:
                        D3DXMatrixScaling(
                            &matScale,
                            fScale[i] * 0.4f,
                            fScale[i] * 0.4f,
                            m_fEffectLength * 1.5f);
                        break;
                    }

                    D3DXMatrixIdentity(&matEffect);
                    D3DXMatrixRotationZ(&matEffect, (float)(g_pTimerManager->GetServerTime() % 6280) / fTime[i]);

                    if (m_cSForce == 2 || m_cSForce == 3 || m_cSForce == 5)
                    {
                        D3DXMatrixRotationY(&matRot, 4.712389f);
                        D3DXMatrixMultiply(&matScale, &matScale, &matRot);
                        D3DXMatrixMultiply(&matScale, &matScale, &m_matEffect);
                        D3DXMatrixMultiply(&matEffect, &matEffect, &matScale);
                    }
                    else
                    {
                        if (m_cSForce == 4)
                        {
                            D3DXMatrixRotationY(&matRot, (float)(g_pTimerManager->GetServerTime() % 6280) / fTime[2]);
                            D3DXMatrixMultiply(&matScale, &matScale, &matRot);
                        }
                        D3DXMatrixMultiply(&matScale, &matScale, &m_matEffect);
                        D3DXMatrixMultiply(&matEffect, &matEffect, &matScale);
                    }

                    g_pDevice->m_pd3dDevice->SetTransform(
                        D3DTS_WORLD,
                        &matScale);

                    TMMesh *pMesh = g_pMeshManager->GetCommonMesh(nMeshIndex[i], 1, 3_min);

                    if (pMesh)
                    {
                        uint32_t packedDiffuse = tmclient_vfx_pack_argb_f32(
                            0.0f,
                            static_cast<float>(dwColorR[i]) * fTerm,
                            static_cast<float>(dwColorG[i]) * fTerm,
                            static_cast<float>(dwColorB[i]) * fTerm);

                        if (i > 1)
                            pMesh->m_nTextureIndex[0] = nTexIndex[i];

                        D3DVERTEXBUFFER_DESC vDesc;
                        pMesh->m_pVB->GetDesc(&vDesc);

                        RDLVERTEX* pVertex;
                        pMesh->m_pVB->Lock(0, 0, (void**)&pVertex, 0);
                        int nCount = vDesc.Size / 24;
                        for (int j = 0; j < nCount; ++j)
                            pVertex[j].diffuse = packedDiffuse;

                        pMesh->m_pVB->Unlock();
                        pMesh->Render(0, 0);
                    }
                }               
            }

            g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
            g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
            if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
                g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
        }
    }

    return 1;
}

int TMEffectSWSwing::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();

    if (!m_pParentSkin)
        return 0;
    if (!m_pParentSkin->m_pOwner)
        return 0;
    if (!m_pParentSkin->m_pOwner->m_bVisible)
        return 0;

    D3DXVECTOR4 vecStartOut;
    D3DXVECTOR3 vecStartIn{ 0.0f, 0.0f, 0.0f };
    D3DXVECTOR3 vecIn{ 0.0f, 0.0f, m_fEffectLength * 1.5f };

    D3DXVec3Transform(&vecStartOut, &vecStartIn, &m_matEffect);

    m_vertex[0].position = TMVector3(vecStartOut.x, vecStartOut.y, vecStartOut.z);
    m_vecPosition = m_vertex[0].position;

    if (m_nHandEffect == 1 && !g_bHideEffect)
    {
        if (dwServerTime - m_dwOldTime > 100 && !g_bHideEffect)
        {
            float fRand = (float)(rand() % 5);
           
            TMEffectBillBoard* pFire = new TMEffectBillBoard(11,
                1000,
                (float)(0.3f * fRand) + 0.1f,
                0.15f * fRand,
                (float)(0.3f * fRand) + 0.1f,
                0.0f,
                8,
                80);

            if (pFire)
            {
                pFire->SetColor(0xFF111105);
                pFire->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pFire->m_nFade = 1;

                pFire->m_vecPosition = m_vertex[0].position;
                g_pCurrentScene->m_pEffectContainer->AddChild(pFire);
            }
        }
    }
    else if (m_nHandEffect == 4 && !g_bHideEffect && dwServerTime - m_dwOldTime > 30)
    {
        D3DXVec3Transform(&vecStartOut, &vecIn, &m_matEffect);
        if (!g_bHideEffect)
        {
            float fRand = (float)(rand() % 5);

            TMEffectBillBoard* pChild = new TMEffectBillBoard(
                11,
                1000,
                (float)(0.1f * fRand) + 0.8f,
                (float)(0.2f * fRand) + 0.8f,
                (float)(0.1f * fRand) + 0.8f,
                0.0f,
                8,
                80);

            if (pChild)
            {
                pChild->SetColor(0xFF0055FF);
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_nFade = 0;

                pChild->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
                g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
            }
        }
        m_dwOldTime = dwServerTime;
    }
    if (m_cFireEffect == 1 && !g_bHideEffect)
    {
        D3DXVec3Transform(&vecStartOut, &vecIn, &m_matEffect);
        if (!g_bHideEffect)
        {
            float fRand = (float)(rand() % 5);

            TMEffectBillBoard* pChild = new TMEffectBillBoard(
                11,
                1000,
                (float)(0.1f * fRand) + 0.8f,
                (float)(0.2f * fRand) + 0.8f,
                (float)(0.1f * fRand) + 0.8f,
                0.0,
                8,
                80);

            if (pChild)
            {
                pChild->SetColor(0xFF0055FF);
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_nFade = 0;

                pChild->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
                g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
            }
        }
    }
    if (m_cAssert == 1 && !g_bHideEffect && !g_bHideSkillBuffEffect2 && dwServerTime - m_dwOldTime > 50)
    {
        float fRand = (float)(rand() % 5);

        TMEffectBillBoard* pChild = new TMEffectBillBoard(56, 500, 0.3f, 0.3f, 0.3f, 0.002f, 1, 80);

        if (pChild)
        {
            pChild->SetColor(0xFF550000);
            pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pChild->m_nFade = 1;

            pChild->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
            g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
        }

        TMEffectBillBoard* pFire2 = new TMEffectBillBoard(60,
            500,
            (float)(fRand * 0.01f) + 0.6f,
            (float)(fRand * 0.01f) + 0.3f,
            (float)(fRand * 0.01f) + 0.6f,
            0.0005f,
            1,
            80);

        if (pFire2)
        {
            pFire2->SetColor(0xFF553333);
            pFire2->m_fAxisAngle = (float)(3.1415927f * fRand) / 3.0f;
            pFire2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pFire2->m_nFade = 1;

            pFire2->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
            g_pCurrentScene->m_pEffectContainer->AddChild(pFire2);
        }

        m_dwOldTime = dwServerTime;
    }
    if (m_cMagicWeapon == 1 && !g_bHideEffect && dwServerTime - m_dwOldTime > 150)
    {
        for (int j = 0; j < 3; ++j)
        {
            float fUnit = m_fWeaponLength / 10.0f;

            D3DXVECTOR3 vecWeapon{ 0.0, 0.0, m_fWeaponLength - (float)((float)(rand() % 10) * fUnit) };
            D3DXVec3Transform(&vecStartOut, &vecWeapon, &m_matEffect);

            float fRand = (float)(rand() % 60);            
            TMEffectBillBoard* pChild = new TMEffectBillBoard(56,
                500,
                (float)(fRand * 0.01f) + 0.2f,
                (float)(fRand * 0.01f) + 0.2f,
                (float)(fRand * 0.01f) + 0.2f,
                0.0005f,
                1,
                80);

            if (pChild)
            {
                pChild->SetColor(0xFF333355);
                pChild->m_fAxisAngle = (float)(3.1415927f * fRand) / 3.0f;
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_nFade = 1;

                pChild->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y, vecStartOut.z);
                g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
            }
        }
        m_dwOldTime = dwServerTime;
    }
    if (m_cArmorClass == 1 && !g_bHideEffect && dwServerTime - m_dwOldTime > 100)
    {
        for (int k = 0; k < 1; ++k)
        {
            float fUnit = m_fWeaponLength / 10.0f;

            D3DXVECTOR3 vecWeapon{ 0.0, 0.0, m_fWeaponLength - (float)((float)(rand() % 10) * fUnit) };
            D3DXVec3Transform(&vecStartOut, &vecWeapon, &m_matEffect);

            float fRand = (float)(rand() % 5);
            TMEffectBillBoard* pChild = new TMEffectBillBoard(
                101,
                500,
                0.12f - (float)((float)k * 0.01f),
                0.2f - (float)((float)k * 0.01f),
                0.2f - (float)((float)k * 0.01f),
                0.002f,
                8,
                80);

            if (pChild)
            {
                pChild->SetColor(0xFF5500FF);
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_nFade = 1;

                pChild->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
                g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
            }

            TMEffectBillBoard* pChild2 = new TMEffectBillBoard(101,
                500,
                (float)(fRand * 0.009f) + 0.1f,
                (float)(fRand * 0.009f) + 0.1f,
                (float)(fRand * 0.009f) + 0.1f,
                0.0005f,
                8,
                80);

            if (pChild2)
            {
                pChild2->SetColor(0xFFFFFFFF);
                pChild2->m_fAxisAngle = (float)(3.1415927f * fRand) / 3.0f;
                pChild2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild2->m_nFade = 1;

                pChild2->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
                g_pCurrentScene->m_pEffectContainer->AddChild(pChild2);
            }
        }
        m_dwOldTime = dwServerTime;
    }
    if (m_bEnchant)
    {
        if (!g_bHideEffect)
        {
            int nRand = rand() % 5;

            TMEffectBillBoard* mpBill = new TMEffectBillBoard(
                0,
                1500,
                (float)((float)nRand * 0.01f) + 0.02f,
                (float)((float)nRand * 0.05f) + 0.02f,
                (float)((float)nRand * 0.01f) + 0.02f,
                0.00009f,
                1,
                80);

            if (mpBill)
            {
                mpBill->m_vecPosition = TMVector3(((float)(rand() % 10 - 5) * 0.02f) + vecStartOut.x, vecStartOut.y, 
                    (float)((float)(rand() % 10 - 5) * 0.02f) + vecStartOut.z);
                mpBill->m_vecStartPos = mpBill->m_vecPosition;

                mpBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                mpBill->m_bStickGround = 0;
                mpBill->m_nParticleType = 1;
                mpBill->m_fParticleV = 1.0f;
                mpBill->SetColor(0xFF55AAFF);
                g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
            }
        }

        vecIn = D3DXVECTOR3(0.0f, 0.0f, m_fEffectLength);
        D3DXVec3Transform(&vecStartOut, &vecStartIn, &m_matEffect);

        if (!m_pEnchant)
        {
            m_pEnchant = new TMEffectBillBoard(56, 0, 1.0f, 1.0f, 1.0f, 0.0f, 1, 80);

            if (m_pEnchant)
            {
                m_pEnchant->SetColor(0xFF55AAFF);
                m_pEnchant->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                m_pEnchant->m_nFade = 0;

                m_pEnchant->m_vecPosition = TMVector3(vecStartOut.x, vecStartOut.y + 0.2f, vecStartOut.z);
                g_pCurrentScene->m_pEffectContainer->AddChild(m_pEnchant);
            }
        }
    }
    else if (m_pEnchant)
    {
        g_pObjectManager->DeleteObject(m_pEnchant);
        m_pEnchant = 0;
    }

    if (m_cGoldPiece == 1 && !g_bHideEffect)
    {
        float fRand = (float)(rand() % 5);
        TMEffectBillBoard* pChild = new TMEffectBillBoard(
            0,
            1500,
            (float)(fRand * 0.01f) + 0.01f,
            (float)(fRand * 0.03f) + 0.01f,
            (float)(fRand * 0.01f) + 0.01f,
            0.0001f,
            1,
            80);

        if (pChild)
        {
            pChild->m_vecPosition = TMVector3(((float)(rand() % 10 - 5) * 0.02f) + vecStartOut.x, vecStartOut.y,
                (float)((float)(rand() % 10 - 5) * 0.02f) + vecStartOut.z);

            pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            pChild->m_bStickGround = 0;
            pChild->m_nParticleType = 1;
            pChild->m_fParticleV = -1.0f;
            pChild->SetColor(0xFFFFFF55);
            g_pCurrentScene->m_pEffectContainer->AddChild(pChild);
        }
    }

    if (m_dwStartTime)
    {
        if (m_bHide)
            return 1;

        if (!m_pParentSkin)
            return 1;

        TmVfxSwSwingStepInput swingIn{};
        swingIn.server_time = dwServerTime;
        swingIn.start_time = m_dwStartTime;
        swingIn.parent_fps = m_pParentSkin->m_dwFPS;
        swingIn.num_ticks = m_nNumTicks;
        swingIn.weapon_type = m_nWeaponType;
        swingIn.effect_length = m_fEffectLength;
        swingIn.tint_r = m_dwR;
        swingIn.tint_g = m_dwG;
        swingIn.tint_b = m_dwB;
        std::memcpy(swingIn.mat_effect, &m_matEffect, sizeof(swingIn.mat_effect));
        std::memcpy(swingIn.mat_effect_mat, &m_matEffectMat, sizeof(swingIn.mat_effect_mat));
        std::memcpy(swingIn.mat_effect_combine, &m_matEffectCombine, sizeof(swingIn.mat_effect_combine));

        TmVfxSwSwingStepOutput swingOut{};
        tmclient_vfx_step_sw_swing(
            &swingIn,
            reinterpret_cast<const float*>(m_matRot),
            48u * 16u,
            reinterpret_cast<TmVfxFvf322Vertex*>(m_vertex),
            32u,
            &swingOut);

        if (swingOut.expired)
        {
            m_dwStartTime = 0;
            if (m_nHandEffect == 4)
                m_nHandEffect = 0;
            if (m_cSForce)
                m_cSForce = 0;

            return 1;
        }

        if (swingOut.write_combine && swingOut.combine_index < 48u)
            m_matCombine[swingOut.combine_index] = m_matEffectCombine;

        m_bDraw = swingOut.draw;

        if (swingOut.vertices_updated && !g_bHideEffect && dwServerTime - m_dwOldMixTime > 0x64u)
        {
            uint32_t dwCol = 0;
            if (tmclient_vfx_resolve_sw_mix_color(static_cast<uint8_t>(m_cMixEffect), &dwCol))
            {
                TMEffectSpark2* pMixEffect{};
                if (m_pParentSkin->m_pOwner)
                {
                    if (m_cSForce != 2 && m_cSForce != 4)
                    {
                        pMixEffect = new TMEffectSpark2(
                            m_pParentSkin->m_pOwner,
                            m_dwSwingID,
                            0.0f,
                            m_fEffectLength,
                            dwCol,
                            dwCol,
                            0.30000001f);
                    }
                    else
                    {
                        pMixEffect = new TMEffectSpark2(
                            m_pParentSkin->m_pOwner,
                            m_dwSwingID,
                            m_fEffectLength,
                            m_fEffectLength,
                            dwCol,
                            dwCol,
                            0.30000001f);
                    }

                    if (pMixEffect)
                    {
                        pMixEffect->m_fRange = 0.13f;
                        g_pCurrentScene->m_pEffectContainer->AddChild(static_cast<TreeNode*>(pMixEffect));
                    }
                }
                m_dwOldMixTime = dwServerTime;
            }
        }

        if (swingOut.reset_history)
        {
            for (int i = 0; i < 48; ++i)
            {
                D3DXMatrixIdentity(&m_matCombine[i]);
                D3DXMatrixIdentity(&m_matTemp[i]);
                D3DXMatrixIdentity(&m_matRot[i]);
            }
        }
        return 1;
    }
    else
    {
        if (m_nHandEffect == 4)
            m_nHandEffect = 0;
        return 1;
    }

	return 0;
}

void TMEffectSWSwing::SetColor(unsigned int dwColor)
{
    m_dwR = ((unsigned int)0x0FF0000 & dwColor) >> 16;
    m_dwG = (dwColor & 0xFF00) >> 8;
    m_dwB = (unsigned char)dwColor;
}
