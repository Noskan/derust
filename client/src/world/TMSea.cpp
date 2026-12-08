#include "core/pch.h"
#include "render/TMMesh.h"
#include "world/TMSea.h"
#include "world/tmclient_world_env_ffi.h"
#include "render/TMCamera.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"

static_assert(sizeof(RDLVERTEX2) == sizeof(TmSeaVertexC), "RDLVERTEX2 must match TmSeaVertexC ABI");

TMSea::TMSea()
    : TMObject()
{
    m_dwObjType = 2;
    m_nPickX = -1;
    m_nPickY = -1;
    m_fAngle = 0.0f;
    m_pMesh = nullptr;
    m_dwServerTime = 0;
    m_bAlpha = 1;
}

TMSea::~TMSea()
{
    SAFE_DELETE(m_pMesh);
}

int TMSea::Render()
{
    if (g_bHideBackground == 1)
        return 0;

    if (!IsVisible())
        return 0;

    if (m_pMesh)
    {
        if (m_bAlpha == 1)
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
        else
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 0);

        if (!tmclient_world_sea_is_fog_zone(m_vecPosition.x, m_vecPosition.y))
        {
            if (g_pDevice->m_bDungeon && g_pDevice->m_bDungeon != 3 && g_pDevice->m_bDungeon != 4)
            {
                m_materials.Ambient.r = 0.5f;
                m_materials.Ambient.g = 0.5f;
                m_materials.Ambient.b = 0.5f;
                m_materials.Diffuse.r = 0.5f;
                m_materials.Diffuse.g = 0.5f;
                m_materials.Diffuse.b = 0.5f;
                m_materials.Specular.r = m_materials.Diffuse.r;
                m_materials.Specular.g = m_materials.Diffuse.g;
                m_materials.Specular.b = m_materials.Diffuse.b;
                m_materials.Specular.a = m_materials.Diffuse.a;
                m_materials.Emissive.r = 0.0f;
                m_materials.Emissive.g = 0.0f;
                m_materials.Emissive.b = 0.0f;
                m_materials.Emissive.a = 0.0f;
                m_materials.Ambient.a = 0.0f;
                m_materials.Diffuse.a = 0.5f;
                g_pDevice->m_pd3dDevice->SetMaterial(&m_materials);
                m_pMesh->m_nTextureIndex[0] = 8;
                g_pDevice->SetTexture(1u, g_pTextureManager->GetModelTexture(9, 10000));
                g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
                g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
                g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
                g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
                g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
                g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
                g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
                g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
                g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
                g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
                g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
            }
            else
            {
                m_materials.Ambient.r = 0.5f;
                m_materials.Ambient.g = 0.5f;
                m_materials.Ambient.b = 0.5f;
                m_materials.Diffuse.r = 0.5f;
                m_materials.Diffuse.g = 0.5f;
                m_materials.Diffuse.b = 0.5f;
                m_materials.Specular.r = m_materials.Diffuse.r;
                m_materials.Specular.g = m_materials.Diffuse.g;
                m_materials.Specular.b = m_materials.Diffuse.b;
                m_materials.Specular.a = m_materials.Diffuse.a;
                m_materials.Emissive.r = 0.1f;
                m_materials.Emissive.g = 0.1f;
                m_materials.Emissive.b = 0.1f;
                m_materials.Emissive.a = 0.1f;
                m_materials.Ambient.a = 0.89999998f;
                m_materials.Diffuse.a = 0.89999998f;
                g_pDevice->m_pd3dDevice->SetMaterial(&m_materials);
                m_pMesh->m_nTextureIndex[0] = 2;
                g_pDevice->SetTexture(1u, g_pTextureManager->GetModelTexture(3, 10000));
                g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
                g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
                if (g_pDevice->m_bVoodoo == 1)
                {
                    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
                    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 7u);
                    g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                    g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
                }
                else
                {
                    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
                    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 7u);
                    g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                    g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 5u);
                }
                g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);
            }
        }
        else
        {
            g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
            m_materials.Ambient.r = 0.89999998f;
            m_materials.Ambient.g = 0.89999998f;
            m_materials.Ambient.b = 0.89999998f;
            m_materials.Diffuse.r = 0.89999998f;
            m_materials.Diffuse.g = 0.89999998f;
            m_materials.Diffuse.b = 0.89999998f;
            m_materials.Specular.r = m_materials.Diffuse.r;
            m_materials.Specular.g = m_materials.Diffuse.g;
            m_materials.Specular.b = m_materials.Diffuse.b;
            m_materials.Specular.a = m_materials.Diffuse.a;
            m_materials.Emissive.r = 0.89999998f;
            m_materials.Emissive.g = 0.89999998f;
            m_materials.Emissive.b = 0.89999998f;
            m_materials.Emissive.a = 0.89999998f;
            m_materials.Ambient.a = 0.89999998f;
            m_materials.Diffuse.a = 0.89999998f;
            g_pDevice->m_pd3dDevice->SetMaterial(&m_materials);
            m_pMesh->m_bEffect = 1;
            m_pMesh->m_nTextureIndex[0] = 406;
            g_pDevice->SetTexture(1u, g_pTextureManager->GetEffectTexture(406, 5000));
            g_pDevice->SetTextureStageState(1u, D3DTSS_TEXCOORDINDEX, 1u);
            g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
            if (g_pDevice->m_bVoodoo == 1)
            {
                g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
                g_pDevice->SetRenderState(D3DRS_DESTBLEND, 7u);
                g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 7u);
            }
            else
            {
                g_pDevice->SetRenderState(D3DRS_SRCBLEND, 4u);
                g_pDevice->SetRenderState(D3DRS_DESTBLEND, 3u);
                g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
                g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 4u);
            }
            g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
        }

        D3DXMATRIX matPosition;
        D3DXMATRIX matRotation;
        D3DXMatrixRotationYawPitchRoll(&matRotation, 0, 0, 0);
        D3DXMatrixTranslation(&matPosition, m_vecPosition.x, m_fHeight, m_vecPosition.y);
        D3DXMatrixMultiply(&matRotation, &g_pDevice->m_matWorld, &matRotation);
        D3DXMatrixMultiply(&matPosition, &matRotation, &matPosition);
        g_pDevice->m_pd3dDevice->SetTransform((D3DTRANSFORMSTATETYPE)256, &matPosition);
        m_pMesh->Render(0, 0);
        g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
        g_pDevice->SetTextureStageState(1u, D3DTSS_ALPHAOP, 2u);
        g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
        g_pDevice->SetTextureStageState(0, D3DTSS_COLOROP, 4u);
        g_pDevice->SetTextureStageState(1u, D3DTSS_COLOROP, 1u);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
        g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
    }
    return 1;
}

int TMSea::InitObject()
{
    m_nGridNumX = m_nMaskIndex / 2;
    m_nGridNumY = m_nTextureSetIndex / 2;
    m_nMaskIndex = 0;

    if (m_pMesh != nullptr || m_nGridNumX <= 0 || m_nGridNumY <= 0)
        return 0;

    const size_t vertCount = static_cast<size_t>(m_nGridNumY + 1) * static_cast<size_t>(m_nGridNumX + 1);
    const size_t faceCount = static_cast<size_t>(m_nGridNumY) * 2u * static_cast<size_t>(m_nGridNumX);
    const size_t idxCount = faceCount * 3u;

    m_pMesh = new TMMesh();
    m_pMesh->m_dwFVF = 578;
    m_pMesh->m_sizeVertex = 32;
    m_pMesh->m_nTextureIndex[0] = 3;
    m_pMesh->m_dwAttCount = 1;
    m_pMesh->m_AttRange[0].VertexCount = static_cast<DWORD>(vertCount);
    m_pMesh->m_AttRange[0].FaceCount = static_cast<DWORD>(faceCount);

    if (g_pDevice->m_pd3dDevice->CreateVertexBuffer(
            m_pMesh->m_sizeVertex * m_pMesh->m_AttRange[0].VertexCount,
            0,
            m_pMesh->m_dwFVF,
            D3DPOOL_MANAGED,
            &m_pMesh->m_pVB,
            0) >= 0)
    {
        if (g_pDevice->m_pd3dDevice->CreateIndexBuffer(
                6 * m_pMesh->m_AttRange[0].FaceCount,
                0,
                D3DFMT_INDEX16,
                D3DPOOL_MANAGED,
                &m_pMesh->m_pIB,
                0) >= 0)
        {
            RDLVERTEX2* pVertex = nullptr;
            unsigned short* pIndex = nullptr;
            m_pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0);
            m_pMesh->m_pIB->Lock(0, 0, reinterpret_cast<void**>(&pIndex), 0);

            tmclient_world_sea_init_mesh(
                m_nGridNumX,
                m_nGridNumY,
                reinterpret_cast<TmSeaVertexC*>(pVertex),
                vertCount,
                pIndex,
                idxCount);

            m_pMesh->m_pIB->Unlock();
            m_pMesh->m_pVB->Unlock();
            return 1;
        }

        if (m_pMesh->m_pVB)
        {
            m_pMesh->m_pVB->Release();
            m_pMesh->m_pVB = nullptr;
        }
        SAFE_DELETE(m_pMesh);
        LOG_WRITELOG("Can't Create Index Buffer in SeaMesh\r\n");
    }
    else
    {
        SAFE_DELETE(m_pMesh);
        LOG_WRITELOG("Can't Create Vertex Buffer in SeaMesh\r\n");
    }
    return 0;
}

void TMSea::InitPosition(float fX, float fY, float fZ)
{
    TMObject::InitPosition(fX, fY, fZ);

    m_rectRange.left = static_cast<LONG>(m_vecPosition.x - static_cast<float>(m_nGridNumX));
    m_rectRange.right = static_cast<LONG>(m_vecPosition.x + static_cast<float>(m_nGridNumX));
    m_rectRange.top = static_cast<LONG>(m_vecPosition.y - static_cast<float>(m_nGridNumY));
    m_rectRange.bottom = static_cast<LONG>(m_vecPosition.y + static_cast<float>(m_nGridNumY));
}

D3DXVECTOR3* TMSea::GetPickPos(D3DXVECTOR3* result)
{
    return nullptr;
}

float TMSea::GetHeight(float fX, float fY)
{
    return tmclient_world_sea_wave_height(
        m_rectRange.left,
        m_rectRange.top,
        m_rectRange.right,
        m_rectRange.bottom,
        fX,
        fY,
        m_dwServerTime);
}

int TMSea::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();
    m_dwServerTime = dwServerTime;

    if (m_pMesh && m_pMesh->m_pVB && m_nGridNumX >= 0 && m_nGridNumY >= 0)
    {
        RDLVERTEX2* pVertex = nullptr;
        m_pMesh->m_pVB->Lock(0, 0, reinterpret_cast<void**>(&pVertex), 0);
        const size_t vertCount = static_cast<size_t>(m_nGridNumY + 1) * static_cast<size_t>(m_nGridNumX + 1);
        tmclient_world_sea_step_vertices(
            m_nGridNumX,
            m_nGridNumY,
            m_vecPosition.x,
            m_vecPosition.y,
            RenderDevice::m_bDungeon,
            dwServerTime,
            reinterpret_cast<TmSeaVertexC*>(pVertex),
            vertCount);
        m_pMesh->m_pVB->Unlock();
    }
    return 1;
}

int TMSea::IsVisible()
{
    if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELECT_SERVER)
        return 1;

    if (TMObject::IsVisible() == 1)
        return 1;

    if (g_pObjectManager->m_pCamera->m_pFocusedObject &&
        g_pObjectManager->m_pCamera->m_pFocusedObject->m_vecPosition.DistanceFrom(m_vecPosition) < 36.0f)
    {
        m_bVisible = 1;
    }
    else
    {
        m_bVisible = 0;
    }

    return m_bVisible;
}
