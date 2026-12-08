#include "core/pch.h"
#include "effects/TMEffectBillBoard4.h"
#include "core/TMGlobal.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectBillBoard4::TMEffectBillBoard4(int nTextureIndex, unsigned int dwLifeTime, float fScaleX, float fScaleY, float fVelocity, int nCycleCount, int nCycleTime) :
    TMEffect(),
	m_vecPosition{}
{
	m_dwCreateTime = 0;
	m_fProgress = 0.0f;
	m_nTextureIndex = nTextureIndex;
	m_nCycleIndex = 0;
	m_nCycleCount = nCycleCount;
	m_nCycleTime = nCycleTime;
	m_dwLifeTime = dwLifeTime;
	m_fScaleVelX = fVelocity;
	m_fScaleVelY = fVelocity;
	m_fParticleH = 0.0f;
	m_fParticleV = 0.0f;
	m_vecScale.x = fScaleX * RenderDevice::m_fWidthRatio;
	m_vecScale.y = fScaleY * RenderDevice::m_fHeightRatio;
	m_nFade = 1;

	m_vertex[0].position = TMVector3{ 0.0f, 0.0f, 0.0099999998f };
	m_vertex[1].position = TMVector3{ 0.0f, 0.0f, 0.0099999998f };
	m_vertex[2].position = TMVector3{ 0.0f, 0.0f, 0.0099999998f };
	m_vertex[3].position = TMVector3{ 0.0f, 0.0f, 0.0099999998f };

	m_vertex[0].rhw = 1.0f;
	m_vertex[1].rhw = 1.0f;
	m_vertex[2].rhw = 1.0f;
	m_vertex[3].rhw = 1.0f;
	m_vertex[0].tu = 0.0099999998f;
	m_vertex[0].tv = 0.0099999998f;
	m_vertex[1].tu = 0.99000001f;
	m_vertex[1].tv = 0.0099999998f;
	m_vertex[2].tu = 0.99000001f;
	m_vertex[2].tv = 0.99000001f;
	m_vertex[3].tu = 0.0099999998f;
	m_vertex[3].tv = 0.99000001f;

	SetColor(0xFFFFFFFF);
}

TMEffectBillBoard4::~TMEffectBillBoard4()
{
}

int TMEffectBillBoard4::Render()
{
    if (g_bHideEffect == 1)
        return 1;

    if (m_dwLifeTime && m_fProgress < 0.050000001f)
        return 1;
    
    if (!strlen(g_pTextureManager->m_stEffectTextureList[m_nTextureIndex].szFileName))
        return 0;

    if (m_bVisible == 1)
    {
        g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);

        if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
        {
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
        }
        else
        {
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 4u);
        }

        g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
        g_pDevice->SetRenderState(D3DRS_CULLMODE, 1u);

        g_pDevice->m_pd3dDevice->SetFVF(324u);

        g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_nCycleIndex + m_nTextureIndex, 5000));

        g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vertex, 28u);

        g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
        g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
        g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
        g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
        g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
        g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);

        if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
            g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
        else
            g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 2u);
    }
    return 1;
}

void TMEffectBillBoard4::SetColor(unsigned int dwColor)
{
    for (int i = 0; i < 4; ++i)
        m_vertex[i].diffuse = dwColor;

    m_dwA = (dwColor & 0xFF000000) >> 24;
    m_dwR = (dwColor & 0xFF0000) >> 16;
    m_dwG = (dwColor & 0xFF00) >> 8;
    m_dwB = static_cast<unsigned char>(dwColor);
}

int TMEffectBillBoard4::FrameMove(unsigned int dwServerTime)
{
    dwServerTime = g_pTimerManager->GetServerTime();

    TmVfx13Billboard4Input bbIn{};
    bbIn.server_time = dwServerTime;
    bbIn.create_time = m_dwCreateTime;
    bbIn.life_time = m_dwLifeTime;
    bbIn.phase_mod_100 = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(this) % 100u);
    bbIn.cycle_count = m_nCycleCount;
    bbIn.cycle_time = m_nCycleTime;
    bbIn.fade_mode = m_nFade;
    bbIn.prev_progress = m_fProgress;
    bbIn.pos_xy[0] = m_vecPosition.x;
    bbIn.pos_xy[1] = m_vecPosition.y;
    bbIn.scale_xy[0] = m_vecScale.x;
    bbIn.scale_xy[1] = m_vecScale.y;
    bbIn.scale_vel_xy[0] = m_fScaleVelX;
    bbIn.scale_vel_xy[1] = m_fScaleVelY;
    bbIn.particle_hv[0] = m_fParticleH;
    bbIn.particle_hv[1] = m_fParticleV;
    bbIn.cur_diffuse = m_vertex[0].diffuse;
    bbIn.rgba[0] = m_dwA;
    bbIn.rgba[1] = m_dwR;
    bbIn.rgba[2] = m_dwG;
    bbIn.rgba[3] = m_dwB;

    TmVfx13Billboard4Output bbOut{};
    tmclient_vfx13_step_billboard4(&bbIn, &bbOut);

    m_dwCreateTime = bbOut.create_time;
    if (bbOut.expired != 0)
    {
        m_bVisible = 0;
        g_pObjectManager->DeleteObject(static_cast<TreeNode*>(this));
        return 1;
    }

    m_nCycleIndex = bbOut.cycle_index;
    m_fProgress = bbOut.progress;
    for (int i = 0; i < 4; ++i)
        m_vertex[i].diffuse = bbOut.diffuse;

    m_vertex[0].position.x = bbOut.quad_lr_tb[0];
    m_vertex[3].position.x = bbOut.quad_lr_tb[0];
    m_vertex[1].position.x = bbOut.quad_lr_tb[1];
    m_vertex[2].position.x = bbOut.quad_lr_tb[1];
    m_vertex[0].position.y = bbOut.quad_lr_tb[2];
    m_vertex[1].position.y = bbOut.quad_lr_tb[2];
    m_vertex[2].position.y = bbOut.quad_lr_tb[3];
    m_vertex[3].position.y = bbOut.quad_lr_tb[3];

	return 1;
}

void TMEffectBillBoard4::SetPosition(int nX, int nY)
{
    m_vecPosition.x = static_cast<int>((float)nX * RenderDevice::m_fWidthRatio);
    m_vecPosition.y = static_cast<int>((float)nY * RenderDevice::m_fHeightRatio);
}

void TMEffectBillBoard4::SetParticle(float fH, float fV)
{
    m_fParticleH = fH * RenderDevice::m_fWidthRatio;
    m_fParticleV = fV * RenderDevice::m_fHeightRatio;
}
