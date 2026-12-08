#include "core/pch.h"
#include "effects/TMEffectBillBoard.h"
#include "effects/TMEffectBillBoard2.h"
#include "ui/SControl.h"
#include "entities/TMItem.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "core/TMGlobal.h"
#include "scene/TMFieldScene.h"
#include "common/Basedef.h"
#include "scene/TMScene.h"
#include "ui/SControlContainer.h"
#include "render/TMCamera.h"
#include "render/TMMesh.h"
#include "common/Structures.h"

TMItem::TMItem()
    : TMObject()
{
    m_pEffectSpecial = nullptr;
    m_pNameLabel = nullptr;
    m_stItem = {};
    memset(m_pEffectBill, 0, sizeof(m_pEffectBill));
    m_stGuildMark.pGuildMark = nullptr;
    m_stGuildMark.nSubGuild = 0;
    m_stGuildMark.nGuildChannel = 0;
    m_stGuildMark.nGuild = -1;
    memset(m_stGuildMark.strMarkFileName, 0, sizeof(m_stGuildMark.strMarkFileName));
    m_stGuildMark.nMarkIndex = 0;
    m_stGuildMark.bHideGuildmark = 0;
    m_dwNameColor = 0;
    ++g_nItemCount;
}

TMItem::~TMItem()
{
    if (g_pCurrentScene
        && g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD
        && static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTargetItem == this)
    {
        static_cast<TMFieldScene*>(g_pCurrentScene)->m_pTargetItem = nullptr;
    }

    if (m_pNameLabel && g_pObjectManager)
        g_pObjectManager->DeleteObject(m_pNameLabel);
    m_pNameLabel = nullptr;

    if (m_pEffectSpecial && g_pObjectManager)
        g_pObjectManager->DeleteObject(m_pEffectSpecial);
    m_pEffectSpecial = nullptr;

    SAFE_DELETE(m_stGuildMark.pGuildMark);

    for (int i = 0; i < 28; ++i)
    {
        if (m_pEffectBill[i])
        {
            if (g_pObjectManager)
                g_pObjectManager->DeleteObject(m_pEffectBill[i]);
            m_pEffectBill[i] = nullptr;
        }
    }

    --g_nItemCount;
}

void TMItem::InitItem(STRUCT_ITEM stItem)
{
    m_dwID = static_cast<unsigned int>(-1);
    m_sMultiTexture = 0;
    m_sLegendType = 0;
    m_bMouseOver = 0;
    m_bHPotion = 0;
    m_nItemType = 0;
    m_stItem = stItem;

    if (tmclient_entities_is_valid_item_index(m_stItem.sIndex))
    {
        m_dwObjType = BASE_GetMeshIndex(m_stItem.sIndex);

        TmGroundItemClassifyInput clsIn{};
        clsIn.base_text_color = 0xFFAAAAFFu;
        clsIn.item_index = m_stItem.sIndex;
        clsIn.raw_sanc = static_cast<int16_t>(BASE_GetItemSanc(&stItem));
        clsIn.item_grade = g_pItemList[m_stItem.sIndex].nGrade;
        clsIn.item_unique = g_pItemList[m_stItem.sIndex].nUnique;
        clsIn.color_effect = static_cast<int16_t>(BASE_GetItemColorEffect(&stItem));
        clsIn.ten_color = static_cast<uint8_t>(BASE_GetItemTenColor(&stItem));

        TmGroundItemClassifyOutput clsOut{};
        tmclient_entities_classify_ground_item(&clsIn, &clsOut);

        m_sMultiTexture = clsOut.multi_texture;
        m_sLegendType = clsOut.legend_type;
        m_bBonusEffect = static_cast<int>(clsOut.bonus_effect);

        if (m_pNameLabel && g_pObjectManager)
            g_pObjectManager->DeleteObject(m_pNameLabel);
        m_pNameLabel = nullptr;

        if (g_pCurrentScene && g_pCurrentScene->m_pControlContainer)
        {
            m_pNameLabel = new SText(-1, "NoName", 0xFFAAAAFFu, 0.0f, 0.0f, 128.0f, 16.0f, 0, 0, 1, 1);
            if (m_pNameLabel)
            {
                m_pNameLabel->SetVisible(0);
                g_pCurrentScene->m_pControlContainer->AddItem(m_pNameLabel);
            }
        }

        if (m_pEffectSpecial && g_pObjectManager)
            g_pObjectManager->DeleteObject(m_pEffectSpecial);
        m_pEffectSpecial = nullptr;

        SAFE_DELETE(m_stGuildMark.pGuildMark);
        if (g_pCurrentScene && g_pCurrentScene->m_pControlContainer)
        {
            m_stGuildMark.pGuildMark = new SPanel(-2, 0.0f, 0.0f, 10.0f, 10.0f, 0x77777777u, RENDERCTRLTYPE::RENDER_IMAGE_STRETCH);
            if (m_stGuildMark.pGuildMark)
                g_pCurrentScene->m_pControlContainer->AddItem(m_stGuildMark.pGuildMark);
        }
    }
}

int TMItem::InitObject()
{
    m_nItemType = BASE_GetItemAbility(&m_stItem, 38);
    const unsigned int dwTextColor = BASE_GetItemColor(&m_stItem);
    const bool bValidIdx = tmclient_entities_is_valid_item_index(m_stItem.sIndex) != 0;

    TmGroundItemClassifyInput clsIn{};
    clsIn.base_text_color = dwTextColor;
    clsIn.item_index = m_stItem.sIndex;
    clsIn.raw_sanc = static_cast<int16_t>(BASE_GetItemSanc(&m_stItem));
    clsIn.item_grade = bValidIdx ? g_pItemList[m_stItem.sIndex].nGrade : 0;
    clsIn.item_unique = bValidIdx ? g_pItemList[m_stItem.sIndex].nUnique : 0;
    clsIn.color_effect = static_cast<int16_t>(BASE_GetItemColorEffect(&m_stItem));
    clsIn.item_type = static_cast<int16_t>(m_nItemType);
    clsIn.hp_ability = static_cast<int16_t>(BASE_GetItemAbility(&m_stItem, 4));
    clsIn.ten_color = static_cast<uint8_t>(BASE_GetItemTenColor(&m_stItem));
    clsIn.ab_coin_hi = static_cast<uint8_t>(BASE_GetItemAbility(&m_stItem, 36));
    clsIn.ab_coin_lo = static_cast<uint8_t>(BASE_GetItemAbility(&m_stItem, 37));
    clsIn.ab_guild_hi = static_cast<uint8_t>(BASE_GetItemAbility(&m_stItem, 56));
    clsIn.ab_guild_lo = static_cast<uint8_t>(BASE_GetItemAbility(&m_stItem, 57));

    TmGroundItemClassifyOutput clsOut{};
    tmclient_entities_classify_ground_item(&clsIn, &clsOut);

    if (clsOut.bonus_effect)
        m_bBonusEffect = 1;
    if (clsOut.is_hp_potion)
        m_bHPotion = 1;

    auto pFScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    const int usGuild = static_cast<int>(clsIn.ab_guild_lo) | (static_cast<int>(clsIn.ab_guild_hi) << 8);

    if (m_nItemType == 2)
    {
        char szValue[64]{};
        tmclient_entities_format_ground_coin_label(
            clsOut.coin_amount,
            reinterpret_cast<const uint8_t*>(g_pMessageStringTable[65]),
            reinterpret_cast<uint8_t*>(szValue),
            sizeof(szValue));
        if (m_pNameLabel)
            m_pNameLabel->SetText(szValue, 0);
    }
    else if (!usGuild)
    {
        char szStrName[128]{};
        if (bValidIdx)
            snprintf(szStrName, sizeof(szStrName), "%s", g_pItemList[m_stItem.sIndex].Name);
        if (m_pNameLabel)
        {
            m_pNameLabel->SetText(szStrName, 0);
            m_pNameLabel->SetTextColor(0xFFAAAAFFu);
        }
    }
    else
    {
        m_stGuildMark.nGuild = clsOut.guild_id;
        m_stGuildMark.nSubGuild = 0;
        m_stGuildMark.nGuildChannel = clsOut.guild_channel;
        m_stGuildMark.sGuildIndex = 1;
        if (pFScene)
            pFScene->Guildmark_Create(&m_stGuildMark);

        char szValue[64]{};
        if (bValidIdx)
            snprintf(szValue, sizeof(szValue), "%s", g_pItemList[m_stItem.sIndex].Name);
        if (m_pNameLabel)
        {
            m_pNameLabel->SetText(szValue, 0);
            m_pNameLabel->SetTextColor(clsOut.label_color_argb);
        }
    }

    if (m_pNameLabel && m_nItemType != 2 && !usGuild)
        m_pNameLabel->SetTextColor(clsOut.label_color_argb);
    else if (m_pNameLabel && clsOut.label_color_argb != dwTextColor && m_nItemType != 2)
        m_pNameLabel->SetTextColor(clsOut.label_color_argb);

    if (clsOut.has_special_billboard && pFScene != nullptr && pFScene->m_pEffectContainer != nullptr)
    {
        m_pEffectSpecial = new TMEffectBillBoard2(2, 0, 0.8f, 0.8f, 0.8f, 0.0f, 0);
        if (m_pEffectSpecial)
        {
            m_pEffectSpecial->m_pOwner = this;
            m_pEffectSpecial->m_bSlope = 1;
            m_pEffectSpecial->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            m_pEffectSpecial->m_nFade = 2;
            m_pEffectSpecial->m_fLocalHeight = clsOut.special_local_height;
            m_pEffectSpecial->m_vecScale.x = clsOut.special_scale;
            m_pEffectSpecial->m_vecScale.y = clsOut.special_scale;
            m_pEffectSpecial->m_vecScale.z = clsOut.special_scale;
            if (clsOut.use_wide_quad_5110)
            {
                m_pEffectSpecial->m_vertex[0].position = { -0.5f, 0.0f, -0.8f };
                m_pEffectSpecial->m_vertex[1].position = { 0.89999998f, 0.0f, -0.8f };
                m_pEffectSpecial->m_vertex[2].position = { 0.89999998f, 0.0f, 0.5f };
                m_pEffectSpecial->m_vertex[3].position = { -0.5f, 0.0f, 0.5f };
            }
            m_pEffectSpecial->SetColor(clsOut.special_color_argb);
            pFScene->m_pEffectContainer->AddChild(m_pEffectSpecial);
        }
    }

    if (m_stItem.sIndex == 1727)
    {
        for (int i = 0; i < 28; ++i)
        {
            if (m_pEffectBill[i])
            {
                if (g_pObjectManager)
                    g_pObjectManager->DeleteObject(m_pEffectBill[i]);
                m_pEffectBill[i] = nullptr;
            }
            m_pEffectBill[i] = new TMEffectBillBoard(56, 0, 1.5f, 1.5f, 1.5f, 0.0f, 1, 80);
            if (m_pEffectBill[i])
            {
                m_pEffectBill[i]->m_nFade = 2;
                if (i < 14)
                    m_pEffectBill[i]->SetColor(0xFFAAAA00);
                else if (i < 23)
                    m_pEffectBill[i]->SetColor(0xFF0088FF);
                else
                    m_pEffectBill[i]->SetColor(0xFFFF5500);

                m_pEffectBill[i]->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;

                if (pFScene && pFScene->m_pEffectContainer)
                    pFScene->m_pEffectContainer->AddChild(m_pEffectBill[i]);
            }
        }
    }

    if (m_pNameLabel && m_pNameLabel->m_GCText.pFont)
        m_dwNameColor = m_pNameLabel->m_GCText.pFont->m_dwColor;

    return TMObject::InitObject();
}

void TMItem::InitPosition(float fX, float fY, float fZ)
{
    TMObject::InitPosition(fX, fY, fZ);
    if (m_stItem.sIndex == 1727)
    {
        for (int i = 0; i < 28; ++i)
        {
            if (m_pEffectBill[i])
            {
                m_pEffectBill[i]->m_vecPosition.x = g_vecItemBillPos[i].x + m_vecPosition.x;
                m_pEffectBill[i]->m_vecPosition.y = g_vecItemBillPos[i].y + m_fHeight;
                m_pEffectBill[i]->m_vecPosition.z = g_vecItemBillPos[i].z + m_vecPosition.y;
            }
        }
    }
}

int TMItem::Render()
{
    if (m_dwObjType == static_cast<unsigned int>(-1))
        return 1;
    if (m_stItem.sIndex <= 0 || !tmclient_entities_is_valid_item_index(m_stItem.sIndex))
        return 1;
    if (IsVisible() != 1)
        return 1;

    const int nMeshIndex = g_pItemList[m_stItem.sIndex].nIndexMesh;
    TmGroundItemRenderInput renIn{};
    renIn.obj_type = m_dwObjType;
    renIn.mesh_index = nMeshIndex;
    renIn.texture_index = g_pItemList[m_stItem.sIndex].nIndexTexture;
    renIn.item_index = m_stItem.sIndex;
    renIn.item_type = static_cast<int16_t>(m_nItemType);
    renIn.multi_texture = m_sMultiTexture;
    renIn.legend_type = m_sLegendType;
    renIn.ability_38 = static_cast<int16_t>(BASE_GetItemAbility(&m_stItem, 38));
    renIn.mouse_over = static_cast<uint8_t>(m_bMouseOver != 0 ? 1 : 0);

    TmGroundItemRenderOutput renOut{};
    tmclient_entities_resolve_ground_item_render(&renIn, &renOut);

    if (!renOut.is_special_737_mesh)
    {
        if (m_sMultiTexture > 0 && !g_pDevice->m_bVoodoo)
        {
            m_Materials.Diffuse.r = m_Materials.Diffuse.r / 2.0f;
            m_Materials.Diffuse.g = m_Materials.Diffuse.g / 2.4f;
            m_Materials.Diffuse.b = m_Materials.Diffuse.b / 2.8f;
            m_Materials.Specular = m_Materials.Diffuse;
        }

        g_pDevice->m_pd3dDevice->SetMaterial(&m_Materials);
        auto pMesh = g_pMeshManager->GetCommonMesh(m_dwObjType, 0, 180000);
        if (pMesh)
        {
            const float fHeight = renOut.height_offset;
            const float fAxisAngle = renOut.axis_angle_rad;
            const int nIndexTexture = renOut.resolved_tex_index;

            if (renOut.use_multi_tex)
            {
                if (m_sLegendType == 4)
                {
                    g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(renOut.effect_tex_index, 5000));
                    g_pDevice->SetTextureStageState(1, D3DTSS_TEXCOORDINDEX, 1);
                    if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400)
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 4u);
                    }
                    else
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 5u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 4u);
                    }

                    pMesh->Render(m_vecPosition.x, m_fHeight + fHeight, m_vecPosition.y, m_fAngle, fAxisAngle, 0, 1, nIndexTexture);
                }
                else if (m_sLegendType > 4 && m_sLegendType <= 8)
                {
                    g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(renOut.effect_tex_index, 5000));
                    if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400)
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
                    }
                    else
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 0xBu);
                    }

                    pMesh->Render(m_vecPosition.x, m_fHeight + fHeight, m_vecPosition.y, m_fAngle, fAxisAngle, 0, 1, nIndexTexture);
                }
                else if (m_sLegendType >= 9 && m_sLegendType <= 12)
                {
                    g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(renOut.effect_tex_index, 5000));
                    if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400)
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
                    }
                    else
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 5u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 0xBu);
                    }

                    pMesh->Render(m_vecPosition.x, m_fHeight + fHeight, m_vecPosition.y, m_fAngle, fAxisAngle, 0, 1, nIndexTexture);
                }
                else if (m_sLegendType >= 116 && m_sLegendType <= 125 && m_sMultiTexture > 0)
                {
                    g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(renOut.effect_tex_index, 5000));
                    if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400 || g_pDevice->m_bTNT)
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
                    }
                    else
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLORARG2, 1u);
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 0x18u);
                        if (m_sLegendType == 120)
                            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 4u);
                        else if (m_sLegendType == 119)
                            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 8u);
                        else
                            g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 6u);
                    }

                    pMesh->Render(m_vecPosition.x, m_fHeight + fHeight, m_vecPosition.y, m_fAngle, fAxisAngle, 0, 1, nIndexTexture);
                }
                else
                {
                    g_pDevice->SetTexture(1, g_pTextureManager->GetEffectTexture(renOut.effect_tex_index, 5000));
                    g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
                    if (g_pDevice->m_bVoodoo || g_pDevice->m_bIntel || g_pDevice->m_bG400)
                    {
                        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
                    }
                    else
                    {
                        if (m_sMultiTexture < 7)
                            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                        else
                            g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 5u);
                        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 0xBu);
                    }

                    pMesh->Render(m_vecPosition.x, m_fHeight + fHeight, m_vecPosition.y, m_fAngle, fAxisAngle, 0, 1, nIndexTexture);
                }
                g_pDevice->SetTexture(1u, nullptr);
                g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
                g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
            }
            else
            {
                g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
                pMesh->Render(m_vecPosition.x, m_fHeight + fHeight, m_vecPosition.y, m_fAngle, fAxisAngle, 0, 0, nIndexTexture);
            }
        }
        return 1;
    }

    g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
    g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);

    auto pMesh = g_pMeshManager->GetCommonMesh(nMeshIndex, 1, 180000);
    if (pMesh)
    {
        D3DVERTEXBUFFER_DESC vDesc{};
        pMesh->m_pVB->GetDesc(&vDesc);
        RDLVERTEX* pVertex = nullptr;
        pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0);

        const int nCount = static_cast<int>(vDesc.Size / sizeof(RDLVERTEX));
        for (int i = 0; i < nCount; ++i)
            pVertex[i].diffuse = renOut.special_mesh_color;

        pMesh->m_pVB->Unlock();
        pMesh->m_nTextureIndex[0] = 204;
        pMesh->Render(m_vecPosition.x, m_fHeight, m_vecPosition.y, m_fAngle, 0, 0, 0, 0);
    }

    g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
    return 1;
}

int TMItem::IsMouseOver()
{
    if (!m_stItem.sIndex)
    {
        m_bMouseOver = 0;
        return 0;
    }
    if (m_dwObjType == 405)
    {
        m_bMouseOver = 0;
        return 0;
    }
    if (!g_pCurrentScene)
    {
        m_bMouseOver = 0;
        return 0;
    }

    D3DXVECTOR3 vPickRayDir;
    D3DXVECTOR3 vPickRayOrig;
    g_pDevice->GetPickRayVector(&vPickRayOrig, &vPickRayDir);

    auto pOldOverItem = g_pCurrentScene->m_pMouseOverItem;
    auto pFocusedObject = reinterpret_cast<TMObject*>(g_pCurrentScene->m_pMyHuman);

    TmGroundItemRenderInput renIn{};
    renIn.obj_type = m_dwObjType;
    renIn.item_index = m_stItem.sIndex;
    TmGroundItemRenderOutput renOut{};
    tmclient_entities_resolve_ground_item_render(&renIn, &renOut);

    bool bMouseOver = false;
    const float fRadius = renOut.pick_radius_xz;
    const float fRadius2 = renOut.pick_radius_y;

    D3DXVECTOR3 v0{ m_vecPosition.x - fRadius, m_fHeight + fRadius2, m_vecPosition.y };
    D3DXVECTOR3 v1{ m_vecPosition.x + fRadius, m_fHeight + fRadius2, m_vecPosition.y };
    D3DXVECTOR3 v2{ m_vecPosition.x - fRadius, m_fHeight, m_vecPosition.y };
    D3DXVECTOR3 v3{ m_vecPosition.x + fRadius, m_fHeight, m_vecPosition.y };

    if (D3DXIntersectTri(&v0, &v2, &v1, &vPickRayOrig, &vPickRayDir, 0, 0, 0) == 1)
    {
        if (!pFocusedObject)
            g_pCurrentScene->m_pMouseOverItem = this;
        bMouseOver = true;
    }
    if (!bMouseOver && D3DXIntersectTri(&v2, &v3, &v1, &vPickRayOrig, &vPickRayDir, 0, 0, 0) == 1)
    {
        if (!pFocusedObject)
            g_pCurrentScene->m_pMouseOverItem = this;
        bMouseOver = true;
    }

    v0 = { m_vecPosition.x, m_fHeight + fRadius2, m_vecPosition.y - fRadius };
    v1 = { m_vecPosition.x, m_fHeight + fRadius2, m_vecPosition.y + fRadius };
    v2 = { m_vecPosition.x, m_fHeight, m_vecPosition.y - fRadius };
    v3 = { m_vecPosition.x, m_fHeight, m_vecPosition.y + fRadius };

    if (!bMouseOver && D3DXIntersectTri(&v0, &v2, &v1, &vPickRayOrig, &vPickRayDir, 0, 0, 0) == 1)
    {
        if (!pFocusedObject)
            g_pCurrentScene->m_pMouseOverItem = this;
        bMouseOver = true;
    }
    if (!bMouseOver && D3DXIntersectTri(&v2, &v3, &v1, &vPickRayOrig, &vPickRayDir, 0, 0, 0) == 1)
    {
        if (!pFocusedObject)
            g_pCurrentScene->m_pMouseOverItem = this;
        bMouseOver = true;
    }

    if (pFocusedObject && bMouseOver && !pOldOverItem)
        g_pCurrentScene->m_pMouseOverItem = this;

    m_bMouseOver = bMouseOver ? 1 : 0;
    return m_bMouseOver;
}

int TMItem::FrameMove(unsigned int /*dwServerTime*/)
{
    if (!m_stItem.sIndex)
        return 1;

    if (m_stGuildMark.pGuildMark)
        m_stGuildMark.pGuildMark->SetVisible(0);
    if (m_pNameLabel)
        m_pNameLabel->SetVisible(0);

    TMHuman* pFocused = (g_pObjectManager && g_pObjectManager->m_pCamera)
        ? reinterpret_cast<TMHuman*>(g_pObjectManager->m_pCamera->GetFocusedObject())
        : nullptr;
    if (pFocused &&
        (static_cast<float>(pFocused->m_vecTargetPos.x - 18) > m_vecPosition.x ||
         m_vecPosition.x > static_cast<float>(pFocused->m_vecTargetPos.x + 18) ||
         static_cast<float>(pFocused->m_vecTargetPos.y - 18) > m_vecPosition.y ||
         m_vecPosition.y > static_cast<float>(pFocused->m_vecTargetPos.y + 18)))
    {
        if (g_pCurrentScene && g_pCurrentScene->m_pMouseOverItem == this)
            g_pCurrentScene->m_pMouseOverItem = nullptr;

        if (m_dwObjType != 405 && m_dwObjType != 1607 && (m_dwObjType < 2723 || m_dwObjType > 2727))
        {
            if (g_pObjectManager)
                g_pObjectManager->DeleteObject(this);
            return 1;
        }
    }

    if (m_bVisible == 1 && g_pCurrentScene)
    {
        LabelPosition();
        auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
        auto color = pScene->GroundGetColor(m_vecPosition);

        const int bOver = IsMouseOver();
        TmGroundItemRenderInput renIn{};
        renIn.obj_type = m_dwObjType;
        renIn.ground_rgb[0] = color.r;
        renIn.ground_rgb[1] = color.g;
        renIn.ground_rgb[2] = color.b;
        renIn.item_index = m_stItem.sIndex;
        renIn.item_type = static_cast<int16_t>(m_nItemType);
        renIn.mouse_over = static_cast<uint8_t>(bOver == 1 ? 1 : 0);

        TmGroundItemRenderOutput renOut{};
        tmclient_entities_resolve_ground_item_render(&renIn, &renOut);

        m_Materials = {};
        m_Materials.Emissive.r = renOut.emissive_rgb[0];
        m_Materials.Emissive.g = renOut.emissive_rgb[1];
        m_Materials.Emissive.b = renOut.emissive_rgb[2];
        m_Materials.Ambient.r = 1.0f;
        m_Materials.Ambient.g = 1.0f;
        m_Materials.Ambient.b = 1.0f;
        m_Materials.Ambient.a = 1.0f;
        m_Materials.Diffuse = color;
        m_Materials.Specular = m_Materials.Diffuse;
        m_Materials.Power = 0.0f;
    }

    return 1;
}

void TMItem::LabelPosition()
{
    if (m_pNameLabel)
    {
        if (m_stGuildMark.pGuildMark)
        {
            if (m_pNameLabel->IsVisible() != 1 || m_stGuildMark.pGuildMark->m_GCPanel.nMarkIndex == -1)
                m_stGuildMark.pGuildMark->SetVisible(0);
            else
                m_stGuildMark.pGuildMark->SetVisible(1);
        }

        m_pNameLabel->SetTextColor(m_dwNameColor);
        if (m_bMouseOver != 1 && g_pEventTranslator->m_bCtrl != 1)
            m_pNameLabel->SetVisible(0);
        else
        {
            if (m_bMouseOver == 1 && g_pEventTranslator->m_bCtrl == 1)
                m_pNameLabel->SetTextColor(0xFFFFFFFFu);

            D3DXVECTOR3 vTemp;
            D3DXVECTOR3 vPosTransformed;
            D3DXVECTOR3 vecPos;
            vecPos.x = m_vecPosition.x;
            vecPos.z = m_vecPosition.y;
            vecPos.y = m_fHeight + 0.3f;
            D3DXVec3TransformCoord(&vTemp, &vecPos, &g_pDevice->m_matView);
            D3DXVec3TransformCoord(&vPosTransformed, &vTemp, &g_pDevice->m_matProj);
            if (vPosTransformed.z < 0.0f || vPosTransformed.z >= 1.0f)
                m_pNameLabel->SetVisible(0);
            else
            {
                const int nScreenW = static_cast<int>(g_pDevice->m_dwScreenWidth) - g_pDevice->m_nWidthShift;
                const int nScreenH = static_cast<int>(g_pDevice->m_dwScreenHeight) - g_pDevice->m_nHeightShift;
                const int vPosInX = static_cast<int>(((vPosTransformed.x + 1.0f) * static_cast<float>(nScreenW)) / 2.0f);
                const int vPosInY = static_cast<int>(((-vPosTransformed.y + 1.0f) * static_cast<float>(nScreenH)) / 2.0f);
                if (vPosInX <= 0 || vPosInX >= nScreenW || vPosInY <= 0 || vPosInY >= nScreenH)
                    m_pNameLabel->SetVisible(0);
                else
                {
                    m_pNameLabel->SetVisible(1);
                    m_pNameLabel->SetRealPos(static_cast<float>(vPosInX) - 64.0f, static_cast<float>(vPosInY));
                    if (m_stGuildMark.pGuildMark)
                    {
                        m_stGuildMark.pGuildMark->SetPos(m_pNameLabel->m_nPosX + 10.0f, m_pNameLabel->m_nPosY + 3.0f);
                        m_stGuildMark.pGuildMark->SetVisible(1);
                    }
                }
            }
        }
    }

    if (m_stGuildMark.nGuild == -1 && m_stGuildMark.pGuildMark)
        m_stGuildMark.pGuildMark->SetVisible(0);
}
