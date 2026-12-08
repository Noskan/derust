#include "core/pch.h"
#include "world/TMSun.h"
#include "world/tmclient_world_audio_ffi.h"
#include "core/TMGlobal.h"
#include "render/TMCamera.h"

TMSun::TMSun()
    : TreeNode(0),
      m_stFlareArray{},
      m_vFlareDirection{},
      m_vecTLVertex{},
      bInViewPort(0),
      m_bHide(1),
      m_fDefSize(1.0f)
{
    m_vFlareDirection.x = -1.0f;
    m_vFlareDirection.y = 0.69999999f;
    m_vFlareDirection.z = 0.30000001f;
}

TMSun::~TMSun()
{
}

int TMSun::InitObject()
{
    float fRatio = RenderDevice::m_fWidthRatio * 50.0f;

    m_stFlareArray[0] = { 206, -0.60000002f, 0.40000001f * fRatio, 0xAA8888u };
    m_stFlareArray[1] = { 212, -0.40000001f, 0.23f * fRatio, 0xAAAA22u };
    m_stFlareArray[2] = { 212, -0.30000001f, 0.090000004f * fRatio, 0xAA22AAu };
    m_stFlareArray[3] = { 211, 0.0f, 1.6f * fRatio, 0xFFFFFFu };
    m_stFlareArray[4] = { 210, 0.0f, 0.93000001f * fRatio, 0xAAAAAAu };
    m_stFlareArray[5] = { 211, 0.0f, 2.8099999f * fRatio, 0xAAAAAAu };
    m_stFlareArray[6] = { 212, 0.0f, 9.4300003f * fRatio, 0xAAAAAAu };
    m_stFlareArray[7] = { 213, 0.0f, 10.6f * fRatio, 0xFFFFFFu };
    m_stFlareArray[8] = { 210, 0.1f, 0.41999999f * fRatio, 0xAAAAAAu };
    m_stFlareArray[9] = { 209, 0.2f, 0.63999999f * fRatio, 0xAAAAAAu };
    m_stFlareArray[10] = { 206, 0.30000001f, 0.73000002f * fRatio, 0xAAAAAAu };
    m_stFlareArray[11] = { 208, 0.60000002f, 1.5599999f * fRatio, 0xAAAAAAu };

    m_vecTLVertex[0].tu = -1.0f;
    m_vecTLVertex[0].tv = -1.0f;
    m_vecTLVertex[1].tu = 0.0f;
    m_vecTLVertex[1].tv = -1.0f;
    m_vecTLVertex[2].tu = 0.0f;
    m_vecTLVertex[2].tv = 0.0f;
    m_vecTLVertex[3].tu = -1.0f;
    m_vecTLVertex[3].tv = 0.0f;

    for (int j = 0; j < 4; ++j)
        m_vecTLVertex[j].rhw = 1.0f;

    return 1;
}

int TMSun::Render()
{
    if (g_bHideBackground == 1)
        return 0;

    if (m_bHide == 1)
        return 1;

    D3DXVECTOR3 vecCam{
        g_pObjectManager->m_pCamera->m_cameraPos.x,
        g_pObjectManager->m_pCamera->m_cameraPos.y,
        g_pObjectManager->m_pCamera->m_cameraPos.z,
    };
    D3DXVECTOR3 lightVector{ vecCam + m_vFlareDirection };
    D3DXVECTOR3 vFlarePos{};

    D3DXVec3Project(
        &vFlarePos,
        &lightVector,
        &g_pDevice->m_viewport,
        &g_pDevice->m_matProj,
        &g_pDevice->m_matView,
        &g_pDevice->m_matWorld);

    const int32_t ints4[4] = {
        g_bHideBackground,
        m_bHide,
        static_cast<int32_t>(g_pDevice->m_viewport.Width),
        static_cast<int32_t>(g_pDevice->m_viewport.Height),
    };
    const float floats5[5] = {
        vFlarePos.x,
        vFlarePos.y,
        vFlarePos.z,
        RenderDevice::m_fWidthRatio,
        m_fDefSize,
    };

    float dir3[3]{};
    float quads48[48]{};
    int32_t inVp = 0;
    if (tmclient_world_sun_evaluate(ints4, floats5, &inVp, dir3, quads48) != 1)
        return 1;

    bInViewPort = inVp;
    m_vFlareDirection.x = dir3[0];
    m_vFlareDirection.y = dir3[1];
    m_vFlareDirection.z = dir3[2];

    g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
    g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
    g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
    g_pDevice->SetRenderState(D3DRS_DESTBLEND, 7u);
    g_pDevice->SetRenderState(D3DRS_SRCBLEND, 3u);
    g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
    g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
    g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);

    for (int i = 0; i < 12; ++i)
    {
        const float cx = quads48[i * 4];
        const float cy = quads48[i * 4 + 1];
        const float halfExt = quads48[i * 4 + 2];
        const float z = quads48[i * 4 + 3];
        const unsigned int col = m_stFlareArray[i].diffuse;

        m_vecTLVertex[0].position = { cx - halfExt, cy - halfExt, z };
        m_vecTLVertex[0].diffuse = col;
        m_vecTLVertex[1].position = { cx + halfExt, cy - halfExt, z };
        m_vecTLVertex[1].diffuse = col;
        m_vecTLVertex[2].position = { cx + halfExt, cy + halfExt, z };
        m_vecTLVertex[2].diffuse = col;
        m_vecTLVertex[3].position = { cx - halfExt, cy + halfExt, z };
        m_vecTLVertex[3].diffuse = col;

        g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_stFlareArray[i].nTexIndex, 5000));
        g_pDevice->m_pd3dDevice->SetFVF(324u);
        g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vecTLVertex, 28u);
    }
    return 1;
}

int TMSun::FrameMove()
{
    return 1;
}
