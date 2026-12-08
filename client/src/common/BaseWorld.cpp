#include "core/pch.h"
#include "common/Basedef.h"
#include "common/tmclient_common_ffi.h"
#include "core/TMGlobal.h"
#include "core/TMLog.h"
#include "common/ItemEffect.h"

/// @file BaseWorld.cpp
/// @brief Thin C++ wrappers delegating terrain attributes, pathfinding, distance,
///        raycasting, and ground masks to Safe Rust `tmclient-common`, keeping only
///        Win32 file/dialog glue and Direct3D9 `BASE_Get3DTo2DPos` in C++.

static_assert(sizeof(STRUCT_GUILDZONE) == 84, "STRUCT_GUILDZONE must be 84 bytes for tmclient-ffi");

namespace
{
inline const int8_t* AttrBytes()
{
    return reinterpret_cast<const int8_t*>(g_pAttribute);
}
} // namespace

int BASE_InitializeAttribute()
{
    FILE* fp = nullptr;
    fopen_s(&fp, "./Env/AttributeMap.dat", "rb");
    if (fp == nullptr)
        fopen_s(&fp, "../../TMSRV/Run/AttributeMap.dat", "rb");

    if (fp == nullptr)
    {
        MessageBox(0, "There is no file", "Attributemap.dat", MB_OK);
        return 0;
    }

    if (fread(g_pAttribute, 1024, 1024, fp) != 1024)
    {
        fclose(fp);
        return 0;
    }
    int tsum = 0;
    (void)fread(&tsum, 4, 1, fp);
    fclose(fp);

    int sum = BASE_GetSum(reinterpret_cast<char*>(g_pAttribute), static_cast<int>(sizeof(g_pAttribute)));
    return sum == tsum;
}

void BASE_ApplyAttribute(char* pHeight, int size)
{
    tmclient_apply_attribute(
        AttrBytes(),
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<int8_t*>(pHeight),
        size);
}

int BASE_DefineSkinMeshType(int nClass)
{
    return tmclient_define_skin_mesh_type(nClass);
}

float BASE_GetMountScale(int nSkinMeshType, int nMeshIndex)
{
    return tmclient_get_mount_scale(nSkinMeshType, nMeshIndex);
}

int BASE_GetRoute(int x, int y, int* targetx, int* targety, char* Route, int distance, char* pHeight, int MH)
{
    return tmclient_get_route(
        x,
        y,
        targetx,
        targety,
        reinterpret_cast<uint8_t*>(Route),
        distance,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(pHeight),
        MH);
}

int BASE_GetDistance(int x1, int y1, int x2, int y2)
{
    return tmclient_get_distance(x1, y1, x2, y2);
}

int BASE_GetVillage(int x, int y)
{
    return tmclient_get_village(reinterpret_cast<const uint8_t*>(g_pGuildZone), x, y);
}

char BASE_GetAttribute(int x, int y)
{
    return static_cast<char>(tmclient_get_attribute(AttrBytes(), x, y));
}

char BASE_GetAttr(int nX, int nY)
{
    return static_cast<char>(tmclient_get_attr(AttrBytes(), nX, nY));
}

int BASE_IsInLowZone(int nX, int nY)
{
    int res = tmclient_check_low_zone(AttrBytes(), nX, nY);
    if (res >= 0)
        return res;

    LOG_WRITELOG("\nWrong Position [X:%d Y:%d]\n", nX, nY);
    MessageBox(g_pApp->m_hWnd, "Wrong Character Information.", "Error", MB_SYSTEMMODAL);
    PostMessage(g_pApp->m_hWnd, 16, 0, 0);
    return 0;
}

void BASE_GetHitPosition(int sx, int sy, int* tx, int* ty, char* pHeight, int MH)
{
    tmclient_get_hit_position(
        sx,
        sy,
        tx,
        ty,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(pHeight),
        MH);
}

int BASE_Get3DTo2DPos(float fX, float fY, float fZ, int* pX, int* pY)
{
    D3DXVECTOR3 vTemp;
    D3DXVECTOR3 vPosTransformed;
    D3DXVECTOR3 vecPos{ fX, fY, fZ };

    D3DXVec3TransformCoord(&vTemp, &vecPos, &g_pDevice->m_matView);
    D3DXVec3TransformCoord(&vPosTransformed, &vTemp, &g_pDevice->m_matProj);

    if (vPosTransformed.z < 0.0f || vPosTransformed.z >= 1.0f)
        return 0;

    int vPosInX = static_cast<int>(((vPosTransformed.x + 1.0f) * static_cast<float>(g_pDevice->m_dwScreenWidth - g_pDevice->m_nWidthShift)) / 2.0f);
    int vPosInY = static_cast<int>(((-vPosTransformed.y + 1.0f) * static_cast<float>(g_pDevice->m_dwScreenHeight - g_pDevice->m_nHeightShift)) / 2.0f);

    if (vPosInX <= 0 || vPosInX >= static_cast<int>(g_pDevice->m_dwScreenWidth - g_pDevice->m_nWidthShift) ||
        vPosInY <= 0 || vPosInY >= static_cast<int>(g_pDevice->m_dwScreenHeight - g_pDevice->m_nHeightShift))
    {
        return 0;
    }

    *pX = vPosInX;
    *pY = vPosInY;
    return 1;
}

void BASE_GetHitPosition2(int sx, int sy, int* tx, int* ty, char* pHeight, int MH)
{
    tmclient_get_hit_position2(
        sx,
        sy,
        tx,
        ty,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<const int8_t*>(pHeight),
        MH);
}

void BASE_SetBit(char* pByte, int pos)
{
    tmclient_set_bit(reinterpret_cast<uint8_t*>(pByte), pos);
}

int BASE_UpdateItem2(int maskidx, int CurrentState, int NextState, int xx, int yy, char* pHeight, int rotate, int height)
{
    return tmclient_update_item2(
        maskidx,
        CurrentState,
        NextState,
        xx,
        yy,
        g_HeightPosX,
        g_HeightPosY,
        g_HeightWidth,
        g_HeightHeight,
        reinterpret_cast<int8_t*>(pHeight),
        rotate,
        height);
}
