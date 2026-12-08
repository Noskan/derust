#include "core/pch.h"
#include "entities/TMFish.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "core/TMGlobal.h"
#include "render/TMSkinMesh.h"

TMFish::TMFish(unsigned int dwObjType, int nType)
    : TMObject(),
    m_vecStartPos{}
{
    m_dwObjType = dwObjType;
    m_nType = nType;
    m_nMotionType = rand() % 3;
    m_fScale = (static_cast<float>(rand() % 10) * 0.1f) + 1.0f;
    m_dwStartTime = 0;
    m_pSkinMesh = nullptr;
    m_nSkinMeshType = 70;
    m_stLookInfo = {};
    m_stSancInfo = {};
    if (!nType)
    {
        m_stLookInfo.Mesh0 = rand() % 3;
        m_stSancInfo.Sanc0 = rand() % 3 + 7;
    }
    else
    {
        m_stLookInfo.Mesh0 = nType % 3;
        m_stSancInfo.Sanc0 = nType + 1;
    }

    m_fCircleSpeed = (static_cast<float>(rand() % 10) * 0.1f) + 0.7f;
    m_fParticleH = (static_cast<float>(rand() % 7) * 0.5f) + 3.0f;
}

TMFish::~TMFish()
{
}

int TMFish::InitObject()
{
    if (m_pSkinMesh)
        return 1;

    m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);
    if (m_pSkinMesh)
    {
        m_pSkinMesh->m_vScale.z = m_fScale;
        m_pSkinMesh->m_vScale.y = m_pSkinMesh->m_vScale.z;
        m_pSkinMesh->m_vScale.x = m_pSkinMesh->m_vScale.y;
        m_pSkinMesh->m_dwFPS = 30;
        m_pSkinMesh->RestoreDeviceObjects();
    }
    return 1;
}

int TMFish::Render()
{
    if (g_bHideBackground == 1)
        return 0;

    if (m_pSkinMesh && IsVisible() == 1)
    {
        if (g_pDevice->m_dwBitCount == 32)
            g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xAAu);
        else
            g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xFFu);

        m_pSkinMesh->Render(0.0f, 1.0f, 0.0f);
    }
    return 1;
}

int TMFish::FrameMove(unsigned int dwServerTime)
{
    if (m_pSkinMesh)
    {
        if (g_pTimerManager)
            dwServerTime = g_pTimerManager->GetServerTime();

        TmFishStepInput stepIn{};
        stepIn.server_time_ms = dwServerTime;
        stepIn.start_time_ms = m_dwStartTime;
        stepIn.phase_seed = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(this) % 100u);
        stepIn.motion_type = m_nMotionType;
        stepIn.scale = m_fScale;
        stepIn.circle_speed = m_fCircleSpeed;
        stepIn.particle_h = m_fParticleH;
        stepIn.start_xyz[0] = m_vecStartPos.x;
        stepIn.start_xyz[1] = m_vecStartPos.y;
        stepIn.start_xyz[2] = m_vecStartPos.z;
        stepIn.mesh0 = m_stLookInfo.Mesh0;

        TmFishStepOutput stepOut{};
        tmclient_entities_step_fish(&stepIn, &stepOut);

        m_vecPosition.x = stepOut.pos_x;
        m_vecPosition.y = stepOut.pos_y;
        m_fAngle = stepOut.angle_rad;

        SetAngle(0, m_fAngle, 0);
        SetPosition(m_vecPosition.x, m_fHeight, m_vecPosition.y);
        if (IsVisible() == 1 && g_pCurrentScene)
        {
            auto color = g_pCurrentScene->GroundGetColor(m_vecPosition);
            color.r = (color.r * 0.2f) + (g_pDevice->m_colorLight.r * 0.5f);
            color.g = (color.g * 0.2f) + (g_pDevice->m_colorLight.g * 0.5f);
            color.b = (color.b * 0.2f) + (g_pDevice->m_colorLight.b * 0.5f);
            m_pSkinMesh->m_materials.Ambient.r = 0.0f;
            m_pSkinMesh->m_materials.Ambient.g = 0.0f;
            m_pSkinMesh->m_materials.Ambient.b = 0.0f;
            m_pSkinMesh->m_materials.Diffuse = color;
            m_pSkinMesh->m_materials.Specular.r = 1.0f;
            m_pSkinMesh->m_materials.Specular.g = 1.0f;
            m_pSkinMesh->m_materials.Specular.b = 1.0f;
            m_pSkinMesh->m_materials.Emissive.r = (g_pDevice->m_colorBackLight.r * 0.4f) + (color.r * 0.4f);
            m_pSkinMesh->m_materials.Emissive.g = (g_pDevice->m_colorBackLight.g * 0.4f) + (color.r * 0.4f);
            m_pSkinMesh->m_materials.Emissive.b = (g_pDevice->m_colorBackLight.b * 0.4f) + (color.r * 0.4f);
            m_pSkinMesh->FrameMove(stepOut.skin_anim_time_ms);
        }
    }
    return 1;
}

void TMFish::RestoreDeviceObjects()
{
    if (!m_pSkinMesh)
        m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);

    if (m_pSkinMesh)
        m_pSkinMesh->RestoreDeviceObjects();
}

void TMFish::InvalidateDeviceObjects()
{
    if (m_pSkinMesh)
        m_pSkinMesh->InvalidateDeviceObjects();
}

void TMFish::InitPosition(float fX, float fY, float fZ)
{
    TMObject::InitPosition(fX, fY, fZ);
    m_vecStartPos.x = fX;
    m_vecStartPos.y = fY;
    m_vecStartPos.z = fZ;
    if (g_pTimerManager)
        m_dwStartTime = g_pTimerManager->GetServerTime();
}

void TMFish::SetAnimation(int nAniIndex)
{
    if (m_pSkinMesh)
        m_pSkinMesh->SetAnimation(nAniIndex);
}
