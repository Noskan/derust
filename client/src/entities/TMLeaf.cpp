#include "core/pch.h"
#include "entities/TMLeaf.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "render/TMSkinMesh.h"
#include "render/TMCamera.h"
#include "scene/TMObject.h"
#include "core/TMGlobal.h"

TMLeaf::TMLeaf(int nType)
    : TMObject(),
    m_stLookInfo{},
    m_stSancInfo{}
{
    m_dwObjType = nType;
    m_pSkinMesh = nullptr;
    m_nSkinMeshType = 61;
}

TMLeaf::~TMLeaf()
{
}

int TMLeaf::InitObject()
{
    if (!m_pSkinMesh)
    {
        m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);

        if (m_pSkinMesh)
        {
            m_pSkinMesh->RestoreDeviceObjects();
            m_pSkinMesh->m_dwFPS = 80;
        }
    }

    return 1;
}

int TMLeaf::Render()
{
    if (g_bHideBackground == 1)
        return 0;

    if (!g_pDevice->m_iVGAID)
        return 0;

    if (g_pDevice->m_bIntel == 1)
        return 0;

    if (m_dwKey != static_cast<unsigned int>(-1) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey1) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey2) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey3) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey4))
    {
        return 0;
    }

    if (!g_pObjectManager || !g_pObjectManager->m_pCamera)
        return 0;

    TMVector2 vec
    {
        g_pObjectManager->m_pCamera->m_cameraPos.x,
        g_pObjectManager->m_pCamera->m_cameraPos.z
    };

    float fLen = m_vecPosition.DistanceFrom2(vec);
    float fAlpha = 1.0f;
    if (!tmclient_entities_compute_leaf_alpha(fLen, &fAlpha))
        return 1;

    constexpr float kAlphaStartSq = 400.0f;

    if (m_pSkinMesh && m_bVisible == 1 && g_pCurrentScene)
    {
        D3DCOLORVALUE color = g_pCurrentScene->GroundGetColor(m_vecPosition);

        color.r = 0.0f;
        color.g = 0.0f;
        color.b = 0.0f;
        color.a = fAlpha;

        m_pSkinMesh->m_materials.Diffuse.r = 0.0f;
        m_pSkinMesh->m_materials.Diffuse.g = color.g;
        m_pSkinMesh->m_materials.Diffuse.b = color.b;
        m_pSkinMesh->m_materials.Diffuse.a = color.a;
        m_pSkinMesh->m_materials.Specular.r = 1.0f;
        m_pSkinMesh->m_materials.Specular.g = 1.0f;
        m_pSkinMesh->m_materials.Specular.b = 1.0f;

        if ((static_cast<int>(m_vecPosition.x) >> 7) > 26 &&
            (static_cast<int>(m_vecPosition.x) >> 7) < 31 &&
            (static_cast<int>(m_vecPosition.y) >> 7) > 20 &&
            (static_cast<int>(m_vecPosition.y) >> 7) < 25)
        {
            D3DCOLORVALUE result = g_pCurrentScene->GroundGetColor(m_vecPosition);

            m_pSkinMesh->m_materials.Emissive.r = (result.r * 0.5f) + (g_pDevice->m_colorLight.r * 0.5f);
            m_pSkinMesh->m_materials.Emissive.g = (result.g * 0.5f) + (g_pDevice->m_colorLight.g * 0.5f);
            m_pSkinMesh->m_materials.Emissive.b = (result.b * 0.5f) + (g_pDevice->m_colorLight.b * 0.5f);
        }
        else
        {
            m_pSkinMesh->m_materials.Emissive.r = (color.r * 0.2f) + (g_pDevice->m_colorLight.r * 0.80000001f);
            m_pSkinMesh->m_materials.Emissive.g = (color.g * 0.2f) + (g_pDevice->m_colorLight.g * 0.80000001f);
            m_pSkinMesh->m_materials.Emissive.b = (color.b * 0.2f) + (g_pDevice->m_colorLight.b * 0.80000001f);
        }

        if (fLen > kAlphaStartSq)
        {
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 4u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAARG1, 2u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAARG2, 0);
        }

        m_pSkinMesh->m_materials.Diffuse = color;

        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);

        m_pSkinMesh->Render(0.0f, 1.0f, 0.0f);

        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);

        if (fLen > kAlphaStartSq)
        {
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAARG1, 2u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAARG2, 1u);
        }
    }

    return 1;
}

int TMLeaf::FrameMove(unsigned int dwServerTime)
{
    if (!g_pDevice->m_iVGAID)
        return 0;

    if (g_pDevice->m_bIntel == 1)
        return 0;

    if ((m_dwObjType != 312 || static_cast<int>(m_vecPosition.x) != 3632 || static_cast<int>(m_vecPosition.y) != 3106) &&
        m_dwKey != static_cast<unsigned int>(-1) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey1) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey2) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey3) &&
        m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey4))
    {
        return 0;
    }

    if (!g_pObjectManager || !g_pObjectManager->m_pCamera)
        return 0;

    TMVector2 vec
    {
        g_pObjectManager->m_pCamera->m_cameraPos.x,
        g_pObjectManager->m_pCamera->m_cameraPos.z
    };

    float fLen = m_vecPosition.DistanceFrom2(vec);
    float fDummyAlpha = 1.0f;
    if (!tmclient_entities_compute_leaf_alpha(fLen, &fDummyAlpha))
        return 1;

    if (g_pTimerManager)
        dwServerTime = g_pTimerManager->GetServerTime();

    if (m_pSkinMesh && g_pCurrentScene)
    {
        m_bVisible = 1;

        int nMask = g_pCurrentScene->GroundGetMask(m_vecPosition);

        if (nMask < 127)
            m_fHeight = static_cast<float>(nMask) * 0.1f;

        D3DCOLORVALUE color = g_pCurrentScene->GroundGetColor(m_vecPosition);

        color.r = (color.r * 0.30000001f) + 0.5f;
        color.g = (color.g * 0.30000001f) + 0.5f;
        color.b = (color.b * 0.30000001f) + 0.5f;

        m_pSkinMesh->m_materials.Diffuse = color;
        m_pSkinMesh->m_materials.Specular = m_pSkinMesh->m_materials.Diffuse;

        m_pSkinMesh->FrameMove(dwServerTime);
    }

    return 1;
}

void TMLeaf::RestoreDeviceObjects()
{
    if (!m_pSkinMesh)
    {
        m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);
    }

    if (m_pSkinMesh)
        m_pSkinMesh->RestoreDeviceObjects();
}

void TMLeaf::InvalidateDeviceObjects()
{
    if (m_pSkinMesh)
        m_pSkinMesh->InvalidateDeviceObjects();
}

void TMLeaf::InitPosition(float fX, float fY, float fZ)
{
    TMObject::InitPosition(fX, fY, fZ);
}
