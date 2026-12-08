#include "core/pch.h"
#include "effects/TMEffectBillBoard2.h"
#include "core/TMGlobal.h"
#include "scene/TMObject.h"
#include "effects/tmclient_vfx_wave13_ffi.h"

TMEffectBillBoard2::TMEffectBillBoard2(int nTextureIndex, unsigned int dwLifeTime, float fScaleX, float fScaleY, float fScaleZ, float fVelocity, unsigned int dwVel) :
	TMEffect(),
	m_vecScale{}
{
	m_fAxisAngle = 0.0f;
	m_dwCreateTime = 0;
	m_fLocalHeight = 0.0f;
	m_fProgress = 0.0f;
	m_dwLifeTime = dwLifeTime;
	m_vecScale.x = fScaleX;
	m_vecScale.y = fScaleY;
	m_vecScale.z = fScaleZ;
	m_fScaleVel = fVelocity;
	m_dwRotVel = dwVel;
	m_nTextureIndex = nTextureIndex;
	m_nFade = 1;
	m_pOwner = 0;
	m_bSlope = 0;

	m_vecPosition = TMVector3{ 0.0f, 0.0f, 0.0f };

	m_vertex[0].position = TMVector3{ -0.5f, 0.0f, -0.5f };
	m_vertex[1].position = TMVector3{ 0.5f, 0.0f, -0.5f };
	m_vertex[2].position = TMVector3{ 0.5f, 0.0f, 0.5f };
	m_vertex[3].position = TMVector3{ -0.5f, 0.0f, 0.5f };

	m_vertex[0].tu = 0.02f;
	m_vertex[0].tv = 0.02f;
	m_vertex[1].tu = 0.98000002f;
	m_vertex[1].tv = 0.02f;
	m_vertex[2].tu = 0.98000002f;
	m_vertex[2].tv = 0.98000002f;
	m_vertex[3].tu = 0.02f;
	m_vertex[3].tv = 0.98000002f;

	SetColor(0xFFFFFFFF);
}

TMEffectBillBoard2::~TMEffectBillBoard2()
{
}

int TMEffectBillBoard2::Render()
{
	if (g_bHideEffect == 1 && m_nFade != 4)
		return 1;

	if (m_dwLifeTime && m_fProgress < 0.050000001)
		return 1;

	if (IsVisible() == 1)
	{
		if (!strlen(g_pTextureManager->m_stEffectTextureList[m_nTextureIndex].szFileName))
			return 0;

		g_pDevice->m_pd3dDevice->SetTransform(D3DTS_WORLD, &m_matEffect);
		g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);

		if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
		{
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 2u);
		}
		else
		{
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
			g_pDevice->SetTextureStageState(0, D3DTSS_ALPHAOP, 4u);
		}

		g_pDevice->SetRenderState(D3DRS_ALPHABLENDENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_FOGENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 5u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 8u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 0);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 0);
		g_pDevice->SetRenderState(D3DRS_CULLMODE, 2u);
		g_pDevice->m_pd3dDevice->SetFVF(322u);
		
		g_pDevice->SetTexture(0, g_pTextureManager->GetEffectTexture(m_nTextureIndex, 5000));

		g_pDevice->m_pd3dDevice->DrawPrimitiveUP(D3DPT_TRIANGLEFAN, 2u, m_vertex, 24u);

		g_pDevice->SetRenderState(D3DRS_CULLMODE, 3u);
		g_pDevice->SetRenderState(D3DRS_LIGHTING, 1u);
		g_pDevice->SetRenderState(D3DRS_SRCBLEND, 2u);
		g_pDevice->SetRenderState(D3DRS_ALPHAFUNC, 7u);
		g_pDevice->SetRenderState(D3DRS_ALPHATESTENABLE, 1u);
		g_pDevice->SetRenderState(D3DRS_ZWRITEENABLE, 1u);

		if (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT)
			g_pDevice->SetRenderState(D3DRS_DESTBLEND, 6u);
	}
	return 1;
}

void TMEffectBillBoard2::SetColor(unsigned int dwColor)
{
	for (int i = 0; i < 4; ++i)
		m_vertex[i].diffuse = dwColor;

	m_dwA = (dwColor & 0xFF000000) >> 24;
	m_dwR = ((unsigned int)0xFF0000 & dwColor) >> 16;
	m_dwG = (dwColor & 0xFF00) >> 8;
	m_dwB = static_cast<unsigned char>(dwColor);
}

int TMEffectBillBoard2::FrameMove(unsigned int dwServerTime)
{
	dwServerTime = g_pTimerManager->GetServerTime();

	TmVfx13Billboard2Input bbIn{};
	bbIn.server_time = dwServerTime;
	bbIn.create_time = m_dwCreateTime;
	bbIn.life_time = m_dwLifeTime;
	bbIn.rot_vel = m_dwRotVel;
	bbIn.phase_mod_10 = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(this) % 10u);
	bbIn.phase_mod_100 = static_cast<uint32_t>(reinterpret_cast<uintptr_t>(this) % 100u);
	bbIn.fade_mode = m_nFade;
	bbIn.is_bright = (m_efAlphaType == EEFFECT_ALPHATYPE::EF_BRIGHT) ? 1 : 0;
	bbIn.has_owner = (m_pOwner != nullptr) ? 1 : 0;
	bbIn.local_height = m_fLocalHeight;
	bbIn.scale_vel = m_fScaleVel;
	bbIn.cur_axis_angle = m_fAxisAngle;
	bbIn.cur_diffuse = m_vertex[0].diffuse;
	bbIn.cur_pos[0] = m_vecPosition.x;
	bbIn.cur_pos[1] = m_vecPosition.y;
	bbIn.cur_pos[2] = m_vecPosition.z;
	if (m_pOwner != nullptr)
	{
		bbIn.owner_xhy[0] = m_pOwner->m_vecPosition.x;
		bbIn.owner_xhy[1] = m_pOwner->m_fHeight;
		bbIn.owner_xhy[2] = m_pOwner->m_vecPosition.y;
	}
	bbIn.base_scale[0] = m_vecScale.x;
	bbIn.base_scale[1] = m_vecScale.y;
	bbIn.base_scale[2] = m_vecScale.z;
	bbIn.rgba[0] = m_dwA;
	bbIn.rgba[1] = m_dwR;
	bbIn.rgba[2] = m_dwG;
	bbIn.rgba[3] = m_dwB;

	TmVfx13Billboard2Output bbOut{};
	tmclient_vfx13_step_billboard2(&bbIn, &bbOut);

	m_dwCreateTime = bbOut.create_time;
	if (bbOut.expired != 0)
		g_pObjectManager->DeleteObject(static_cast<TreeNode*>(this));

	m_vecPosition = TMVector3{ bbOut.pos[0], bbOut.pos[1], bbOut.pos[2] };
	m_fProgress = bbOut.progress;
	m_fAxisAngle = bbOut.axis_angle;
	for (int i = 0; i < 4; ++i)
		m_vertex[i].diffuse = bbOut.diffuse;

	if (IsVisible() == 1)
	{
		D3DXMATRIX matTrans{};
		D3DXMATRIX matScale{};

		D3DXMatrixIdentity(&m_matEffect);
		D3DXMatrixScaling(&matScale, bbOut.effective_scale[0], bbOut.effective_scale[1], bbOut.effective_scale[2]);
		D3DXMatrixTranslation(&matTrans, m_vecPosition.x, m_vecPosition.y, m_vecPosition.z);
		D3DXMatrixRotationYawPitchRoll(&m_matEffect, m_fAxisAngle + 0.78539819f, 0, 0);
		D3DXMatrixMultiply(&m_matEffect, &m_matEffect, &matScale);
		D3DXMatrixMultiply(&m_matEffect, &m_matEffect, &matTrans);
	}
	return 1;
}

void TMEffectBillBoard2::SetLifeTime(unsigned int dwLifeTime)
{
	m_dwLifeTime = dwLifeTime;
}
