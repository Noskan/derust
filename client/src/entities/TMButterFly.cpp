#include "core/pch.h"
#include "entities/TMButterFly.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "render/TMSkinMesh.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"

TMButterFly::TMButterFly(int nType, int nBD, TMObject* pOwner)
{
    int nRand = rand() % 100;

    m_dwObjType = nType;
    m_nMotionType = nRand % 3;
    m_dwStartTime = 0;
    m_nBD = nBD;
    m_pSkinMesh = nullptr;
    m_nSkinMeshType = 69;

    if (nType == 7)
    {
        m_nSkinMeshType = 24;
        m_nMotionType = 3;
    }

    m_pOwner = pOwner;

    memset(&m_stLookInfo, 0, sizeof(LOOK_INFO));
    memset(&m_stSancInfo.Sanc0, 0, sizeof(SANC_INFO));

    if (m_nBD)
    {
        switch (m_nBD)
        {
        case 1:
            m_stLookInfo.Skin0 = rand() % 2 + 3;
            break;
        case 2:
            m_stLookInfo.Skin0 = 2;
            break;
        case 3:
            m_stLookInfo.Skin0 = 5;
            break;
        default:
            m_stLookInfo.Skin0 = 6;
            break;
        }
    }
    else
        m_stLookInfo.Skin0 = rand() % 3;

    tmclient_entities_init_butterfly_amplitudes(nRand, &m_fCircleSpeed, &m_fParticleH, &m_fParticleV);
}

TMButterFly::~TMButterFly()
{
}

int TMButterFly::InitObject()
{
    if (!m_pSkinMesh)
    {
        m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, 0, 0, 0, 0);

        if (m_pSkinMesh)
        {
            m_pSkinMesh->RestoreDeviceObjects();

            if (m_nBD == 1)
            {
                if (m_stLookInfo.Skin0 == 3)
                {
                    m_pSkinMesh->m_vScale.x = 1.0f;
                    m_pSkinMesh->m_vScale.y = 1.0f;
                    m_pSkinMesh->m_vScale.z = 1.0f;
                }
                else
                {
                    m_pSkinMesh->m_vScale.x = 0.69f;
                    m_pSkinMesh->m_vScale.y = 0.69f;
                    m_pSkinMesh->m_vScale.z = 0.69f;
                }
                m_pSkinMesh->m_dwFPS = 10;
            }
            else if (m_nBD == 2)
            {
                m_pSkinMesh->m_dwFPS = 4;
                m_pSkinMesh->m_vScale.x = 0.2f;
                m_pSkinMesh->m_vScale.y = 0.2f;
                m_pSkinMesh->m_vScale.z = 0.2f;
            }
            else
            {
                if (m_nBD == 3)
                    m_pSkinMesh->m_dwFPS = 8;
                else
                    m_pSkinMesh->m_dwFPS = 15;
                m_pSkinMesh->m_vScale.x = 0.5f;
                m_pSkinMesh->m_vScale.y = 0.5f;
                m_pSkinMesh->m_vScale.z = 0.5f;
            }
        }
    }

    return 1;
}

int TMButterFly::Render()
{
    if (m_dwKey != static_cast<unsigned int>(-1)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey1)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey2)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey3)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey4))
    {
        return 0;
    }
    if (m_pSkinMesh && m_bVisible == 1)
    {
        g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
        if (m_nBD > 0)
        {
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
        }
        if (m_nBD == 2)
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
        if (g_pDevice->m_dwBitCount == 32)
            g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xAAu);
        else
            g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xFFu);

        m_pSkinMesh->Render(0.0f, 1.0f, 0.0f);
        if (m_nBD == 1)
        {
            g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
            g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
            g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
        }
        if (m_nBD == 2)
            g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
    }

    return 1;
}

int TMButterFly::FrameMove(unsigned int dwServerTime)
{
    if (m_dwKey != static_cast<unsigned int>(-1)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey1)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey2)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey3)
        && m_dwKey != static_cast<unsigned int>(TreeNode::m_VisualKey4))
    {
        m_bVisible = 0;
        return 0;
    }

    if (g_pTimerManager)
        dwServerTime = g_pTimerManager->GetServerTime();

    if (m_pSkinMesh)
    {
        uint8_t flipDir = 0;
        if (m_nMotionType == 3)
        {
            const float fCycleProgress = static_cast<float>((dwServerTime - m_dwStartTime) % 7000u) / 7000.0f;
            if (fCycleProgress < 0.0099999998f && !(rand() % 2))
                flipDir = 1;
        }

        TmButterflyStepInput stepIn{};
        stepIn.server_time_ms = dwServerTime;
        stepIn.start_time_ms = m_dwStartTime;
        stepIn.motion_type = m_nMotionType;
        stepIn.circle_speed = m_fCircleSpeed;
        stepIn.particle_h = m_fParticleH;
        stepIn.particle_v = m_fParticleV;
        if (m_pOwner)
        {
            stepIn.anchor_xyz[0] = m_pOwner->m_vecPosition.x;
            stepIn.anchor_xyz[1] = m_pOwner->m_fHeight;
            stepIn.anchor_xyz[2] = m_pOwner->m_vecPosition.y;
            stepIn.has_owner = 1;
        }
        else
        {
            stepIn.anchor_xyz[0] = m_vecStartPos.x;
            stepIn.anchor_xyz[1] = m_vecStartPos.y;
            stepIn.anchor_xyz[2] = m_vecStartPos.z;
            stepIn.has_owner = 0;
        }
        stepIn.flip_dir_type3 = flipDir;

        TmButterflyStepOutput stepOut{};
        tmclient_entities_step_butterfly(&stepIn, &stepOut);

        m_vecPosition.x = stepOut.pos_x;
        m_fHeight = stepOut.height;
        m_vecPosition.y = stepOut.pos_y;
        SetPosition(m_vecPosition.x, m_fHeight, m_vecPosition.y);

        if (IsVisible())
        {
            if (g_pObjectManager && g_pObjectManager->m_pCamera)
            {
                float fDis = g_pObjectManager->m_pCamera->m_vecCamPos.DistanceFrom(m_vecPosition);
                if (fDis < 2.0f && m_nSkinMeshType == 24 && g_pSoundManager && g_pSoundManager->GetSoundData(5))
                {
                    auto soundData = g_pSoundManager->GetSoundData(5);
                    if (!soundData->IsSoundPlaying())
                        soundData->Play(0, 0);
                }
            }

            float color = (g_pDevice->m_colorLight.r * 0.30000001f) + 0.69999999f;
            float color_4 = (g_pDevice->m_colorLight.g * 0.30000001f) + 0.69999999f;
            float color_8 = (g_pDevice->m_colorLight.b * 0.30000001f) + 0.69999999f;

            m_pSkinMesh->m_materials.Ambient.r = 0.0f;
            m_pSkinMesh->m_materials.Ambient.g = 0.0f;
            m_pSkinMesh->m_materials.Ambient.b = 0.0f;
            m_pSkinMesh->m_materials.Diffuse.r = color;
            m_pSkinMesh->m_materials.Diffuse.g = color_4;
            m_pSkinMesh->m_materials.Diffuse.b = color_8;
            m_pSkinMesh->m_materials.Diffuse.a = 0;

            m_pSkinMesh->m_materials.Specular.r = 1.0f;
            m_pSkinMesh->m_materials.Specular.g = 1.0f;
            m_pSkinMesh->m_materials.Specular.b = 1.0f;

            m_pSkinMesh->m_materials.Emissive.r = (g_pDevice->m_colorBackLight.r * 0.40000001f) + (color * 0.40000001f);
            m_pSkinMesh->m_materials.Emissive.g = (g_pDevice->m_colorBackLight.g * 0.40000001f) + (color * 0.40000001f);
            m_pSkinMesh->m_materials.Emissive.b = (g_pDevice->m_colorBackLight.b * 0.40000001f) + (color * 0.40000001f);

            m_pSkinMesh->FrameMove(stepOut.skin_anim_time_ms);
        }

        return 1;
    }
    else
        m_bVisible = 0;

    return 0;
}

void TMButterFly::RestoreDeviceObjects()
{
    if (!m_pSkinMesh)
        m_pSkinMesh = new TMSkinMesh(&m_stLookInfo, &m_stSancInfo, m_nSkinMeshType, 0, nullptr, 0, 0, 0);

    if (m_pSkinMesh)
        m_pSkinMesh->RestoreDeviceObjects();
}

void TMButterFly::InvalidateDeviceObjects()
{
    if (m_pSkinMesh)
        m_pSkinMesh->InvalidateDeviceObjects();
}

void TMButterFly::InitPosition(float fX, float fY, float fZ)
{
    TMObject::InitPosition(fX, fY, fZ);

    m_vecStartPos.x = fX;
    m_vecStartPos.y = fY;
    m_vecStartPos.z = fZ;

    if (g_pTimerManager)
        m_dwStartTime = g_pTimerManager->GetServerTime();
}

void TMButterFly::SetAnimation(int nAniIndex)
{
    if (m_pSkinMesh)
        m_pSkinMesh->SetAnimation(nAniIndex);
}
