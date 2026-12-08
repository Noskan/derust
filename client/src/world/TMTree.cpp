#include "core/pch.h"
#include "world/TMTree.h"
#include "world/tmclient_world_audio_ffi.h"
#include "render/TMSkinMesh.h"
#include "core/TMGlobal.h"
#include "scene/TMFieldScene.h"
#include "render/TMCamera.h"
#include "effects/TMEffectBillBoard.h"
#include "entities/TMShade.h"

namespace {
bool IsTreeKeyVisible(unsigned int key)
{
    return key == static_cast<unsigned int>(-1) ||
           key == static_cast<unsigned int>(TreeNode::m_VisualKey1) ||
           key == static_cast<unsigned int>(TreeNode::m_VisualKey2) ||
           key == static_cast<unsigned int>(TreeNode::m_VisualKey3) ||
           key == static_cast<unsigned int>(TreeNode::m_VisualKey4);
}
} // namespace

TMTree::TMTree(int nType)
    : TMObject()
{
    InitLook(nType);
}

TMTree::~TMTree()
{
}

int TMTree::InitObject()
{
    if (m_pSkinMesh)
        return 1;

    m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, 0, 0, 0, 0);
    m_pSkinMesh->m_dwFPS = 80;
    m_pSkinMesh->RestoreDeviceObjects();
    return 1;
}

int TMTree::Render()
{
    if (g_bHideBackground == 1)
        return 0;
    if (!IsTreeKeyVisible(m_dwKey))
        return 0;

    if (!m_pSkinMesh || !m_bVisible)
        return 1;

    if (g_pDevice->m_dwBitCount == 32)
        g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xAAu);
    else
        g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xFFu);

    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);

    const int swapType = tmclient_world_tree_war_clan_swap(
        pScene->m_eSceneType == ESCENE_TYPE::ESCENE_FIELD ? 1 : 0,
        m_dwObjType,
        pScene->m_cWarClan);
    if (swapType > 0)
    {
        SAFE_DELETE(m_pSkinMesh);
        InitLook(swapType);
        InitObject();
        InitAngle(0, m_fAngle, 0);
        InitPosition(m_vecPosition.x, m_fHeight, m_vecPosition.y);
    }

    m_pSkinMesh->Render(0.0f, 1.0f, 0.0f);
    return 1;
}

int TMTree::FrameMove(unsigned int dwServerTime)
{
    if (!IsTreeKeyVisible(m_dwKey))
        return 0;

    dwServerTime = g_pTimerManager->GetServerTime();
    if (!m_pSkinMesh || !IsVisible())
        return 1;

    auto pScene = static_cast<TMFieldScene*>(g_pCurrentScene);
    const auto gcol = pScene->GroundGetColor(m_vecPosition);

    m_pSkinMesh->FrameMove(dwServerTime);

    const uint32_t meta6[6] = {
        m_dwObjType,
        static_cast<uint32_t>(m_nSkinMeshType),
        g_pDevice->m_dwBitCount,
        m_pSkinMesh->m_dwOffset,
        dwServerTime,
        m_dwLastTime,
    };
    const float rgb9[9] = {
        gcol.r,
        gcol.g,
        gcol.b,
        g_pDevice->m_colorLight.r,
        g_pDevice->m_colorLight.g,
        g_pDevice->m_colorLight.b,
        g_pDevice->m_colorBackLight.r,
        g_pDevice->m_colorBackLight.g,
        g_pDevice->m_colorBackLight.b,
    };

    TmTreeFrameOutC out{};
    tmclient_world_tree_evaluate_frame(meta6, rgb9, &out);

    m_pSkinMesh->m_materials.Ambient.r = 0.0f;
    m_pSkinMesh->m_materials.Ambient.g = 0.0f;
    m_pSkinMesh->m_materials.Ambient.b = 0.0f;

    m_pSkinMesh->m_materials.Diffuse.r = out.diffuse_rgb[0];
    m_pSkinMesh->m_materials.Diffuse.g = out.diffuse_rgb[1];
    m_pSkinMesh->m_materials.Diffuse.b = out.diffuse_rgb[2];
    m_pSkinMesh->m_materials.Diffuse.a = gcol.a;

    m_pSkinMesh->m_materials.Specular.r = 1.0f;
    m_pSkinMesh->m_materials.Specular.g = 1.0f;
    m_pSkinMesh->m_materials.Specular.b = 1.0f;

    m_pSkinMesh->m_materials.Emissive.r = out.emissive_rgb[0];
    m_pSkinMesh->m_materials.Emissive.g = out.emissive_rgb[1];
    m_pSkinMesh->m_materials.Emissive.b = out.emissive_rgb[2];

    if (out.spawn_leaf)
    {
        auto mpBill = new TMEffectBillBoard(0, 1500, 0.0099999998f, 0.1f, 0.0099999998f, 0.001f, 1, 80);
        if (mpBill)
        {
            const float iZ = (static_cast<float>(rand() % 10 - 5) * 0.05f) + m_vecPosition.y;
            const float iY = m_fHeight + out.leaf_height_offset;
            mpBill->m_vecPosition = mpBill->m_vecStartPos = {
                (static_cast<float>(rand() % 10 - 5) * 0.05f) + m_vecPosition.x,
                iY,
                iZ,
            };
            mpBill->m_efAlphaType = EEFFECT_ALPHATYPE::EF_BRIGHT;
            mpBill->m_nParticleType = 1;
            mpBill->m_fParticleV = 2.0f;
            mpBill->SetColor(out.leaf_color);
            g_pCurrentScene->m_pEffectContainer->AddChild(mpBill);
        }
        m_dwLastTime = dwServerTime;
    }

    return 1;
}

void TMTree::RestoreDeviceObjects()
{
    if (m_pSkinMesh)
        return;

    m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, 0, 0, 0, 0);
    m_pSkinMesh->m_dwFPS = 80;
    m_pSkinMesh->RestoreDeviceObjects();
}

void TMTree::InvalidateDeviceObjects()
{
    if (m_pSkinMesh)
        m_pSkinMesh->InvalidateDeviceObjects();
}

void TMTree::InitPosition(float fX, float fY, float fZ)
{
    TMObject::InitPosition(fX, fY, fZ);
    g_pCurrentScene->GroundSetColor({ fX + 2.0f, fZ - 2.0f }, 0);
}

void TMTree::SetAnimation(int nAniIndex)
{
    if (m_pSkinMesh)
        m_pSkinMesh->SetAnimation(nAniIndex);
}

void TMTree::InitLook(int nType)
{
    m_dwObjType = nType;
    m_pSkinMesh = nullptr;
    m_dwLastTime = 0;
    m_stLookInfo = {};
    m_stSancInfo = {};

    uint16_t mesh0 = 0;
    uint16_t skin0 = 0;
    m_nSkinMeshType = tmclient_world_tree_resolve_look(nType, g_nSpringTree, &mesh0, &skin0);
    m_stLookInfo.Mesh0 = mesh0;
    m_stLookInfo.Skin0 = skin0;
}
