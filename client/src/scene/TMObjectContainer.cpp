#include "core/pch.h"
#include "scene/TMObjectContainer.h"
#include "world/tmclient_world_env_ffi.h"
#include "world/TMGround.h"
#include "core/TMGlobal.h"
#include "scene/TMObject.h"
#include "render/TMLight.h"
#include "effects/TMEffectBillBoard.h"
#include "common/Structures.h"
#include "world/TMSea.h"
#include "entities/TMButterFly.h"
#include "entities/TMFish.h"
#include "entities/TMLeaf.h"
#include "world/TMTree.h"
#include "world/TMShip.h"
#include "entities/TMFloat.h"
#include "world/TMHouse.h"
#include "entities/TMShade.h"
#include "effects/TMEffectMesh.h"
#include "scene/TMFieldScene.h"
#include "scene/TMScene.h"
#include "entities/TMDust.h"
#include "entities/TMDrop.h"
#include "entities/TMBike.h"
#include "core/TMLog.h"
#include <vector>

TMObjectContainer::TMObjectContainer(TMGround* pGround)
    : TreeNode(0)
{
    m_nObjectIndex = 0;
    m_nLightIndex = 0;
    m_pGround = pGround;

    m_pGroundEffectContainer = new TreeNode(0);

    for (int i = 0; i < MAX_OBJECT_LIST; ++i)
        m_pObjectList[i] = nullptr;

    for (int i = 0; i < MAX_LIGHT_CONTAINER; ++i)
        m_pLightContainer[i] = nullptr;

    AddChild(m_pGroundEffectContainer);
}

TMObjectContainer::~TMObjectContainer()
{
    for (int i = 0; i < MAX_LIGHT_CONTAINER; ++i)
    {
        SAFE_DELETE(m_pLightContainer[i]);
    }
}

int TMObjectContainer::Load(const char* szFileName)
{
    float offsetX = 0.0f;
    float offsetY = 0.0f;

    if (m_pGround != nullptr)
    {
        offsetX = static_cast<float>(m_pGround->m_vecOffsetIndex.x << 6) * 2.0f;
        offsetY = static_cast<float>(m_pGround->m_vecOffsetIndex.y << 6) * 2.0f;
    }

    const int handle = _open(szFileName, _O_BINARY);
    if (handle == -1)
        return 0;

    const long fileLen = _filelength(handle);
    if (fileLen < 0)
    {
        _close(handle);
        return 0;
    }

    std::vector<uint8_t> raw(static_cast<size_t>(fileLen));
    if (fileLen > 0)
    {
        const int nRead = _read(handle, raw.data(), static_cast<unsigned int>(fileLen));
        raw.resize(nRead > 0 ? static_cast<size_t>(nRead) : 0u);
    }
    _close(handle);

    std::vector<TmFieldObjectRecordC> records(MAX_OBJECT_LIST);
    int32_t nCheckSum = 0;
    const int32_t parsedCount = tmclient_world_parse_field_objects(
        raw.empty() ? nullptr : raw.data(),
        raw.size(),
        offsetX,
        offsetY,
        records.data(),
        MAX_OBJECT_LIST,
        &nCheckSum);
    if (parsedCount < 0)
        return 0;

    for (m_nObjectIndex = 0; m_nObjectIndex < parsedCount; ++m_nObjectIndex)
    {
        const TmFieldObjectRecordC& rec = records[static_cast<size_t>(m_nObjectIndex)];
        const unsigned int dwObjType = rec.obj_type;
        const TMVector2 vecPosition(rec.pos_x, rec.pos_y);
        const float worldX = rec.world_x;
        const float worldY = rec.world_y;
        const float fHeight = rec.height;
        const float fAngle = rec.angle;
        const int nTextureSetIndex = rec.texture_set_index;
        const int nMaskIndex = rec.mask_index;
        const float fScaleH = rec.scale_h;
        const float fScaleV = rec.scale_v;
        const unsigned int Key = rec.spatial_key;

        if (dwObjType == 2)
        {
            TMGround* pGround = m_pGround;
            if (pGround != nullptr && pGround->m_nSeaIndex < 10)
            {
                pGround->m_pSeaList[pGround->m_nSeaIndex] = new TMSea();
                if (pGround->m_pSeaList[pGround->m_nSeaIndex] != nullptr)
                {
                    if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD &&
                        (static_cast<int>(worldX) >> 7) > 26 &&
                        (static_cast<int>(worldX) >> 7) < 31 &&
                        (static_cast<int>(worldY) >> 7) > 20 &&
                        (static_cast<int>(worldY) >> 7) < 25)
                    {
                        pGround->m_pSeaList[pGround->m_nSeaIndex]->m_bAlpha = 0;
                    }

                    pGround->m_pSeaList[pGround->m_nSeaIndex]->m_nTextureSetIndex = nTextureSetIndex;
                    pGround->m_pSeaList[pGround->m_nSeaIndex]->m_dwObjType = dwObjType;
                    pGround->m_pSeaList[pGround->m_nSeaIndex]->m_nMaskIndex = nMaskIndex;
                    pGround->m_pSeaList[pGround->m_nSeaIndex]->InitObject();
                    pGround->m_pSeaList[pGround->m_nSeaIndex]->InitAngle(0.0f, fAngle, 0.0f);
                    pGround->m_pSeaList[pGround->m_nSeaIndex]->InitPosition(worldX, fHeight, worldY);

                    AddChild(pGround->m_pSeaList[pGround->m_nSeaIndex]);
                }
                ++pGround->m_nSeaIndex;
            }
            continue;
        }
        if (dwObjType == 343 || dwObjType == 4 || dwObjType == 6 || dwObjType == 7)
        {
            const char flyType = (dwObjType == 343) ? 0 : (dwObjType == 4) ? 1 : (dwObjType == 6) ? 3 : 2;
            for (int nFly = 0; nFly < 5; ++nFly)
            {
                TMButterFly* pFly = new TMButterFly(dwObjType, flyType, nullptr);
                if (pFly != nullptr)
                {
                    pFly->InitObject();
                    const float yaw = (dwObjType == 7)
                        ? -D3DXToRadian(90)
                        : (static_cast<float>(rand() % 4) * D3DXToRadian(180) / 12.0f);
                    pFly->InitAngle(0.0f, yaw, 0.0f);
                    pFly->InitPosition(
                        worldX + (static_cast<float>(rand() % 5) * 0.1f),
                        (static_cast<float>(rand() % 10) * 0.2f) + fHeight,
                        worldY + (static_cast<float>(rand() % 5) * 0.1f));

                    if (dwObjType == 6)
                    {
                        pFly->m_fParticleH *= 0.5f;
                        pFly->m_fParticleV *= 0.5f;
                        pFly->m_fCircleSpeed = static_cast<float>(nFly) + 8.0f;
                    }
                    else if (dwObjType == 7)
                    {
                        pFly->m_dwStartTime = static_cast<unsigned int>(200 * nFly);
                        pFly->m_fParticleH = 5.0f;
                        pFly->m_fParticleV = 5.0f;
                        pFly->m_fCircleSpeed = static_cast<float>(nFly) + 8.0f;
                    }
                    AddChildWithKey(pFly, Key);
                }
            }
            continue;
        }
        if (dwObjType == 344 || dwObjType == 12)
        {
            const char fishType = (dwObjType == 344) ? 0 : 3;
            for (int nFish = 0; nFish < 5; ++nFish)
            {
                TMFish* pFish = new TMFish(dwObjType, fishType);
                if (pFish != nullptr)
                {
                    pFish->InitObject();
                    pFish->InitPosition(
                        worldX + (static_cast<float>(rand() % 5) * 0.05f),
                        (static_cast<float>(rand() % 10) * 0.02f) + fHeight,
                        worldY + (static_cast<float>(rand() % 5) * 0.05f));
                    AddChildWithKey(pFish, Key);
                }
            }
            continue;
        }
        if (dwObjType >= 311 && dwObjType <= 322)
        {
            TMLeaf* pLeaf = new TMLeaf(dwObjType);
            if (pLeaf != nullptr)
            {
                if (dwObjType - 311 >= 6)
                {
                    pLeaf->m_stLookInfo.Mesh0 = 2;
                    pLeaf->m_stLookInfo.Skin0 = static_cast<unsigned char>(dwObjType - 57);
                }
                else
                {
                    pLeaf->m_stLookInfo.Mesh0 = 0;
                    if ((static_cast<int>(worldX) >> 7) > 26 &&
                        (static_cast<int>(worldX) >> 7) < 31 &&
                        (static_cast<int>(worldY) >> 7) > 20 &&
                        (static_cast<int>(worldY) >> 7) < 25)
                    {
                        pLeaf->m_stLookInfo.Skin0 = 9;
                    }
                    else
                    {
                        pLeaf->m_stLookInfo.Skin0 = static_cast<unsigned char>(dwObjType - 55);
                    }
                }

                if (m_pGround != nullptr)
                {
                    m_pGround->m_pVAttrData[rec.vattr_y[0]][rec.vattr_x[0]] = 1;
                    m_pGround->m_pVAttrData[rec.vattr_y[1]][rec.vattr_x[0]] = 1;
                    m_pGround->m_pVAttrData[rec.vattr_y[0]][rec.vattr_x[1]] = 1;
                    m_pGround->m_pVAttrData[rec.vattr_y[1]][rec.vattr_x[1]] = 1;
                }

                pLeaf->m_dwObjType = dwObjType;
                pLeaf->m_nTextureSetIndex = nTextureSetIndex;
                pLeaf->m_nMaskIndex = nMaskIndex;
                pLeaf->InitObject();
                pLeaf->InitAngle(0.0f, fAngle, 0.0f);
                pLeaf->InitPosition(worldX, fHeight, worldY);
                if (dwObjType == 312 && m_pGround != nullptr &&
                    m_pGround->m_vecOffsetIndex.x == 28 && m_pGround->m_vecOffsetIndex.y == 24)
                {
                    m_pGroundEffectContainer->AddChild(pLeaf);
                }
                else
                {
                    m_pGroundEffectContainer->AddChildWithKey(pLeaf, Key);
                }
            }
            continue;
        }
        if (rec.is_tree != 0)
            m_pObjectList[m_nObjectIndex] = new TMTree(dwObjType);
        else if (dwObjType >= 487 && dwObjType <= 489)
            m_pObjectList[m_nObjectIndex] = new TMShip(dwObjType);
        else if (dwObjType == 3 || dwObjType == 5)
            m_pObjectList[m_nObjectIndex] = new TMFloat(dwObjType);
        else if (rec.house_type >= 0)
            m_pObjectList[m_nObjectIndex] = new TMHouse(static_cast<char>(rec.house_type));
        else if (dwObjType == 121)
            continue;
        else if (dwObjType >= 501 && dwObjType < 506)
        {
            TMEffectBillBoard* pEffect = nullptr;
            TMEffectBillBoard* pEffect2 = nullptr;
            TMEffectBillBoard* pEffect3 = nullptr;
            switch (dwObjType)
            {
            case 501:
                pEffect = new TMEffectBillBoard(11, 0, fScaleH, fScaleV, fScaleH, 0.0f, 8, 80);
                if (pEffect)
                {
                    pEffect->SetColor(0xEEEECC00);
                    pEffect->m_nFade = 0;
                }
                pEffect2 = new TMEffectBillBoard(2, 0, fScaleH * 2.8f, fScaleV * 2.8f, fScaleH * 2.8f, 0.0f, 1, 80);
                if (pEffect2)
                {
                    pEffect2->m_nFade = 0;
                    pEffect2->SetColor(0x55553300);
                    pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect2->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                    m_pGroundEffectContainer->AddChildWithKey(pEffect2, Key);
                }
                break;
            case 502:
                pEffect = new TMEffectBillBoard(61, 0, fScaleH, fScaleV, fScaleH, 0.0f, 6, 80);
                if (pEffect)
                    pEffect->m_nFade = 0;
                pEffect2 = new TMEffectBillBoard(2, 0, fScaleH * 2.8f, fScaleV * 2.8f, fScaleH * 2.8f, 0.0f, 1, 80);
                if (pEffect2)
                {
                    pEffect2->m_nFade = 0;
                    pEffect2->SetColor(0x55553300);
                    pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect2->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                    m_pGroundEffectContainer->AddChildWithKey(pEffect2, Key);
                }
                break;
            case 503:
                pEffect = new TMEffectBillBoard(101, 0, fScaleH, fScaleV, fScaleH, 0.0f, 8, 80);
                if (pEffect)
                {
                    pEffect->SetColor(0xFF5500FF);
                    pEffect->m_nFade = 0;
                }
                pEffect2 = new TMEffectBillBoard(101, 0, fScaleH * 0.5f, fScaleV * 0.5f, fScaleH * 0.5f, 0.0f, 8, 80);
                if (pEffect2)
                {
                    pEffect2->m_nFade = 0;
                    pEffect2->SetColor(0xFFFFFFFF);
                    pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect2->m_vecPosition = TMVector3(worldX, fHeight - (fScaleV * 0.2f), worldY);
                    m_pGroundEffectContainer->AddChildWithKey(pEffect2, Key);
                }
                pEffect3 = new TMEffectBillBoard(2, 0, fScaleH * 2.8f, fScaleV * 2.8f, fScaleH * 2.8f, 0.0f, 1, 80);
                if (pEffect3)
                {
                    pEffect3->m_nFade = 0;
                    pEffect3->SetColor(0xFF330055);
                    pEffect3->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect3->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                    m_pGroundEffectContainer->AddChildWithKey(pEffect3, Key);
                }
                break;
            case 504:
                pEffect = new TMEffectBillBoard(56, 0, fScaleH, fScaleV, fScaleH, 0.0f, 1, 80);
                if (pEffect)
                {
                    pEffect->m_nFade = 2;
                    pEffect->SetColor(0xFFFF0000);
                }
                break;
            case 505:
                pEffect = new TMEffectBillBoard(79, 0, fScaleH, fScaleV, fScaleH, 0.0f, 1, 80);
                if (pEffect)
                {
                    pEffect->m_nFade = 0;
                    pEffect->m_bLookCam = 0;
                    pEffect->m_fAxisAngle = fAngle;
                    pEffect->SetColor(0x33330000);
                }
                break;
            }

            if (pEffect)
            {
                pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pEffect->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                m_pGroundEffectContainer->AddChildWithKey(pEffect, Key);
            }

            const D3DCOLORVALUE gCol = g_pCurrentScene->GroundGetColor(TMVector2(worldX, worldY));
            uint32_t dwCol = 0;
            uint32_t dwShadeCol = 0;
            if (tmclient_world_blend_lamp_color(dwObjType, gCol.r, gCol.g, gCol.b, gCol.a, &dwCol, &dwShadeCol) == 1)
            {
                g_pCurrentScene->GroundSetColor(TMVector2(worldX, worldY), dwCol);
                const int nLightR = (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR) ? 9 : 5;
                TMShade* pLightShade = new TMShade(nLightR, 7, 1.0f);
                if (pLightShade)
                {
                    pLightShade->SetColor(dwShadeCol);
                    pLightShade->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pLightShade->SetPosition(TMVector2(worldX, worldY));
                    m_pGroundEffectContainer->AddChildWithKey(pLightShade, Key);
                }
            }
            continue;
        }
        else if (dwObjType == 506)
        {
            unsigned int dwLightColor = 0x44554444;
            const bool isBlueDungeonZone = g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD &&
                (static_cast<int>(worldX) >> 7) > 16 &&
                (static_cast<int>(worldX) >> 7) < 20 &&
                (static_cast<int>(worldY) >> 7) > 29;
            if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR)
                dwLightColor = 0xFF887777;
            else if (isBlueDungeonZone)
                dwLightColor = 0xFF222288;

            TMEffectMesh* pChild = new TMEffectMesh(dwObjType, dwLightColor, fAngle - 1.5707964f, 0);
            if (pChild)
            {
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_cShine = 1;
                pChild->m_dwCycleTime = (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR) ? 10000 : 5000;
                pChild->m_fScaleH = fScaleH;
                pChild->m_fScaleV = fScaleV;
                pChild->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR)
                    m_pGroundEffectContainer->AddChild(pChild);
                else
                    m_pGroundEffectContainer->AddChildWithKey(pChild, Key);
            }

            g_pCurrentScene->GroundSetColor(TMVector2(worldX, worldY), 0xFFFFDDDD);
            const int nGridNum = (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR) ? 5 : 3;
            TMShade* pShade = new TMShade(nGridNum, 118, 1.0f);
            if (pShade)
            {
                pShade->SetColor(isBlueDungeonZone ? 0xFF222288 : 0x88998888);
                pShade->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pShade->SetPosition(TMVector2(worldX, worldY));
                m_pGroundEffectContainer->AddChildWithKey(pShade, Key);
            }
            continue;
        }
        else if (dwObjType == 2035)
        {
            TMEffectBillBoard* pEffect1 = new TMEffectBillBoard(423, 0, 1.7f, 3.5999999f, 1.7f, 0.0f, 1, 80);
            if (pEffect1)
            {
                pEffect1->m_nFade = 0;
                pEffect1->SetColor(0xFFFFFFFF);
                pEffect1->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pEffect1->m_vecPosition = TMVector3(worldX, fHeight + 3.5699999f, worldY);
                pEffect1->m_nAnimationType = 1;
                m_pGroundEffectContainer->AddChildWithKey(pEffect1, Key);
            }

            TMEffectBillBoard* pEffect2 = new TMEffectBillBoard(424, 0, 1.0f, 1.0f, 1.0f, 0.0f, 1, 80);
            if (pEffect2)
            {
                pEffect2->m_nFade = 0;
                pEffect2->SetColor(0xFFFFFFFF);
                pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pEffect2->m_vecPosition = TMVector3(worldX, fHeight + 0.5f, worldY);
                pEffect2->m_nAnimationType = 1;
                m_pGroundEffectContainer->AddChildWithKey(pEffect2, Key);
            }

            if (worldX == 2366.5f && worldY == 3926.5f && g_pCurrentScene != nullptr)
            {
                auto* pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
                pScene->m_pKhepraPortalEff1 = pEffect1;
                pScene->m_pKhepraPortalEff2 = pEffect2;
            }

            m_pObjectList[m_nObjectIndex] = new TMObject();
        }
        else if (dwObjType >= 511 && dwObjType < 519)
        {
            if (m_nLightIndex < MAX_LIGHT_CONTAINER)
            {
                D3DCOLORVALUE colorValue{ 1.0f, 1.0f, 0.0f, 1.0f };
                if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR)
                {
                    if (TMLight::m_dwBaseLightIndex > 1 && TMLight::m_dwBaseLightIndex < 4)
                        colorValue = D3DCOLORVALUE{ 1.0f, 0.0f, 0.0f, 1.0f };
                    else if (TMLight::m_dwBaseLightIndex < 6)
                        colorValue = D3DCOLORVALUE{ 0.0f, 0.6f, 0.0f, 1.0f };
                }

                m_pLightContainer[m_nLightIndex] = new TMLight(colorValue, 1);
                m_pLightContainer[m_nLightIndex]->InitPosition(worldX, fHeight, worldY);

                if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR)
                    ++TMLight::m_dwBaseLightIndex;

                ++m_nLightIndex;
            }
            continue;
        }
        else if (dwObjType >= 520 && dwObjType <= 530)
        {
            TMEffectMesh* pChild = new TMEffectMesh(dwObjType, 0x223333u, fAngle - 1.5707964f, 0);
            if (pChild)
            {
                pChild->m_fScaleH = fScaleH;
                pChild->m_fScaleV = fScaleV;
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                m_pGroundEffectContainer->AddChildWithKey(pChild, Key);
            }
            continue;
        }
        else if (rec.companion_effect_type != 0)
        {
            TMEffectMesh* pChild = new TMEffectMesh(rec.companion_effect_type, 0x223333u, fAngle - 1.5707964f, 0);
            if (pChild)
            {
                pChild->m_fScaleH = 1.0f;
                pChild->m_fScaleV = 1.0f;
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                m_pGroundEffectContainer->AddChildWithKey(pChild, Key);
            }
            m_pObjectList[m_nObjectIndex] = new TMObject();
        }
        else if (dwObjType > 532 && dwObjType < 600)
        {
            m_pObjectList[m_nObjectIndex] = new TMObject();
        }
        else if (dwObjType == 531)
        {
            m_pObjectList[m_nObjectIndex] = new TMDust(fScaleV, 0);
        }
        else if (dwObjType == 532)
        {
            TMEffectMesh* pChild = new TMEffectMesh(dwObjType, 0xAAAAAAAA, fAngle - 1.5707964f, 0);
            if (pChild)
            {
                pChild->m_cShine = 1;
                pChild->m_cUScroll = 1;
                pChild->m_dwCycleTime = 5000;
                pChild->m_fScaleH = fScaleH;
                pChild->m_fScaleV = fScaleV;
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                pChild->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                m_pGroundEffectContainer->AddChildWithKey(pChild, Key);
            }
            continue;
        }
        else if (dwObjType == 8)
            m_pObjectList[m_nObjectIndex] = new TMDust(1.0f, 0);
        else if (dwObjType == 9)
            m_pObjectList[m_nObjectIndex] = new TMDust(1.0f, 2);
        else if (dwObjType == 10)
        {
            TMDrop* pDrop = new TMDrop(TMVector2(worldX, worldY));
            if (pDrop)
                m_pGroundEffectContainer->AddChildWithKey(pDrop, Key);
            continue;
        }
        else if (dwObjType == 13)
            m_pObjectList[m_nObjectIndex] = new TMDust(1.0f, 1);
        else if (dwObjType == 1549 || dwObjType == 1550 || dwObjType == 1551)
            m_pObjectList[m_nObjectIndex] = new TMBike();
        else if (dwObjType == 1980)
        {
            if (g_pCurrentScene != nullptr)
            {
                TMEffectMesh* pChild = new TMEffectMesh(dwObjType, 0xAAAAAAAA, fAngle - 1.5707964f, 0);
                if (pChild)
                {
                    pChild->m_fScaleH = 1.0f;
                    pChild->m_fScaleV = 1.0f;
                    pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pChild->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                    m_pGroundEffectContainer->AddChildWithKey(pChild, Key);
                }

                TMEffectMesh* pChild2 = new TMEffectMesh(dwObjType - 1, 0xAAAAAAAA, fAngle - 1.5707964f, 0);
                if (pChild2)
                {
                    pChild2->m_cShine = 1;
                    pChild2->m_cUScroll = 1;
                    pChild2->m_dwCycleTime = 5000;
                    pChild2->m_fScaleH = 0.98f;
                    pChild2->m_fScaleV = (fHeight / 15.4f) + 0.72000003f;
                    pChild2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pChild2->m_vecPosition = TMVector3(worldX + 4.5799999f, 0.3f, worldY + 4.5f);
                    m_pGroundEffectContainer->AddChildWithKey(pChild2, Key);
                }

                TMEffectMesh* pChild3 = new TMEffectMesh(dwObjType + 1, 0x88888888, fAngle - 1.5707964f, 0);
                if (pChild3)
                {
                    pChild3->m_fScaleH = 1.0f;
                    pChild3->m_fScaleV = 1.0f;
                    pChild3->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pChild3->m_vecPosition = TMVector3(worldX + 4.5799999f, 0.30000001f, worldY + 4.5f);
                    m_pGroundEffectContainer->AddChildWithKey(pChild3, Key);
                }
            }
            continue;
        }
        else if (dwObjType == 1846)
        {
            TMEffectMesh* pChild = new TMEffectMesh(dwObjType, 0xFFFFFFFF, fAngle - 1.5707964f, 0);
            if (pChild)
            {
                pChild->m_fScaleH = 1.0f;
                pChild->m_fScaleV = 1.0f;
                pChild->m_efAlphaType = EEFFECT_ALPHATYPE::EF_ALPHA;
                pChild->m_vecPosition = TMVector3(worldX, fHeight, worldY);
                m_pGroundEffectContainer->AddChildWithKey(pChild, Key);
            }

            for (int i = 0; i < 12; ++i)
            {
                const float theta = (static_cast<float>(i) * 3.1415927f * 2.0f) / 12.0f;
                const TMVector3 ringPos(worldX + 0.5f + (cosf(theta) * 3.0f), fHeight + 2.9000001f, worldY + (sinf(theta) * 3.0f));
                TMEffectBillBoard* pEffect = new TMEffectBillBoard(2, 0, 2.8f, 2.8f, 2.8f, 0.0f, 1, 80);
                if (pEffect)
                {
                    pEffect->m_nFade = 0;
                    pEffect->SetColor(0x55553300);
                    pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect->m_vecPosition = ringPos;
                    m_pGroundEffectContainer->AddChildWithKey(pEffect, Key);
                }

                TMEffectBillBoard* pEffect2 = new TMEffectBillBoard(11, 0, 1.0f, 1.0f, 1.0f, 0.0f, 8, 80);
                if (pEffect2)
                {
                    pEffect2->SetColor(0xEEEECC00);
                    pEffect2->m_nFade = 0;
                    pEffect2->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect2->m_vecPosition = ringPos;
                    m_pGroundEffectContainer->AddChildWithKey(pEffect2, Key);
                }
            }

            for (int i = 0; i < 8; ++i)
            {
                const float theta = (static_cast<float>(i) * 3.1415927f * 2.0f) / 8.0f;
                TMEffectBillBoard* pEffect = new TMEffectBillBoard(2, 0, 2.8f, 2.8f, 2.8f, 0.0f, 1, 80);
                if (pEffect)
                {
                    pEffect->m_nFade = 0;
                    pEffect->SetColor(0x55553300);
                    pEffect->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
                    pEffect->m_vecPosition =
                        TMVector3(worldX + 0.5f + (cosf(theta) * 2.25f), fHeight + 4.6500001f, worldY + (sinf(theta) * 2.25f));
                    m_pGroundEffectContainer->AddChildWithKey(pEffect, Key);
                }
            }
            continue;
        }
        else
        {
            m_pObjectList[m_nObjectIndex] = new TMObject();
        }

        if (rec.is_null_obj != 0)
            m_pObjectList[m_nObjectIndex]->m_bNullObj = 1;

        m_pObjectList[m_nObjectIndex]->m_dwObjType = dwObjType;
        m_pObjectList[m_nObjectIndex]->m_nTextureSetIndex = nTextureSetIndex;
        m_pObjectList[m_nObjectIndex]->m_nMaskIndex = nMaskIndex;

        if (rec.is_alpha != 0)
            m_pObjectList[m_nObjectIndex]->m_bAlphaObj = 1;

        m_pObjectList[m_nObjectIndex]->InitObject();
        m_pObjectList[m_nObjectIndex]->InitAngle(0.0f, fAngle, 0.0f);
        m_pObjectList[m_nObjectIndex]->InitPosition(worldX, fHeight, worldY);

        if (dwObjType == 2035 && worldX == 2366.5f && worldY == 3926.5f && g_pCurrentScene != nullptr)
        {
            auto* pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
            pScene->m_pKhepraPortal = m_pObjectList[m_nObjectIndex];
        }

        m_pObjectList[m_nObjectIndex]->RegisterMask(m_pGround, vecPosition.x, vecPosition.y);
        AddChildWithKey(m_pObjectList[m_nObjectIndex], Key);
    }

    if (g_pCurrentScene->GetSceneType() != ESCENE_TYPE::ESCENE_FIELD || m_pGround == nullptr)
        return 1;

    int32_t computedSum = 0;
    const int32_t cx = m_pGround->m_vecOffsetIndex.x;
    const int32_t cy = m_pGround->m_vecOffsetIndex.y;
    if (tmclient_world_verify_object_checksum(&TMGround::m_nCheckSum[0][0], cx, cy, nCheckSum, &computedSum) == 1)
        return 1;

    const int32_t expectedSum = (cx >= 0 && cx < 32 && cy >= 0 && cy < 32) ? TMGround::m_nCheckSum[cy + 32][cx] : 0;
    LOG_WRITELOG(
        "CheckSum Error | %d,%d  TMGround::m_nCheckSum=%d nCheckSum=%d\r\n",
        cx,
        cy,
        expectedSum,
        computedSum);

    if (!g_pCurrentScene->m_bCriticalError)
        g_pCurrentScene->LogMsgCriticalError(9, 0, 0, 0, 0);

    g_pCurrentScene->m_bCriticalError = 1;
    return 0;
}

int TMObjectContainer::Save(const char* szFileName)
{
    for (int i = 0; i < m_nObjectIndex; ++i)
    {
        int nMaxIndex = i;
        TMObject* pMax = m_pObjectList[i];

        for (int j = i + 1; j < m_nObjectIndex; ++j)
        {
            if (pMax && m_pObjectList[j] && pMax->m_vecPosition.y > m_pObjectList[j]->m_vecPosition.y)
            {
                pMax = m_pObjectList[j];
                nMaxIndex = j;
            }
        }

        m_pObjectList[nMaxIndex] = m_pObjectList[i];
        m_pObjectList[i] = pMax;
    }

    FILE* fp = nullptr;
    fopen_s(&fp, szFileName, "wb");

    if (fp == nullptr)
        return 0;

    for (int nIndex = 0; nIndex < m_nObjectIndex; ++nIndex)
        m_pObjectList[nIndex]->Save(fp);

    fclose(fp);
    return 1;
}

int TMObjectContainer::FrameMove(unsigned int dwServerTime)
{
    for (int i = 0; i < m_nLightIndex; ++i)
        m_pLightContainer[i]->FrameMove(dwServerTime);

    return 1;
}
