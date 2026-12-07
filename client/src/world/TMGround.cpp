#include "core/pch.h"
#include "world/TMGround.h"
#include "world/tmclient_world_ffi.h"
#include "world/TMSea.h"
#include "scene/TMScene.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include <vector>

/// @file TMGround.cpp
/// @brief Humble View de terreno delegando `.trn`, checksum, normais, máscaras e consultas espaciais ao `tmclient-world` (Safe Rust SoA).

int TMGround::m_bFirst = 1;
float TMGround::m_fMiniMapScale = 0.60f;

TMGround::TMGround()
    : TreeNode(0)
{
    m_vecOffsetIndex = IVector2{};
    m_vecEffset = TMVector2{};
    m_pLeftGround = nullptr;
    m_pRightGround = nullptr;
    m_pUpGround = nullptr;
    m_pDownGround = nullptr;
    m_nSeaIndex = 0;
    m_bVisible = 1;
    m_bDungeon = 0;
    m_bWire = 0;
    m_dwLastEffectTime = 0;
    m_dwServertime = 0;
    m_cLeftEnable = 0;
    m_cRightEnable = 0;
    m_cUpEnable = 0;
    m_cDownEnable = 0;
    m_fEffHeight = 2.0f;
    m_dwEffStart = 0;
    memset(&m_MapName, 0, sizeof(m_MapName));
    memset(&m_TileMapData, 0, sizeof(m_TileMapData));
    memset(&m_TileNormalVector, 0, sizeof(m_TileNormalVector));
    memset(&m_pMaskData, 0, sizeof(m_pMaskData));
    memset(&m_pVAttrData, 0, sizeof(m_pVAttrData));
    for (int i = 0; i < 4; ++i)
    {
        m_vertex[i].diffuse = 0x00FFFFFF;
        m_vertexVoodoo[i].diffuse = 0x00FFFFFF;
    }
    for (int i = 0; i < 10; ++i)
        m_pSeaList[i] = nullptr;

    m_pRustGround = tmclient_ground_new();

    if (TMGround::m_bFirst == 1)
    {
        FILE* pFile = nullptr;
        fopen_s(&pFile, "cdata.bin", "rb");
        if (pFile)
        {
            if (fread(&TMGround::m_nCheckSum, sizeof(m_nCheckSum), 1u, pFile) != 1u)
            {
                fclose(pFile);
                LOG_WRITELOG("DataFile Error\r\n");
                MessageBoxA(g_pApp->m_hWnd, "DataFile Error.", "File Error", 0);
                PostMessageA(g_pApp->m_hWnd, WM_CLOSE, 0, 0);
                return;
            }
            fclose(pFile);
            m_bFirst = 0;
        }
        else
        {
            LOG_WRITELOG("DataFile NotFound");
            if (!g_pCurrentScene->m_bCriticalError)
                g_pCurrentScene->LogMsgCriticalError(4, 0, 0, 0, 0);
            g_pCurrentScene->m_bCriticalError = 1;
            return;
        }
    }

    SetPos(0, 0);
}

TMGround::~TMGround()
{
    tmclient_ground_free(m_pRustGround);
    m_pRustGround = nullptr;
}

void TMGround::SetPos(int nX, int nY)
{
    m_vecOffsetIndex.x = nX;
    m_vecOffsetIndex.y = nY;
    float off[2]{};
    const int zone = tmclient_ground_set_pos(m_pRustGround, nX, nY, off);
    m_vecOffset.x = off[0];
    m_vecOffset.y = off[1];
    m_bDungeon = zone;
    RenderDevice::m_bDungeon = zone;
}

int TMGround::Attach(TMGround* pGround)
{
    if (!pGround || !m_pRustGround || !pGround->m_pRustGround)
        return 0;

    m_pLeftGround = nullptr;
    m_pRightGround = nullptr;
    m_pUpGround = nullptr;
    m_pDownGround = nullptr;

    const int side = tmclient_ground_attach(
        m_pRustGround,
        pGround->m_pRustGround,
        reinterpret_cast<uint8_t*>(m_TileMapData),
        reinterpret_cast<float*>(m_TileNormalVector),
        &m_nMiniMapPos,
        reinterpret_cast<uint8_t*>(pGround->m_TileMapData),
        reinterpret_cast<float*>(pGround->m_TileNormalVector),
        &pGround->m_nMiniMapPos);

    switch (side)
    {
    case 1:
        m_pRightGround = pGround;
        m_pRightGround->m_pLeftGround = this;
        return 1;
    case 2:
        m_pLeftGround = pGround;
        m_pLeftGround->m_pRightGround = this;
        return 1;
    case 3:
        m_pDownGround = pGround;
        m_pDownGround->m_pUpGround = this;
        return 1;
    case 4:
        m_pUpGround = pGround;
        m_pUpGround->m_pDownGround = this;
        return 1;
    default:
        return 0;
    }
}

int TMGround::LoadTileMap(const char* szFileName)
{
    FILE* fp = nullptr;
    fopen_s(&fp, szFileName, "rb");
    if (!fp)
    {
        LOG_WRITELOG(">> Fail to Load TileMap : %s\r\n", szFileName);
        return 0;
    }

    std::vector<uint8_t> raw;
    uint8_t chunk[8192];
    for (;;)
    {
        const size_t n = fread(chunk, 1u, sizeof(chunk), fp);
        if (n > 0)
            raw.insert(raw.end(), chunk, chunk + n);
        if (n < sizeof(chunk))
            break;
    }
    fclose(fp);

    const int8_t initAttach[4] = {m_cLeftEnable, m_cRightEnable, m_cUpEnable, m_cDownEnable};
    int32_t posXY[2]{};
    float offXY[2]{};
    int32_t dungeon = 0;
    int8_t outAttach[4]{};
    const bool verifySum = (g_pCurrentScene && g_pCurrentScene->GetSceneType() == ESCENE_TYPE::ESCENE_FIELD);

    const int res = tmclient_ground_load_trn(
        m_pRustGround,
        raw.data(),
        raw.size(),
        &m_nCheckSum[0][0],
        verifySum,
        initAttach,
        reinterpret_cast<uint8_t*>(m_MapName),
        posXY,
        offXY,
        &dungeon,
        outAttach,
        reinterpret_cast<uint8_t*>(m_TileMapData),
        reinterpret_cast<float*>(m_TileNormalVector),
        reinterpret_cast<int8_t*>(&m_pMaskData[0][0]));

    if (res == -1)
    {
        LOG_WRITELOG("CheckSum Error in %s\r\n", szFileName);
        if (g_pCurrentScene)
        {
            if (!g_pCurrentScene->m_bCriticalError)
                g_pCurrentScene->LogMsgCriticalError(5, 0, 0, 0, 0);
            g_pCurrentScene->m_bCriticalError = 1;
        }
        return 0;
    }
    if (res != 1)
    {
        LOG_WRITELOG(">> Fail to Load TileMap : %s\r\n", szFileName);
        return 0;
    }

    m_vecOffsetIndex.x = posXY[0];
    m_vecOffsetIndex.y = posXY[1];
    m_vecOffset.x = offXY[0];
    m_vecOffset.y = offXY[1];
    m_bDungeon = dungeon;
    RenderDevice::m_bDungeon = dungeon;
    m_cLeftEnable = outAttach[0];
    m_cRightEnable = outAttach[1];
    m_cUpEnable = outAttach[2];
    m_cDownEnable = outAttach[3];

    memset(&m_materials, 0, sizeof(m_materials));
    m_materials.Diffuse.r = 1.0f;
    m_materials.Diffuse.g = 1.0f;
    m_materials.Diffuse.b = 1.0f;
    m_materials.Specular = m_materials.Diffuse;
    m_materials.Power = 0.0f;
    const float em = (g_pDevice && g_pDevice->m_bVoodoo == 1) ? 0.2f : 0.3f;
    m_materials.Emissive.r = em;
    m_materials.Emissive.g = em;
    m_materials.Emissive.b = em;
    return 1;
}

float TMGround::GetHeight(TMVector2 vecPosition)
{
    return tmclient_ground_get_height(m_pRustGround, vecPosition.x, vecPosition.y);
}

int TMGround::GetMask(TMVector2 vecPosition)
{
    return tmclient_ground_get_mask_raw(
        m_vecOffset.x,
        m_vecOffset.y,
        reinterpret_cast<const int8_t*>(&m_pMaskData[0][0]),
        vecPosition.x,
        vecPosition.y);
}

D3DCOLORVALUE TMGround::GetColor(TMVector2 vecPosition)
{
    float rgba[4]{0.0f, 0.0f, 0.0f, 1.0f};
    tmclient_ground_get_color(m_pRustGround, vecPosition.x, vecPosition.y, rgba);
    return D3DCOLORVALUE{rgba[0], rgba[1], rgba[2], rgba[3]};
}

int TMGround::GetTileType(TMVector2 vecPosition)
{
    return tmclient_ground_get_tile_type(
        m_pRustGround,
        reinterpret_cast<const int8_t*>(&m_pVAttrData[0][0]),
        vecPosition.x,
        vecPosition.y);
}

void TMGround::SetColor(TMVector2 vecPosition, unsigned int dwColor)
{
    tmclient_ground_set_color(
        m_pRustGround,
        reinterpret_cast<uint8_t*>(m_TileMapData),
        vecPosition.x,
        vecPosition.y,
        dwColor);
}

TMVector3 TMGround::GetNormalInGround(int nX, int nY)
{
    float xyz[3]{0.0f, 1.0f, 0.0f};
    tmclient_ground_get_normal_raw(
        reinterpret_cast<const uint8_t*>(m_TileMapData),
        nX,
        nY,
        xyz);
    return TMVector3(xyz[0], xyz[1], xyz[2]);
}

void TMGround::SetAttatchEnable(int nX, int nY)
{
    int8_t flags[4] = {m_cLeftEnable, m_cRightEnable, m_cUpEnable, m_cDownEnable};
    tmclient_ground_set_attach_enable(m_pRustGround, nX, nY, flags);
    m_cLeftEnable = flags[0];
    m_cRightEnable = flags[1];
    m_cUpEnable = flags[2];
    m_cDownEnable = flags[3];
}

namespace {
void SnapshotSeas(TMSea* const (&seaList)[10], float px, float py, bool sampleWave, TmSeaSnapshotC (&out)[10])
{
    for (int i = 0; i < 10; ++i)
    {
        out[i] = TmSeaSnapshotC{};
        if (seaList[i])
        {
            out[i].present = 1;
            out[i].left = seaList[i]->m_rectRange.left;
            out[i].top = seaList[i]->m_rectRange.top;
            out[i].right = seaList[i]->m_rectRange.right;
            out[i].bottom = seaList[i]->m_rectRange.bottom;
            out[i].height = seaList[i]->m_fHeight;
            if (sampleWave)
            {
                const float w = seaList[i]->GetHeight(px, py);
                out[i].wave_delta = (w > -100.0f) ? w : -1000.0f;
            }
        }
    }
}
} // namespace

int TMGround::IsInWater(TMVector2 vecPosition, float fHeight, float* pfWaterHeight)
{
    TmSeaSnapshotC seas[10]{};
    SnapshotSeas(m_pSeaList, vecPosition.x, vecPosition.y, false, seas);
    const float hit = tmclient_ground_water_query(seas, vecPosition.x, vecPosition.y, fHeight, true, pfWaterHeight);
    return (hit > 0.5f) ? 1 : 0;
}

float TMGround::GetWaterHeight(TMVector2 vecPosition, float* pfWaterHeight)
{
    TmSeaSnapshotC seas[10]{};
    for (int i = 0; i < 10; ++i)
    {
        if (m_pSeaList[i])
        {
            const float fWave = m_pSeaList[i]->GetHeight(vecPosition.x, vecPosition.y);
            if (fWave > -100.0f)
            {
                seas[i].present = 1;
                seas[i].left = static_cast<int>(vecPosition.x) - 1;
                seas[i].top = static_cast<int>(vecPosition.y) - 1;
                seas[i].right = static_cast<int>(vecPosition.x) + 2;
                seas[i].bottom = static_cast<int>(vecPosition.y) + 2;
                seas[i].height = m_pSeaList[i]->m_fHeight;
                seas[i].wave_delta = fWave;
                break;
            }
        }
    }
    return tmclient_ground_water_query(seas, vecPosition.x, vecPosition.y, 0.0f, false, pfWaterHeight);
}
