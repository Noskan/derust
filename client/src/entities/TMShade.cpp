#include "core/pch.h"
#include <new>
#include "effects/TMEffectBillBoard3.h"
#include "entities/TMShade.h"
#include "entities/tmclient_entities_auras_ffi.h"
#include "core/TMGlobal.h"
#include "world/TMGround.h"

TMShade::TMShade(int nGridNum, int nTextureIndex, float fScale)
    : TMEffect()
{
    m_nFade = 0;
    m_fAngle = 0.0f;
    m_dwA = 255;
    m_dwR = 255;
    m_dwG = 255;
    m_dwB = 255;
    m_dwCreateTime = 0;
    m_nGridNum = 2;
    m_nVertexNum = 9;
    m_nIndexNum = 24;
    tmclient_entities_compute_shade_counts(nGridNum, &m_nGridNum, &m_nVertexNum, &m_nIndexNum);

    m_wpIndex = new (std::nothrow) unsigned short[m_nIndexNum];
    m_pVertex = new (std::nothrow) RDLVERTEX[m_nVertexNum];
    m_efAlphaType = EEFFECT_ALPHATYPE::EF_DEFAULT;
    m_bFI = 1;
    m_bShow = 1;
    m_fScale = fScale;
    m_nTextureIndex = nTextureIndex;

    if (!m_wpIndex || !m_pVertex)
    {
        delete[] m_wpIndex;
        delete[] m_pVertex;
        m_wpIndex = nullptr;
        m_pVertex = nullptr;
    }

    if (m_wpIndex)
    {
        memset(m_wpIndex, 0, sizeof(unsigned short) * static_cast<size_t>(m_nIndexNum));
        tmclient_entities_build_shade_indices(m_nGridNum, m_wpIndex, static_cast<size_t>(m_nIndexNum));
    }
    if (m_pVertex)
    {
        for (int i = 0; i < m_nVertexNum; ++i)
        {
            m_pVertex[i] = {};
            m_pVertex[i].diffuse = 0xFFFFFFFF;
        }
    }

    m_dwLifeTime = 0;
    if (g_pTimerManager)
        m_dwCreateTime = g_pTimerManager->GetServerTime();
}

TMShade::~TMShade()
{
    if (m_wpIndex != nullptr)
    {
        delete[] m_wpIndex;
        m_wpIndex = nullptr;
    }
    if (m_pVertex != nullptr)
    {
        delete[] m_pVertex;
        m_pVertex = nullptr;
    }
}

int TMShade::SetPosition(TMVector2 vecPosition)
{
    if (!m_pVertex)
        return 0;

    m_vecPosition.x = vecPosition.x;
    m_vecPosition.z = vecPosition.y;
    m_vecPosition.y = 0.0f;

    int nX = 0;
    int nY = 0;
    tmclient_entities_compute_shade_grid_origin(vecPosition.x, vecPosition.y, m_nGridNum, &nX, &nY);

    TMGround* pGround = g_pCurrentScene ? g_pCurrentScene->m_pGround : nullptr;
    if (pGround)
    {
        auto pTileMapData = pGround->m_TileMapData;
        int nMaskY = static_cast<int>(vecPosition.y - static_cast<float>(pGround->m_vecOffsetIndex.y << 7));
        int nMaskX = static_cast<int>(vecPosition.x - static_cast<float>(pGround->m_vecOffsetIndex.x << 7));
        int nMaskHeight = 0;
        const int bHasMask = tmclient_entities_resolve_shade_mask_height(
            reinterpret_cast<const uint8_t*>(&pGround->m_pMaskData[0][0]),
            128u * 128u,
            nMaskX,
            nMaskY,
            &nMaskHeight);

        for (int y = 0; y < m_nGridNum + 1; ++y)
        {
            for (int x = 0; x < m_nGridNum + 1; ++x)
            {
                RDLVERTEX& vtx = m_pVertex[x + y * (m_nGridNum + 1)];
                vtx.position.x = static_cast<float>(x + nX) * 2.0f;
                vtx.position.z = static_cast<float>(y + nY) * 2.0f;
                tmclient_entities_project_shade_uv(
                    vecPosition.x,
                    vecPosition.y,
                    vtx.position.x,
                    vtx.position.z,
                    m_nGridNum,
                    m_fAngle,
                    &vtx.tu,
                    &vtx.tv);

                int nResX = x + nX - (pGround->m_vecOffsetIndex.x << 6);
                int nResY = y + nY - (pGround->m_vecOffsetIndex.y << 6);
                if (nResX == 64)
                    nResX = 63;
                if (nResY == 64)
                    nResY = 63;

                if (nResX >= 0 && nResX < 64 && nResY >= 0 && nResY < 64)
                {
                    const float fTileH = static_cast<float>(pTileMapData[nResX + (nResY << 6)].cHeight) * 0.1f;
                    const float fMaskH = static_cast<float>(nMaskHeight) * 0.1f;
                    if (bHasMask && (fMaskH - fTileH) >= 0.299999f)
                        vtx.position.y = fMaskH + 0.05f;
                    else
                        vtx.position.y = fTileH + 0.05f;
                }
                else
                {
                    TMGround* pNeighbor = nullptr;
                    if (pGround->m_pLeftGround)
                        pNeighbor = pGround->m_pLeftGround;
                    else if (pGround->m_pRightGround)
                        pNeighbor = pGround->m_pRightGround;
                    else if (pGround->m_pUpGround)
                        pNeighbor = pGround->m_pUpGround;
                    else if (pGround->m_pDownGround)
                        pNeighbor = pGround->m_pDownGround;
                    if (pNeighbor)
                    {
                        int nNeighborX = x + nX - (pNeighbor->m_vecOffsetIndex.x << 6);
                        int nNeighborY = y + nY - (pNeighbor->m_vecOffsetIndex.y << 6);
                        if (nNeighborX >= 0 && nNeighborX < 64 && nNeighborY >= 0 && nNeighborY < 64)
                        {
                            vtx.position.y =
                                (static_cast<float>(pNeighbor->m_TileMapData[nNeighborX + (nNeighborY << 6)].cHeight) * 0.1f) + 0.05f;
                        }
                    }
                }
                if (g_pCurrentScene->m_eSceneType == ESCENE_TYPE::ESCENE_SELCHAR && m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
                {
                    if (vtx.position.y <= 5.0f)
                        vtx.position.y = vtx.position.y + 0.1f;
                    else
                        vtx.position.y = 0.5f;
                }
            }
        }
    }
    else
    {
        for (int i = 0; i < m_nGridNum + 1; ++i)
        {
            for (int j = 0; j < m_nGridNum + 1; ++j)
            {
                RDLVERTEX& vtx = m_pVertex[j + i * (m_nGridNum + 1)];
                vtx.position.x = static_cast<float>(j + nX) * 2.0f;
                vtx.position.z = static_cast<float>(i + nY) * 2.0f;
                tmclient_entities_project_shade_uv(
                    vecPosition.x,
                    vecPosition.y,
                    vtx.position.x,
                    vtx.position.z,
                    m_nGridNum,
                    m_fAngle,
                    &vtx.tu,
                    &vtx.tv);

                int nResX = j + nX;
                int nResY = i + nY;
                if (nResX == 64)
                    nResX = 63;
                if (nResY == 64)
                    nResY = 63;
                if (nResX >= 0 && nResX < 64 && nResY >= 0 && nResY < 64)
                    vtx.position.y = 0.05f;
            }
        }
    }

    return 1;
}

int TMShade::Render()
{
    if (g_bHideBackground == 1)
        return 0;
    if (g_bHideEffect == 1)
        return 0;
    if (IsVisible() == 1)
        RenderUnder();

    return 1;
}

void TMShade::RenderUnder()
{
    if (m_wpIndex && m_pVertex)
    {
        D3DXMATRIX mat{};
        D3DXMatrixIdentity(&mat);
        g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &mat);
        g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1);

        if (g_pDevice->m_bNVIDIA == 1)
        {
            if (g_pDevice->m_dwBitCount == 32)
                g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xFF000000);
            else
                g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xF000u);
        }
        else if (g_pDevice->m_dwBitCount == 32)
        {
            g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xDD);
        }
        else
        {
            g_pDevice->SetRenderState(D3DRS_ALPHAREF, 0xD);
        }
        if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
        {
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
            g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
        }
        else
        {
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 4u);
            g_pDevice->SetRenderState(D3DRS_FOGVERTEXMODE, 3u);
            g_pDevice->SetRenderState(D3DRS_FOGENABLE, g_pDevice->m_bFog);
        }

        g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
        g_pDevice->m_pd3dDevice->SetFVF(322);
        g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_nTextureIndex, 10000));

        g_pDevice->m_pd3dDevice->DrawIndexedPrimitiveUP(
            D3DPT_TRIANGLELIST,
            0,
            m_nVertexNum,
            2 * m_nGridNum * m_nGridNum,
            m_wpIndex,
            D3DFMT_INDEX16,
            m_pVertex,
            24u);

        g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
        g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);
    }
}

void TMShade::SetColor(unsigned int dwColor)
{
    if (m_pVertex)
    {
        for (int i = 0; i < m_nVertexNum; ++i)
            m_pVertex[i].diffuse = dwColor;

        m_dwA = (dwColor & 0xFF000000u) >> 24;
        m_dwR = (dwColor & 0x00FF0000u) >> 16;
        m_dwG = (dwColor & 0x0000FF00u) >> 8;
        m_dwB = static_cast<unsigned char>(dwColor);
    }
}

int TMShade::FrameMove(unsigned int dwServerTime)
{
    if (!m_pVertex)
        return 0;

    if (g_pTimerManager)
        dwServerTime = g_pTimerManager->GetServerTime();

    const uint32_t baseArgb = ((m_dwA & 0xFFu) << 24) | ((m_dwR & 0xFFu) << 16) | ((m_dwG & 0xFFu) << 8) | (m_dwB & 0xFFu);
    const uint8_t flags = static_cast<uint8_t>(
        (m_bFI == 1 ? 1u : 0u) | (m_nFade != 0 ? 2u : 0u) | (m_efAlphaType == EEFFECT_ALPHATYPE::EF_DEFAULT ? 4u : 0u));
    uint32_t dwDiffuse = 0xFFFFFFFFu;
    const int bExpired = tmclient_entities_compute_shade_fade_color(
        dwServerTime - m_dwCreateTime,
        m_dwLifeTime,
        baseArgb,
        flags,
        RenderDevice::m_bDungeon,
        &dwDiffuse);

    if (bExpired && g_pObjectManager)
    {
        g_pObjectManager->DeleteObject(this);
        return 1;
    }

    if (m_dwLifeTime != 0 || m_efAlphaType == EEFFECT_ALPHATYPE::EF_DEFAULT)
    {
        for (int i = 0; i < m_nVertexNum; ++i)
            m_pVertex[i].diffuse = dwDiffuse;

        if (m_dwLifeTime != 0 && m_nGridNum >= 3 && m_nVertexNum >= m_nGridNum + 2)
        {
            m_pVertex[m_nVertexNum - 1].diffuse = 0;
            m_pVertex[m_nVertexNum - 2].diffuse = 0;
            m_pVertex[m_nVertexNum - 1 - (m_nGridNum + 1)].diffuse = 0;
        }
    }

    return 1;
}

int TMShade::IsVisible()
{
    if (!m_bShow)
        return 0;

    m_fRadius = static_cast<float>(m_nGridNum) / 2.0f;

    return TMEffect::IsVisible();
}
